//! Transforma som em "passos": a cada 80 ms, 96 números que descrevem a fala ouvida nos últimos 0,8 s.
//!
//! Quem faz a conta são dois modelos prontos do openWakeWord. O treino e a escuta usam este mesmo caminho,
//! para que a palavra gravada e a palavra ouvida na sala virem números comparáveis.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use rten::{Model, RunOptions, ThreadPool};
use rten_tensor::prelude::*;
use rten_tensor::{Tensor, TensorView};

/// Amostras por segundo.
pub const TAXA: usize = 16_000;
/// Amostras em 80 ms, o intervalo entre dois passos.
pub const BLOCO: usize = 1280;
/// Números em cada passo.
pub const TAMANHO: usize = 96;

pub type Passo = [f32; TAMANHO];

/// Fim do bloco anterior, repetido no começo do seguinte.
const CONTEXTO: usize = 480;
const FAIXAS: usize = 32;
const QUADROS_POR_BLOCO: usize = 8;
const QUADROS_POR_PASSO: usize = 76;
/// Com este descarte inicial, cada passo termina junto com um bloco.
const QUADROS_INICIAIS: usize = 4;
/// Blocos de som que o primeiro passo precisa ouvir.
pub const BLOCOS_ATE_O_PRIMEIRO_PASSO: usize =
    (QUADROS_POR_PASSO + QUADROS_INICIAIS) / QUADROS_POR_BLOCO;

pub struct Modelos {
    espectro: Model,
    fala: Model,
}

impl Modelos {
    pub fn abrir(pasta: &Path) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let ler = |nome: &str| {
            let arquivo = pasta.join(nome);
            fs::read(&arquivo).map_err(|erro| format!("{}: {erro}", arquivo.display()))
        };
        Ok(Self {
            espectro: Model::load(ler("melspectrogram.onnx")?)?,
            fala: Model::load(aceitar_varios_passos(ler("embedding_model.onnx")?)?)?,
        })
    }
}

/// O modelo de fala vem preso a 76 quadros, um passo por vez. Os cálculos internos aceitam mais, e vários passos
/// juntos custam bem menos do que um a um. Aqui só mudam os dois lugares que fixam o tamanho, na cópia em memória.
fn aceitar_varios_passos(mut modelo: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    // Dimensão da entrada: do valor 76 para uma dimensão livre.
    trocar(&mut modelo, &[0x0a, 0x02, 0x08, 76], &[0x0a, 0x02, 0x12, 0])?;
    // Formato interno: de [-1, 1, 76, 32] para [1, 1, -1, 32].
    let formato = |dimensoes: [i64; 4]| dimensoes.map(i64::to_le_bytes).concat();
    let quadros = QUADROS_POR_PASSO as i64;
    trocar(
        &mut modelo,
        &formato([-1, 1, quadros, 32]),
        &formato([1, 1, -1, 32]),
    )?;
    Ok(modelo)
}

fn trocar(dados: &mut [u8], de: &[u8], para: &[u8]) -> Result<(), &'static str> {
    let mut lugares = dados
        .windows(de.len())
        .enumerate()
        .filter(|(_, trecho)| *trecho == de);
    let (Some((lugar, _)), None) = (lugares.next(), lugares.next()) else {
        return Err("embedding_model.onnx não é o arquivo esperado");
    };
    dados[lugar..lugar + para.len()].copy_from_slice(para);
    Ok(())
}

/// Guarda o que já ouviu, então aceita o som aos poucos.
pub struct Extrator {
    modelos: Arc<Modelos>,
    nucleo: Arc<ThreadPool>,
    contexto: [f32; CONTEXTO],
    quadros: Vec<f32>,
    ignorar: usize,
}

impl Extrator {
    pub fn novo(modelos: Arc<Modelos>) -> Self {
        Self {
            modelos,
            // Um núcleo basta, e deixa os outros livres para o resto do servidor.
            nucleo: Arc::new(ThreadPool::with_num_threads(1)),
            contexto: [0.0; CONTEXTO],
            quadros: Vec::new(),
            ignorar: QUADROS_INICIAIS,
        }
    }

    /// Recebe blocos inteiros de 80 ms, na escala de 16 bits, e devolve os passos que eles completam.
    pub fn passos(&mut self, som: &[f32]) -> Vec<Passo> {
        let (blocos, sobra) = som.as_chunks::<BLOCO>();
        assert!(
            sobra.is_empty(),
            "o som precisa vir em blocos inteiros de 80 ms"
        );
        for bloco in blocos {
            let entrada = [&self.contexto[..], bloco].concat();
            self.contexto.copy_from_slice(&bloco[BLOCO - CONTEXTO..]);
            // Um bloco por vez: o modelo compara cada som com o mais alto do lote, e o lote mudaria o resultado.
            let espectro = self.rodar(&self.modelos.espectro, &[1, entrada.len()], &entrada);
            let novos = &espectro[std::mem::take(&mut self.ignorar) * FAIXAS..];
            self.quadros
                .extend(novos.iter().map(|valor| valor / 10.0 + 2.0));
        }

        let prontos = self.quadros.len() / FAIXAS;
        if prontos < QUADROS_POR_PASSO {
            return Vec::new();
        }
        let total = (prontos - QUADROS_POR_PASSO) / QUADROS_POR_BLOCO + 1;
        let quadros = QUADROS_POR_PASSO + (total - 1) * QUADROS_POR_BLOCO;
        // A saída vem com os 96 números na frente: primeiro o número 0 de todos os passos, depois o 1, e assim por diante.
        let fala = self.rodar(
            &self.modelos.fala,
            &[1, quadros, FAIXAS, 1],
            &self.quadros[..quadros * FAIXAS],
        );
        self.quadros.drain(..total * QUADROS_POR_BLOCO * FAIXAS);
        (0..total)
            .map(|passo| std::array::from_fn(|numero| fala[numero * total + passo]))
            .collect()
    }

    fn rodar(&self, modelo: &Model, formato: &[usize], dados: &[f32]) -> Vec<f32> {
        let mut opcoes = RunOptions::default();
        opcoes.thread_pool = Some(self.nucleo.clone());
        let entrada = TensorView::from_data(formato, dados);
        let saida: Tensor<f32> = modelo
            .run_one(entrada.into(), Some(opcoes))
            .expect("o modelo já rodou com este formato na abertura")
            .try_into()
            .expect("o modelo devolve números reais");
        saida.to_vec()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::apoio;

    #[test]
    fn repete_as_contas_do_modelo_original() {
        let Some(modelos) = apoio::modelos() else {
            return;
        };
        let som = apoio::numeros("som.f32");
        let esperado = apoio::numeros("passos.f32");

        let passos = Extrator::novo(modelos).passos(&som);

        assert_eq!(passos.len() * TAMANHO, esperado.len());
        let diferenca = maior_diferenca(passos.as_flattened(), &esperado);
        assert!(diferenca < 0.001, "diferença de {diferenca}");
    }

    #[test]
    fn da_no_mesmo_ouvir_aos_poucos_ou_de_uma_vez() {
        let Some(modelos) = apoio::modelos() else {
            return;
        };
        let som = apoio::numeros("som.f32");
        let de_uma_vez = Extrator::novo(modelos.clone()).passos(&som);

        for blocos_por_vez in [1, 2, 5] {
            let mut extrator = Extrator::novo(modelos.clone());
            let aos_poucos: Vec<Passo> = som
                .chunks(blocos_por_vez * BLOCO)
                .flat_map(|som| extrator.passos(som))
                .collect();
            assert_eq!(aos_poucos.len(), de_uma_vez.len());
            let diferenca = maior_diferenca(aos_poucos.as_flattened(), de_uma_vez.as_flattened());
            assert!(
                diferenca < 0.001,
                "{blocos_por_vez} blocos por vez: diferença de {diferenca}"
            );
        }
    }

    #[test]
    fn recusa_um_modelo_diferente() {
        assert!(aceitar_varios_passos(vec![0; 100]).is_err());
    }

    fn maior_diferenca(a: &[f32], b: &[f32]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }
}
