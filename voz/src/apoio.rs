//! Apoio dos testes.

use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use fastrand::Rng;

use crate::atributos::{Modelos, TAXA};
use crate::base::{Base, PARTES};
use crate::detector::Detector;
use crate::som;
use crate::treino::{self, Comando, Material, Relatorio};

fn projeto() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Os modelos não ficam no Git: `pc/publicar-voz.ps1` os baixa. Sem eles, os testes que os usam são pulados.
pub fn modelos() -> Option<Arc<Modelos>> {
    let pasta = projeto().join("modelos");
    if !pasta.join("embedding_model.onnx").exists() {
        eprintln!("teste pulado: faltam os modelos em {}", pasta.display());
        return None;
    }
    Some(Arc::new(Modelos::abrir(&pasta).unwrap()))
}

pub fn dados(nome: &str) -> PathBuf {
    projeto().join("tests/dados").join(nome)
}

/// Lê uma lista de números de 32 bits.
pub fn numeros(nome: &str) -> Vec<f32> {
    let bytes = std::fs::read(dados(nome)).unwrap();
    bytes
        .as_chunks()
        .0
        .iter()
        .map(|&numero| f32::from_le_bytes(numero))
        .collect()
}

/// Pasta que some no fim do teste.
pub struct PastaTemporaria(pub PathBuf);

impl PastaTemporaria {
    pub fn nova() -> Self {
        static VEZ: AtomicUsize = AtomicUsize::new(0);
        let nome = format!(
            "miniserver-voz-{}-{}",
            std::process::id(),
            VEZ.fetch_add(1, Ordering::Relaxed)
        );
        let pasta = std::env::temp_dir().join(nome);
        std::fs::create_dir_all(&pasta).unwrap();
        Self(pasta)
    }
}

impl Drop for PastaTemporaria {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Duas ressonâncias por sílaba, como nas vogais.
type Silabas = &'static [(f32, f32)];

pub const PALAVRA: Silabas = &[(750.0, 1250.0), (420.0, 2100.0), (450.0, 850.0)];
pub const LIGA: Silabas = &[(300.0, 2300.0), (720.0, 1300.0), (300.0, 2300.0)];
pub const VOLTA: Silabas = &[(500.0, 900.0), (720.0, 1200.0), (320.0, 800.0)];

/// Uma fala inventada, sem a voz de ninguém. A cada vez sai com outra altura e outro ritmo.
pub fn falar(silabas: &[(f32, f32)], sorte: &mut Rng) -> Vec<f32> {
    let altura = 100.0 + 90.0 * sorte.f32();
    let duracao = (0.17 + 0.05 * sorte.f32()) * TAXA as f32;
    silabas
        .iter()
        .flat_map(|&(primeira, segunda)| {
            (0..duracao as usize).map(move |i| {
                let tempo = i as f32 / TAXA as f32;
                let voz: f32 = (1..(4000.0 / altura) as usize)
                    .map(|vez| {
                        let tom = vez as f32 * altura;
                        let perto = |ressonancia: f32, largura: f32| {
                            1.0 / (1.0 + ((tom - ressonancia) / largura).powi(2))
                        };
                        (perto(primeira, 90.0) + 0.5 * perto(segunda, 140.0))
                            * (TAU * tom * tempo * (1.0 - 0.1 * tempo)).sin()
                    })
                    .sum();
                3000.0 * voz * (PI * i as f32 / duracao).sin().sqrt()
            })
        })
        .collect()
}

/// Conversa inventada, com sílabas e pausas sorteadas.
pub fn conversa(segundos: usize, sorte: &mut Rng) -> Vec<f32> {
    let mut som = Vec::new();
    while som.len() < segundos * TAXA {
        let silabas: Vec<(f32, f32)> = (0..sorte.usize(1..5))
            .map(|_| (280.0 + 500.0 * sorte.f32(), 800.0 + 1500.0 * sorte.f32()))
            .collect();
        som.extend(falar(&silabas, sorte));
        som.resize(som.len() + sorte.usize(..TAXA / 3), 0.0);
    }
    som.truncate(segundos * TAXA);
    som
}

/// O que o microfone ouviria: as falas, cada uma no segundo pedido, sobre um chiado baixo.
pub fn gravacao(segundos: usize, falas: &[(f32, Vec<f32>)]) -> Vec<f32> {
    let mut som = som::ruido(segundos * TAXA, &mut Rng::with_seed(9));
    som::ajustar_volume(&mut som, -60.0);
    for (quando, fala) in falas {
        let inicio = (quando * TAXA as f32) as usize;
        som[inicio..]
            .iter_mut()
            .zip(fala)
            .for_each(|(amostra, voz)| *amostra += voz);
    }
    som
}

pub struct Treinados {
    pub palavra: (Arc<Detector>, Relatorio),
    pub comandos: (Arc<Detector>, Relatorio),
}

/// Treina uma vez só, com a voz inventada, e serve a todos os testes.
pub fn treinados() -> Option<&'static Treinados> {
    static TREINADOS: OnceLock<Option<Treinados>> = OnceLock::new();
    TREINADOS
        .get_or_init(|| {
            let modelos = modelos()?;
            let sorte = &mut Rng::with_seed(3);
            let pasta = PastaTemporaria::nova();
            for parte in 0..PARTES {
                som::gravar_wav(&pasta.0.join(format!("{parte}.wav")), &conversa(20, sorte))
                    .unwrap();
            }
            Base::criar(&pasta.0, &pasta.0.join("base"), &modelos).unwrap();
            let base = Base::abrir(&pasta.0.join("base")).unwrap();
            let material = Material {
                modelos: &modelos,
                base: &base,
                sala: &[],
                enganos: &[],
            };
            let mut gravar = |silabas, vezes| -> Vec<_> {
                (0..vezes)
                    .map(|_| som::recortar(&gravacao(2, &[(0.6, falar(silabas, sorte))])).unwrap())
                    .collect()
            };

            let palavra = gravar(PALAVRA, 8);
            let comandos = [("liga", LIGA), ("volta", VOLTA)].map(|(id, silabas)| Comando {
                id: id.to_owned(),
                falas: gravar(silabas, 4),
            });
            let (ativacao, da_palavra) =
                treino::palavra(&material, "palavra", &palavra, &[], &|_, _| {}).unwrap();
            let (escolha, dos_comandos) =
                treino::comandos(&material, &palavra, &comandos, &|_, _| {}).unwrap();
            Some(Treinados {
                palavra: (Arc::new(ativacao), da_palavra),
                comandos: (Arc::new(escolha), dos_comandos),
            })
        })
        .as_ref()
}
