//! Mede, recorta e modifica som. As amostras ficam na escala de 16 bits, como saem do microfone.

use std::error::Error;
use std::f32::consts::TAU;
use std::fmt;
use std::ops::Range;
use std::path::Path;

use fastrand::Rng;
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

use crate::atributos::TAXA;

const MAXIMO: f32 = 32_768.0;
/// O nível é medido a cada 10 ms, em trechos de 20 ms.
const PULO: usize = TAXA / 100;

const FORMATO: WavSpec = WavSpec {
    channels: 1,
    sample_rate: TAXA as u32,
    bits_per_sample: 16,
    sample_format: SampleFormat::Int,
};

pub fn ler_wav(arquivo: &Path) -> Result<Vec<f32>, Box<dyn Error + Send + Sync>> {
    let com_nome = |erro: hound::Error| format!("{}: {erro}", arquivo.display());
    let mut wav = WavReader::open(arquivo).map_err(com_nome)?;
    let formato = wav.spec();
    if (formato.channels, formato.sample_rate) != (FORMATO.channels, FORMATO.sample_rate) {
        return Err(format!("{}: precisa ser mono, a 16 kHz", arquivo.display()).into());
    }
    let som = match (formato.sample_format, formato.bits_per_sample) {
        (SampleFormat::Float, _) => wav
            .samples::<f32>()
            .map(|a| a.map(|a| a * MAXIMO))
            .collect(),
        (SampleFormat::Int, 16) => wav.samples::<i16>().map(|a| a.map(f32::from)).collect(),
        (SampleFormat::Int, bits) => {
            return Err(format!("{}: {bits} bits", arquivo.display()).into());
        }
    };
    Ok(Result::<_, hound::Error>::map_err(som, com_nome)?)
}

pub fn gravar_wav(arquivo: &Path, som: &[f32]) -> Result<(), hound::Error> {
    let mut wav = WavWriter::create(arquivo, FORMATO)?;
    for &amostra in som {
        wav.write_sample(amostra as i16)?;
    }
    wav.finalize()
}

/// Lê o som como ele sai do microfone: amostras de 16 bits, uma depois da outra.
pub fn de_bytes(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks()
        .0
        .iter()
        .map(|&par| f32::from(i16::from_le_bytes(par)))
        .collect()
}

pub fn para_bytes(som: &[f32]) -> Vec<u8> {
    som.iter()
        .flat_map(|&amostra| (amostra as i16).to_le_bytes())
        .collect()
}

fn intensidade(som: &[f32]) -> f32 {
    (som.iter().map(|a| a * a).sum::<f32>() / som.len().max(1) as f32).sqrt()
}

/// Volume em decibéis: 0 é o máximo que o microfone registra e -96 é silêncio total.
pub fn decibeis(som: &[f32]) -> f32 {
    20.0 * (intensidade(som).max(0.5) / MAXIMO).log10()
}

fn vezes(decibeis: f32) -> f32 {
    10f32.powf(decibeis / 20.0)
}

/// Por que uma gravação não serve para o treino.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Recusa {
    SemFala,
    CortouComeco,
    CortouFim,
    Estourou,
}

impl fmt::Display for Recusa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SemFala => "Não consegui separar a sua voz do ruído. Fale mais perto ou diminua o som do ambiente.",
            Self::CortouComeco => "O começo ficou cortado. Espere aparecer \"Fale agora\".",
            Self::CortouFim => "O fim ficou cortado. Fale logo que aparecer \"Fale agora\".",
            Self::Estourou => "O som estourou. Fale mais longe ou mais baixo.",
        })
    }
}

/// Encontra o trecho em que alguém fala.
pub fn achar_fala(som: &[f32]) -> Result<Range<usize>, Recusa> {
    const PAUSA_DENTRO_DA_FALA: usize = 30;
    const FALA_MINIMA: usize = 15;
    const MARGEM: usize = 3;
    const BORDA: usize = 2;

    let estouradas = som.iter().filter(|a| a.abs() >= MAXIMO - 8.0).count();
    if estouradas * 500 > som.len() {
        return Err(Recusa::Estourou);
    }

    // Tirar os graves deixa a voz na frente de ventilador, trânsito e vibração.
    let agudo: Vec<f32> = som.windows(2).map(|par| par[1] - 0.95 * par[0]).collect();
    let niveis: Vec<f32> = agudo
        .windows(2 * PULO)
        .step_by(PULO)
        .map(decibeis)
        .collect();
    let mut em_ordem = niveis.clone();
    em_ordem.sort_by(f32::total_cmp);
    let (Some(&pico), Some(&ruido)) = (em_ordem.last(), em_ordem.get(em_ordem.len() / 4)) else {
        return Err(Recusa::SemFala);
    };
    if pico - ruido < 12.0 {
        return Err(Recusa::SemFala);
    }

    let corte = (ruido + 6.0).max(pico - 26.0);
    let mut trechos: Vec<Range<usize>> = Vec::new();
    for quadro in (0..niveis.len()).filter(|&quadro| niveis[quadro] >= corte) {
        match trechos.last_mut() {
            Some(ultimo) if quadro - ultimo.end <= PAUSA_DENTRO_DA_FALA => ultimo.end = quadro + 1,
            _ => trechos.push(quadro..quadro + 1),
        }
    }
    let energia = |trecho: &Range<usize>| {
        niveis[trecho.clone()]
            .iter()
            .map(|n| n - corte)
            .sum::<f32>()
    };
    let fala = trechos
        .into_iter()
        .filter(|trecho| trecho.len() >= FALA_MINIMA)
        .max_by(|a, b| energia(a).total_cmp(&energia(b)))
        .ok_or(Recusa::SemFala)?;

    if fala.start < BORDA {
        return Err(Recusa::CortouComeco);
    }
    if fala.end + BORDA > niveis.len() {
        return Err(Recusa::CortouFim);
    }
    let inicio = fala.start.saturating_sub(MARGEM) * PULO;
    let fim = ((fala.end + 1 + MARGEM) * PULO).min(som.len());
    Ok(inicio..fim)
}

/// Só a fala, com o volume padronizado.
pub fn recortar(som: &[f32]) -> Result<Vec<f32>, Recusa> {
    let mut fala = som[achar_fala(som)?].to_vec();
    padronizar(&mut fala);
    Ok(fala)
}

pub fn padronizar(som: &mut [f32]) {
    let forca = intensidade(som).max(f32::EPSILON);
    som.iter_mut().for_each(|a| *a /= forca);
}

/// Toca mais rápido e mais agudo (acima de 1) ou mais devagar e mais grave (abaixo de 1).
pub fn mudar_ritmo(som: &[f32], ritmo: f64) -> Vec<f32> {
    let em = |lugar: isize| som[lugar.clamp(0, som.len() as isize - 1) as usize];
    (0..(som.len() as f64 / ritmo) as usize)
        .map(|i| {
            let lugar = i as f64 * ritmo;
            let (base, t) = (lugar as isize, lugar.fract() as f32);
            let [a, b, c, d] = [em(base - 1), em(base), em(base + 1), em(base + 2)];
            b + 0.5
                * t
                * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        })
        .collect()
}

/// Ruído parecido com o de uma sala, com mais graves do que agudos.
pub fn ruido(tamanho: usize, sorte: &mut Rng) -> Vec<f32> {
    let [mut a, mut b, mut c] = [0f32; 3];
    let mut som: Vec<f32> = (0..tamanho)
        .map(|_| {
            let branco = sorte.f32() * 2.0 - 1.0;
            a = 0.99765 * a + 0.099046 * branco;
            b = 0.963 * b + 0.2965164 * branco;
            c = 0.57 * c + 1.0526913 * branco;
            a + b + c + 0.1848 * branco
        })
        .collect();
    padronizar(&mut som);
    som
}

/// Uma música inventada, com acordes, baixo, melodia e batida sorteados. Imita a trilha da TV.
pub fn musica(tamanho: usize, sorte: &mut Rng) -> Vec<f32> {
    /// Distância de cada nota da escala até a primeira, em meios-tons.
    const ESCALA: [f32; 8] = [0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0, 12.0];
    const RAIZES: [f32; 4] = [0.0, 5.0, 7.0, 9.0];

    let segundos = |segundos: f32| segundos * TAXA as f32;
    let meia_batida = segundos(30.0 / (70.0 + 80.0 * sorte.f32())) as usize;
    let [tem_acordes, tem_melodia, tem_ritmo] = [0.85, 0.7, 0.7].map(|chance| sorte.f32() < chance);
    let grave = 55.0 * 2f32.powf(sorte.f32());
    let abafado = 0.5 + 1.2 * sorte.f32();
    let dura = segundos(0.15 + 0.8 * sorte.f32());

    let mut som = vec![0.0; tamanho];
    let mut raiz = 0.0;
    for (vez, comeco) in (sorte.usize(..2 * meia_batida)..tamanho)
        .step_by(meia_batida)
        .enumerate()
    {
        let daqui = &mut som[comeco..];
        let mut tocar = |oitava: f32, meios_tons: f32, forca: f32, dura: f32| {
            let tom = grave * 2f32.powf(oitava + meios_tons / 12.0);
            nota(daqui, tom, abafado, forca, dura);
        };
        if vez % 8 == 0 {
            raiz = RAIZES[sorte.usize(..RAIZES.len())];
        }
        if vez % 4 == 0 && tem_acordes {
            for intervalo in [0.0, 4.0, 7.0] {
                tocar(2.0, raiz + intervalo, 0.5, 2.0 * dura);
            }
        }
        if vez % 2 == 0 {
            tocar(0.0, raiz, 0.8, dura);
        }
        if tem_melodia && sorte.f32() < 0.6 {
            tocar(3.0, ESCALA[sorte.usize(..ESCALA.len())], 0.7, 0.6 * dura);
        }
        if tem_ritmo {
            let (forca, dura) = if vez % 4 == 2 {
                (0.9, 0.06)
            } else {
                (0.35, 0.02)
            };
            batida(daqui, forca, segundos(dura), sorte);
        }
    }
    padronizar(&mut som);
    som
}

/// Soma ao som uma nota com até oito harmônicos, que cai a um terço da força em `dura` amostras.
fn nota(som: &mut [f32], tom: f32, abafado: f32, forca: f32, dura: f32) {
    const SUBIDA: f32 = 80.0;
    let queda = (-1.0 / dura).exp();
    for harmonico in (1..=8).map(|vez| vez as f32) {
        let frequencia = tom * harmonico;
        if frequencia > 7000.0 {
            break;
        }
        // Girar um ponto em volta do centro dá a mesma onda do seno, com muito menos conta.
        let (seno, cosseno) = (TAU * frequencia / TAXA as f32).sin_cos();
        let (mut x, mut y) = (0.0, forca / harmonico.powf(abafado));
        for (i, amostra) in som.iter_mut().take((4.0 * dura) as usize).enumerate() {
            (x, y) = (
                (x * cosseno + y * seno) * queda,
                (y * cosseno - x * seno) * queda,
            );
            *amostra += x * (i as f32 / SUBIDA).min(1.0);
        }
    }
}

/// Soma ao som uma batida de percussão: um chiado curto.
fn batida(som: &mut [f32], forca: f32, dura: f32, sorte: &mut Rng) {
    let mut anterior = 0.0;
    for (i, amostra) in som.iter_mut().take((5.0 * dura) as usize).enumerate() {
        let branco = sorte.f32() * 2.0 - 1.0;
        *amostra += forca * (branco - 0.7 * anterior) * (-(i as f32) / dura).exp();
        anterior = branco;
    }
}

#[derive(Clone, Copy)]
pub struct Eco {
    /// Segundos que o som leva para sumir.
    pub duracao: f32,
    /// Quantos decibéis o eco fica acima da voz que chega direto. Perto do microfone é negativo. Do outro lado da
    /// sala, o eco passa a voz.
    pub forca: f32,
}

impl Eco {
    /// De quem fala ao lado do celular até quem está no sofá.
    pub fn sorteado(sorte: &mut Rng) -> Self {
        Self {
            duracao: 0.15 + 0.45 * sorte.f32(),
            forca: -12.0 + 22.0 * sorte.f32(),
        }
    }
}

/// Som com o eco de uma sala, no mesmo volume de antes. O resultado é mais longo do que a entrada.
pub fn ecoar(som: &[f32], eco: Eco, sorte: &mut Rng) -> Vec<f32> {
    const REFLEXOS_POR_SEGUNDO: f32 = 1200.0;

    let duracao = eco.duracao;
    let reflexos: Vec<(usize, f32)> = (0..(duracao * REFLEXOS_POR_SEGUNDO) as usize)
        .map(|_| {
            let quando = sorte.f32().max(0.005);
            let sinal = if sorte.bool() { 1.0 } else { -1.0 };
            (
                (quando * duracao * TAXA as f32) as usize,
                sinal * (-6.9 * quando).exp(),
            )
        })
        .collect();
    let total = reflexos
        .iter()
        .map(|(_, forca)| forca * forca)
        .sum::<f32>()
        .sqrt()
        .max(f32::EPSILON);

    // Juntos, a voz direta e o eco somam a mesma energia da voz sozinha.
    let direta = 1.0 / (1.0 + vezes(2.0 * eco.forca)).sqrt();
    let mut saida: Vec<f32> = som.iter().map(|amostra| direta * amostra).collect();
    saida.resize(som.len() + (duracao * TAXA as f32) as usize / 2, 0.0);
    for (atraso, forca) in reflexos {
        let forca = direta * vezes(eco.forca) * forca / total;
        for (destino, amostra) in saida.iter_mut().skip(atraso).zip(som) {
            *destino += forca * amostra;
        }
    }
    saida
}

/// Onde a fala acontece: o que toca ao fundo, o eco da sala e o volume que chega ao microfone.
pub struct Ambiente<'a> {
    /// Som de fundo e quantos decibéis a voz está acima dele.
    pub fundo: Option<(&'a [f32], f32)>,
    pub eco: Option<Eco>,
    pub volume: f32,
}

/// Uma fala dentro de um ambiente simulado, com a posição em que ela começa e termina.
pub struct Cena {
    pub som: Vec<f32>,
    pub fala: Range<usize>,
}

/// `fala` precisa estar com o volume padronizado. O fundo se repete se for curto.
pub fn encenar(
    fala: &[f32],
    antes: usize,
    depois: usize,
    ambiente: &Ambiente,
    sorte: &mut Rng,
) -> Cena {
    let com_eco = match ambiente.eco {
        Some(eco) => &ecoar(fala, eco, sorte),
        None => fala,
    };
    let fim = antes + fala.len();
    let tamanho = (antes + com_eco.len()).max(fim + depois);

    let mut som = ruido(tamanho, sorte);
    som.iter_mut().for_each(|a| *a *= vezes(-30.0));
    if let Some((fundo, distancia)) = ambiente.fundo {
        let forca = vezes(-distancia) / intensidade(fundo).max(f32::EPSILON);
        som.iter_mut()
            .zip(fundo.iter().cycle())
            .for_each(|(a, fundo)| *a += forca * fundo);
    }
    som[antes..]
        .iter_mut()
        .zip(com_eco)
        .for_each(|(a, fala)| *a += fala);
    ajustar_volume(&mut som, ambiente.volume);
    Cena {
        som,
        fala: antes..fim,
    }
}

/// Aplica o volume a um som padronizado e corta o que passar do limite do microfone.
pub fn ajustar_volume(som: &mut [f32], volume: f32) {
    let forca = vezes(volume) * MAXIMO;
    som.iter_mut()
        .for_each(|a| *a = (*a * forca).clamp(-MAXIMO, MAXIMO - 1.0));
}

#[cfg(test)]
mod testes {
    use super::*;

    const SEGUNDO: usize = TAXA;

    /// Um tom com a duração pedida, no meio de 2,5 s de ruído.
    fn gravacao(volume_do_ruido: f32, inicio: f32, duracao: f32) -> Vec<f32> {
        let mut som = ruido(SEGUNDO * 5 / 2, &mut Rng::with_seed(1));
        ajustar_volume(&mut som, volume_do_ruido);
        let inicio = (inicio * TAXA as f32) as usize;
        let fim = (inicio + (duracao * TAXA as f32) as usize).min(som.len());
        for (i, amostra) in som[inicio..fim].iter_mut().enumerate() {
            *amostra += 6000.0 * (i as f32 * 0.4).sin();
        }
        som
    }

    #[test]
    fn acha_a_fala_no_meio_do_ruido() {
        let fala = achar_fala(&gravacao(-50.0, 0.8, 0.6)).unwrap();
        let perto =
            |lugar: usize, segundos: f32| (lugar as f32 / TAXA as f32 - segundos).abs() < 0.06;
        assert!(perto(fala.start, 0.8) && perto(fala.end, 1.4), "{fala:?}");
    }

    #[test]
    fn explica_por_que_a_gravacao_nao_serve() {
        let mut estourada = gravacao(-50.0, 0.8, 0.6);
        estourada[15_000..16_000].fill(32_767.0);
        assert_eq!(achar_fala(&estourada), Err(Recusa::Estourou));
        assert_eq!(achar_fala(&gravacao(-50.0, 0.0, 0.0)), Err(Recusa::SemFala));
        assert_eq!(
            achar_fala(&gravacao(-50.0, 0.0, 0.6)),
            Err(Recusa::CortouComeco)
        );
        assert_eq!(
            achar_fala(&gravacao(-50.0, 2.0, 0.6)),
            Err(Recusa::CortouFim)
        );
        assert_eq!(achar_fala(&[]), Err(Recusa::SemFala));
    }

    #[test]
    fn um_estalo_nao_e_fala() {
        assert_eq!(
            achar_fala(&gravacao(-50.0, 1.0, 0.04)),
            Err(Recusa::SemFala)
        );
    }

    #[test]
    fn mudar_o_ritmo_muda_a_duracao() {
        let som: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.05).sin()).collect();
        assert_eq!(mudar_ritmo(&som, 1.0), som);
        assert_eq!(mudar_ritmo(&som, 1.25).len(), 1280);
        assert!((mudar_ritmo(&som, 0.5)[401] - (200.5f32 * 0.05).sin()).abs() < 0.001);
    }

    #[test]
    fn o_eco_alonga_o_som_sem_mudar_a_energia() {
        let sorte = &mut Rng::with_seed(4);
        let fala = ruido(SEGUNDO, sorte);
        let energia = |som: &[f32]| som.iter().map(|a| a * a).sum::<f32>();
        for forca in [-12.0, 0.0, 10.0] {
            let eco = Eco {
                duracao: 0.5,
                forca,
            };
            let com_eco = ecoar(&fala, eco, sorte);
            assert_eq!(com_eco.len(), SEGUNDO + SEGUNDO / 4);
            let mudou = energia(&com_eco) / energia(&fala);
            assert!((0.7..1.4).contains(&mudou), "{forca} dB: {mudou}");
        }
    }

    #[test]
    fn cada_musica_e_diferente_e_nao_para_no_meio() {
        let musicas: Vec<Vec<f32>> = (0..20)
            .map(|semente| musica(4 * SEGUNDO, &mut Rng::with_seed(semente)))
            .collect();
        for musica in &musicas {
            assert_eq!(musica.len(), 4 * SEGUNDO);
            assert!((intensidade(musica) - 1.0).abs() < 1e-3);
            let trechos = musica[2 * SEGUNDO..].chunks(SEGUNDO);
            assert!(trechos.map(intensidade).all(|forca| forca > 0.05));
        }
        assert!(musicas.windows(2).all(|par| par[0] != par[1]));
    }

    #[test]
    fn encena_a_fala_com_o_fundo_na_distancia_pedida() {
        let sorte = &mut Rng::with_seed(7);
        let mut fala: Vec<f32> = (0..SEGUNDO).map(|i| (i as f32 * 0.3).sin()).collect();
        padronizar(&mut fala);
        let fundo = ruido(SEGUNDO, sorte);
        let ambiente = Ambiente {
            fundo: Some((&fundo, 10.0)),
            eco: Some(Eco {
                duracao: 0.4,
                forca: 6.0,
            }),
            volume: -30.0,
        };

        let cena = encenar(&fala, SEGUNDO, SEGUNDO / 2, &ambiente, sorte);

        assert_eq!(cena.fala, SEGUNDO..2 * SEGUNDO);
        assert!(cena.som.len() >= SEGUNDO * 5 / 2);
        let (so_fundo, com_fala) = (
            decibeis(&cena.som[..SEGUNDO]),
            decibeis(&cena.som[cena.fala]),
        );
        assert!((so_fundo + 40.0).abs() < 1.0, "fundo em {so_fundo} dB");
        assert!((com_fala + 29.0).abs() < 1.5, "fala em {com_fala} dB");
    }

    #[test]
    fn wav_volta_igual() {
        let arquivo =
            std::env::temp_dir().join(format!("miniserver-voz-{}.wav", std::process::id()));
        let som = [0.0, 1.0, -32_768.0, 32_767.0];
        gravar_wav(&arquivo, &som).unwrap();
        let lido = ler_wav(&arquivo).unwrap();
        std::fs::remove_file(&arquivo).unwrap();
        assert_eq!(lido, som);
    }
}
