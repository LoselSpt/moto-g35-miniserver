//! Guarda passos em arquivo e monta a base de sons comuns, que ensina quando não acordar.

use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastrand::Rng;

use crate::atributos::{BLOCO, Extrator, Modelos, Passo, TAMANHO, TAXA};
use crate::paralelo;
use crate::som::{self, Ambiente, Eco};

/// Cada número é guardado em 16 bits, com esta precisão.
const PRECISAO: f32 = 256.0;
/// A base é dividida para que o treino possa se testar em falas que não viu.
pub const PARTES: usize = 8;
const SEGUNDOS_DE_FUNDO: usize = 240;
/// O número muda quando a base passa a ser montada de outro jeito.
const ARQUIVO: &str = "base-2.bin";

fn para_bytes(passos: &[Passo]) -> Vec<u8> {
    passos
        .iter()
        .flatten()
        .flat_map(|numero| ((numero * PRECISAO).round() as i16).to_le_bytes())
        .collect()
}

fn de_bytes(bytes: &[u8]) -> Vec<Passo> {
    let numeros: Vec<f32> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|&par| f32::from(i16::from_le_bytes(par)) / PRECISAO)
        .collect();
    numeros.as_chunks::<TAMANHO>().0.to_vec()
}

/// Quanto tempo de som cabe em um arquivo de passos deste tamanho.
pub fn segundos(bytes: u64) -> f32 {
    (bytes / (TAMANHO * size_of::<i16>()) as u64) as f32 * BLOCO as f32 / TAXA as f32
}

/// Acrescenta passos ao fim do arquivo.
pub fn acrescentar(arquivo: &Path, passos: &[Passo]) -> io::Result<()> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(arquivo)?
        .write_all(&para_bytes(passos))
}

/// Um arquivo que ainda não existe vale como vazio.
pub fn ler(arquivo: &Path) -> io::Result<Vec<Passo>> {
    match fs::read(arquivo) {
        Ok(bytes) => Ok(de_bytes(&bytes)),
        Err(erro) if erro.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(erro) => Err(erro),
    }
}

/// Fala comum em português e música: em passos, para ensinar o que ignorar. Parte da fala também fica em som, para
/// imitar a TV ao fundo.
pub struct Base {
    pub partes: Vec<Vec<Passo>>,
    pub fundo: Vec<f32>,
}

impl Base {
    pub fn abrir(pasta: &Path) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let arquivo = pasta.join(ARQUIVO);
        let passos =
            de_bytes(&fs::read(&arquivo).map_err(|erro| format!("{}: {erro}", arquivo.display()))?);
        if passos.len() < PARTES {
            return Err(format!("{} está vazio", arquivo.display()).into());
        }
        Ok(Self {
            partes: passos
                .chunks(passos.len().div_ceil(PARTES))
                .map(<[Passo]>::to_vec)
                .collect(),
            fundo: som::ler_wav(&pasta.join("fundo.wav"))?,
        })
    }

    /// Monta a base a partir de uma pasta com gravações de fala em WAV, mono, a 16 kHz.
    pub fn criar(
        gravacoes: &Path,
        destino: &Path,
        modelos: &Arc<Modelos>,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        let mut arquivos: Vec<PathBuf> = fs::read_dir(gravacoes)?
            .map(|item| item.map(|item| item.path()))
            .collect::<Result<_, _>>()?;
        arquivos.retain(|arquivo| {
            arquivo
                .extension()
                .is_some_and(|extensao| extensao == "wav")
        });
        arquivos.sort();
        if arquivos.len() < PARTES {
            return Err(format!(
                "{} precisa ter pelo menos {PARTES} arquivos WAV",
                gravacoes.display()
            )
            .into());
        }

        let falas = paralelo::mapear(&arquivos, |arquivo| som::ler_wav(arquivo));
        let mut falas = falas.into_iter().collect::<Result<Vec<_>, _>>()?;
        for fala in &mut falas {
            som::padronizar(fala);
        }

        let partes: Vec<usize> = (0..PARTES).collect();
        let passos = paralelo::mapear(&partes, |&parte| {
            let mut sorte = Rng::with_seed(parte as u64);
            let mut som: Vec<f32> = falas
                .iter()
                .skip(parte)
                .step_by(PARTES)
                .flat_map(|fala| ouvir(fala, &mut sorte))
                .collect();
            som.extend(sem_fala(&mut sorte));
            som.truncate(som.len() / BLOCO * BLOCO);
            let mut extrator = Extrator::novo(modelos.clone());
            som.chunks(64 * BLOCO)
                .flat_map(|som| extrator.passos(som))
                .collect::<Vec<_>>()
        });
        fs::create_dir_all(destino)?;
        fs::write(destino.join(ARQUIVO), para_bytes(&passos.concat()))?;

        let mut fundo: Vec<f32> = falas.concat();
        fundo.truncate(SEGUNDOS_DE_FUNDO * TAXA);
        som::ajustar_volume(&mut fundo, -20.0);
        som::gravar_wav(&destino.join("fundo.wav"), &fundo)?;
        Ok(())
    }
}

/// Como a fala chegaria ao celular: com volume, eco e ruído variados. O eco é o mesmo que o treino usa na palavra.
/// Se só a palavra tivesse eco, a rede aprenderia a acordar com o eco.
fn ouvir(fala: &[f32], sorte: &mut Rng) -> Vec<f32> {
    let ambiente = Ambiente {
        fundo: None,
        eco: (sorte.f32() < 0.8).then(|| Eco::sorteado(sorte)),
        volume: -42.0 + 26.0 * sorte.f32(),
    };
    som::encenar(fala, 0, 0, &ambiente, sorte).som
}

/// Meio minuto de sala vazia, do quase silêncio ao ventilador ligado, e meio minuto de música.
fn sem_fala(sorte: &mut Rng) -> Vec<f32> {
    let vazia = (0..6).flat_map(|_| {
        let mut som = som::ruido(5 * TAXA, sorte);
        som::ajustar_volume(&mut som, -80.0 + 55.0 * sorte.f32());
        som
    });
    let mut som: Vec<f32> = vazia.collect();
    for _ in 0..6 {
        let mut musica = som::musica(5 * TAXA, sorte);
        som::ajustar_volume(&mut musica, -45.0 + 28.0 * sorte.f32());
        som.extend(musica);
    }
    som
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn passos_voltam_do_arquivo_e_se_acumulam() {
        let arquivo =
            std::env::temp_dir().join(format!("miniserver-voz-{}.bin", std::process::id()));
        let passo: Passo = std::array::from_fn(|i| i as f32 - 48.25);
        assert!(ler(&arquivo).unwrap().is_empty());

        acrescentar(&arquivo, &[passo]).unwrap();
        acrescentar(&arquivo, &[[0.0; TAMANHO], passo]).unwrap();
        let lidos = ler(&arquivo).unwrap();
        fs::remove_file(&arquivo).unwrap();

        assert_eq!(lidos, [passo, [0.0; TAMANHO], passo]);
    }
}
