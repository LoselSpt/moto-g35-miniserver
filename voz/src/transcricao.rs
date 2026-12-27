//! Escreve o que foi falado, com um modelo pronto de português do Brasil: o FastConformer, da NVIDIA.
//!
//! Aberto, o modelo ocupa uns 160 MB de memória. Por isso ele fica em um processo à parte, que nasce quando a
//! assistente acorda, escreve um pedido e termina. A escuta, que nunca para, continua leve.

use std::error::Error;
use std::f32::consts::PI;
use std::fs;
use std::path::Path;

use rten::{Model, Value, ValueOrView};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};

use crate::atributos::TAXA;

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Números que o modelo olha a cada 10 ms: a força do som em 80 faixas, do grave ao agudo.
const FAIXAS: usize = 80;
const SALTO: usize = TAXA / 100;
/// Cada olhada cobre 25 ms, dentro de um quadro do tamanho que a transformada pede.
const JANELA: usize = TAXA / 40;
const QUADRO: usize = 512;
const FREQUENCIAS: usize = QUADRO / 2 + 1;
/// Reforça os agudos, que chegam mais fracos na voz.
const REALCE: f32 = 0.97;
/// Evita o logaritmo de zero.
const PISO: f32 = 1.0 / (1 << 24) as f32;
/// Números que o modelo guarda para lembrar o que acabou de escrever.
const MEMORIA: usize = 640;
/// Sem este limite, um som estranho poderia prender o modelo no mesmo instante.
const SILABAS_POR_INSTANTE: usize = 10;

pub struct Transcritor {
    ouvido: Model,
    escrita: Model,
    escolha: Model,
    silabas: Vec<String>,
}

/// O que o modelo já escreveu, do jeito que ele precisa para escolher a próxima sílaba.
struct Escrito {
    saida: Tensor<f32>,
    memoria: [Tensor<f32>; 2],
}

impl Transcritor {
    pub fn abrir(pasta: &Path) -> Resultado<Self> {
        let abrir = |nome: &str| {
            let arquivo = pasta.join(nome);
            Model::load_file(&arquivo).map_err(|erro| format!("{}: {erro}", arquivo.display()))
        };
        // Uma sílaba por linha, seguida do número dela. A última é a vazia, que quer dizer "nada novo aqui".
        let silabas = fs::read_to_string(pasta.join("tokens.txt"))?
            .lines()
            .filter_map(|linha| linha.split(' ').next())
            .map(str::to_owned)
            .collect();
        Ok(Self {
            ouvido: abrir("encoder.int8.onnx")?,
            escrita: abrir("decoder.int8.onnx")?,
            escolha: abrir("joiner.int8.onnx")?,
            silabas,
        })
    }

    pub fn escrever(&self, som: &[f32]) -> Resultado<String> {
        if som.len() < QUADRO {
            return Ok(String::new());
        }
        let espectro = espectro(som);
        let quadros = NdTensor::from([espectro.size(2) as i32]);
        let [ouvido]: [Tensor<f32>; 1] = rodar(
            &self.ouvido,
            [
                ("audio_signal", espectro.view().into()),
                ("length", quadros.view().into()),
            ],
            ["outputs"],
        )?;
        let instantes = ouvido.size(2);

        let vazia = self.silabas.len() - 1;
        let mut texto = String::new();
        let mut escrito = self.lembrar(vazia, None)?;
        let (mut instante, mut seguidas) = (0, 0);
        while instante < instantes {
            // Enquanto nada novo é escrito, o que muda é só o som. Dá para comparar todo o resto de uma vez.
            let resto = ouvido.slice((.., .., instante..)).to_tensor();
            let [notas]: [Tensor<f32>; 1] = rodar(
                &self.escolha,
                [
                    ("encoder_outputs", resto.view().into()),
                    ("decoder_outputs", escrito.saida.view().into()),
                ],
                ["outputs"],
            )?;
            let notas = notas.to_vec();
            let Some((espera, silaba)) = notas
                .chunks(self.silabas.len())
                .map(mais_provavel)
                .enumerate()
                .find(|(_, silaba)| *silaba != vazia)
            else {
                break;
            };
            instante += espera;
            seguidas = if espera == 0 { seguidas + 1 } else { 1 };
            if seguidas == SILABAS_POR_INSTANTE {
                instante += 1;
                seguidas = 0;
            }
            texto.push_str(&self.silabas[silaba]);
            escrito = self.lembrar(silaba, Some(&escrito))?;
        }
        // O traço baixo marca o começo de uma palavra.
        Ok(texto.replace('▁', " ").trim().to_owned())
    }

    fn lembrar(&self, silaba: usize, antes: Option<&Escrito>) -> Resultado<Escrito> {
        let silaba = NdTensor::from([[silaba as i32]]);
        let uma = NdTensor::from([1]);
        let nada = Tensor::zeros(&[1, 1, MEMORIA]);
        let [curta, longa] = antes.map_or([&nada, &nada], |antes| antes.memoria.each_ref());
        let [saida, curta, longa] = rodar(
            &self.escrita,
            [
                ("targets", silaba.view().into()),
                ("target_length", uma.view().into()),
                ("states.1", curta.view().into()),
                ("onnx::LSTM_3", longa.view().into()),
            ],
            ["outputs", "states", "74"],
        )?;
        Ok(Escrito {
            saida,
            memoria: [curta, longa],
        })
    }
}

fn rodar<const E: usize, const S: usize>(
    modelo: &Model,
    entradas: [(&str, ValueOrView); E],
    saidas: [&str; S],
) -> Resultado<[Tensor<f32>; S]> {
    let entradas = entradas
        .into_iter()
        .map(|(nome, valor)| Ok((modelo.node_id(nome)?, valor)))
        .collect::<Resultado<Vec<_>>>()?;
    let saidas = saidas
        .iter()
        .map(|nome| Ok(modelo.node_id(nome)?))
        .collect::<Resultado<Vec<_>>>()?;
    let numeros: Vec<Tensor<f32>> = modelo
        .run(entradas, &saidas, None)?
        .into_iter()
        .map(Value::try_into)
        .collect::<Result<_, _>>()?;
    Ok(numeros.try_into().expect("uma saída para cada nome"))
}

/// A força de cada faixa a cada 10 ms, comparada com a média dela no pedido inteiro: [1, faixas, quadros].
fn espectro(som: &[f32]) -> NdTensor<f32, 3> {
    let amostra = |lugar: usize| {
        let anterior = lugar.checked_sub(1).map_or(0.0, |antes| som[antes]);
        (som[lugar] - REALCE * anterior) / 32768.0
    };
    // Antes do começo e depois do fim, o som continua espelhado.
    let espelhada = |lugar: isize| {
        let ultimo = som.len() as isize - 1;
        let lugar = lugar.abs();
        amostra(lugar.min(2 * ultimo - lugar) as usize)
    };
    let curva: [f32; JANELA] =
        std::array::from_fn(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / (JANELA - 1) as f32).cos());

    let faixas = faixas();
    let quadros = som.len() / SALTO + 1;
    let mut espectro = NdTensor::zeros([1, FAIXAS, quadros]);
    for quadro in 0..quadros {
        let inicio = (quadro * SALTO) as isize - (JANELA / 2) as isize;
        let mut real = [0.0; QUADRO];
        for (i, peso) in curva.iter().enumerate() {
            real[i] = peso * espelhada(inicio + i as isize);
        }
        let energia = energia(real);
        for (faixa, pesos) in faixas.iter().enumerate() {
            let forca: f32 = pesos.iter().zip(&energia).map(|(a, b)| a * b).sum();
            espectro[[0, faixa, quadro]] = (forca + PISO).ln();
        }
    }
    for mut faixa in espectro.slice_mut(0).axis_iter_mut(0) {
        let media = faixa.iter().sum::<f32>() / quadros as f32;
        let soma: f32 = faixa.iter().map(|valor| (valor - media).powi(2)).sum();
        let desvio = (soma / (quadros - 1) as f32).sqrt() + 1e-5;
        faixa.apply(|valor| (valor - media) / desvio);
    }
    espectro
}

fn mais_provavel(notas: &[f32]) -> usize {
    (0..notas.len())
        .max_by(|&a, &b| notas[a].total_cmp(&notas[b]))
        .unwrap_or_default()
}

/// Quanto cada frequência pesa em cada faixa. Como no ouvido, as faixas dos agudos são mais largas.
fn faixas() -> Vec<[f32; FREQUENCIAS]> {
    // Escala mel de Slaney: reta até 1000 Hz (15 mels) e logarítmica daí em diante.
    let passo = 6.4_f64.ln() / 27.0;
    let hertz = |mel: f64| match mel {
        ..15.0 => mel * 200.0 / 3.0,
        _ => 1000.0 * ((mel - 15.0) * passo).exp(),
    };
    let ultimo = 15.0 + (TAXA as f64 / 2000.0).ln() / passo;
    let limites: Vec<f64> = (0..FAIXAS + 2)
        .map(|i| hertz(ultimo * i as f64 / (FAIXAS + 1) as f64))
        .collect();
    limites
        .windows(3)
        .map(|limites| {
            let [inicio, centro, fim] = [limites[0], limites[1], limites[2]];
            std::array::from_fn(|i| {
                let hertz = (i * TAXA) as f64 / QUADRO as f64;
                let subida = (hertz - inicio) / (centro - inicio);
                let descida = (fim - hertz) / (fim - centro);
                (subida.min(descida).max(0.0) * 2.0 / (fim - inicio)) as f32
            })
        })
        .collect()
}

/// Energia de cada frequência de um quadro, pela transformada rápida de Fourier.
fn energia(mut real: [f32; QUADRO]) -> [f32; FREQUENCIAS] {
    let mut imaginario = [0.0; QUADRO];
    for i in 0..QUADRO {
        let j = i.reverse_bits() >> (usize::BITS - QUADRO.trailing_zeros());
        if i < j {
            real.swap(i, j);
        }
    }
    let mut metade = 1;
    while metade < QUADRO {
        for k in 0..metade {
            let (seno, cosseno) = (-PI * k as f32 / metade as f32).sin_cos();
            for i in (k..QUADRO).step_by(2 * metade) {
                let j = i + metade;
                let a = real[j] * cosseno - imaginario[j] * seno;
                let b = real[j] * seno + imaginario[j] * cosseno;
                (real[i], real[j]) = (real[i] + a, real[i] - a);
                (imaginario[i], imaginario[j]) = (imaginario[i] + b, imaginario[i] - b);
            }
        }
        metade *= 2;
    }
    std::array::from_fn(|i| real[i].powi(2) + imaginario[i].powi(2))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::apoio;

    #[test]
    fn prepara_o_som_como_no_treino_do_modelo() {
        // Calculado com o NumPy, pela fórmula do NeMo, no primeiro segundo do mesmo som.
        let esperado = apoio::numeros("espectro.f32");
        let espectro = espectro(&apoio::numeros("som.f32")[..TAXA]);
        assert_eq!(espectro.shape(), [1, FAIXAS, 101]);
        let diferenca = espectro
            .iter()
            .zip(&esperado)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(diferenca < 0.01, "diferença de {diferenca}");
    }

    #[test]
    fn encontra_o_tom_de_uma_nota() {
        // 1000 Hz cai exatamente na frequência 32 de um quadro de 512.
        let nota = std::array::from_fn(|i| (2.0 * PI * i as f32 / 16.0).cos());
        let energia = energia(nota);
        assert_eq!(mais_provavel(&energia), 32);
        assert!((energia[32].sqrt() - QUADRO as f32 / 2.0).abs() < 0.1);
        assert!(energia[40] < 1e-3);
    }
}
