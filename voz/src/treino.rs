//! Ensina o celular a reconhecer a palavra de ativação e os comandos a partir de poucas gravações.
//!
//! Cada gravação é repetida muitas vezes em salas simuladas, com TV ao fundo, eco e volumes diferentes.
//! Antes do treino final, o sistema se testa: cada gravação é ouvida por uma rede que não a conhecia.

use std::iter;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fastrand::Rng;
use serde::{Deserialize, Serialize};

use crate::atributos::{BLOCO, BLOCOS_ATE_O_PRIMEIRO_PASSO, Extrator, Modelos, Passo, TAXA};
use crate::base::{Base, PARTES};
use crate::detector::{DUVIDA, Detector, Escala, Escolha, PASSOS_PARA_ESCOLHER, Palpite};
use crate::paralelo;
use crate::rede::{Aula, Exemplo, Plano, Rede};
use crate::som::{self, Ambiente, Eco};

pub const GRAVACOES_DA_PALAVRA: usize = 6;
pub const GRAVACOES_POR_COMANDO: usize = 3;
/// Passos guardados a cada ativação sem querer.
pub const PASSOS_DO_ENGANO: usize = 20;

const VARIACOES_DA_PALAVRA: usize = 24;
const VARIACOES_DO_COMANDO: usize = 16;
const VARIACOES_DA_PARECIDA: usize = 8;
/// Nestes passos depois do fim da fala, a resposta certa ainda é a frase.
const ATRASOS: usize = 4;
/// Ao vivo, a ativação pode vir até estes passos antes do fim da palavra. Desde então, a resposta certa é esperar
/// pelo fim do comando.
const ADIANTAMENTO: usize = 6;
/// Perto do fim do comando, qualquer resposta serve.
const QUASE: usize = 2;
const RODIZIOS: usize = 4;
/// Quantos decibéis a voz fica acima da conversa de fundo no teste.
const CONVERSA: f32 = 10.0;
/// Depois de acordar, o detector fica 2 s sem acordar de novo.
const DESCANSO: usize = 25;
/// Quantas vezes por hora a fala comum pode fazer a assistente desconfiar. Sem um comando claro logo depois, a
/// desconfiança passa sem que ninguém perceba.
const DESCONFIANCAS_POR_HORA: f32 = 40.0;
/// Som de fundo de cada cena, em amostras.
const FUNDO: usize = 4 * TAXA;
const PASSOS_POR_HORA: f32 = 3600.0 * TAXA as f32 / BLOCO as f32;

/// Avisa a etapa e quanto dela já foi feito, de 0 a 1.
pub type Aviso<'a> = &'a (dyn Fn(&str, f32) + Sync);

pub struct Material<'a> {
    pub modelos: &'a Arc<Modelos>,
    pub base: &'a Base,
    /// Passos ouvidos na sala enquanto ninguém dizia a palavra.
    pub sala: &'a [Passo],
    /// Passos de cada vez que ela acordou sem querer, em grupos de `PASSOS_DO_ENGANO`.
    pub enganos: &'a [Passo],
}

pub struct Comando {
    pub id: String,
    pub falas: Vec<Vec<f32>>,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct Placar {
    pub certos: usize,
    pub total: usize,
}

impl Placar {
    fn anotar(&mut self, certo: bool) {
        self.certos += usize::from(certo);
        self.total += 1;
    }
}

/// O que esperar do modelo, medido só com falas que ficaram fora do treino.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Relatorio {
    pub quando: u64,
    pub gravacoes: usize,
    pub silencio: Placar,
    pub conversa: Placar,
    /// Falas entendidas como outra frase.
    pub trocas: Vec<(String, String)>,
    /// Ativações sem querer e quantas horas de fala comum foram ouvidas para contá-las.
    pub sem_querer: usize,
    pub horas: f32,
}

/// Uma fala já em passos.
struct Trecho {
    passos: Vec<Passo>,
    /// Quando a ativação já pode ter acontecido. Sem ela, é o começo do trecho.
    livre: usize,
    /// Quando a fala acabou.
    fim: usize,
}

/// Primeiro passo que ouviu tudo até esta amostra.
fn passo_que_ouviu(amostra: usize) -> usize {
    amostra
        .div_ceil(BLOCO)
        .saturating_sub(BLOCOS_ATE_O_PRIMEIRO_PASSO)
}

struct Estudio<'a> {
    material: &'a Material<'a>,
    escala: Escala,
    janela: usize,
}

impl Estudio<'_> {
    /// `antes` é a palavra de ativação dita antes da fala, com uma pausa.
    fn preparar(
        &self,
        antes: Option<&[f32]>,
        fala: &[f32],
        ambiente: &Ambiente,
        sorte: &mut Rng,
    ) -> Trecho {
        let mut tudo = antes.unwrap_or_default().to_vec();
        let ativacao = tudo.len();
        if antes.is_some() {
            tudo.resize(ativacao + sorte.usize(TAXA / 12..TAXA * 7 / 10), 0.0);
        }
        tudo.extend_from_slice(fala);

        // Antes da primeira resposta que interessa, precisa haver som suficiente para uma janela inteira. A fala
        // começa em qualquer ponto do bloco.
        let primeira = if antes.is_some() {
            ativacao.saturating_sub(ADIANTAMENTO * BLOCO)
        } else {
            tudo.len()
        };
        let silencio = ((BLOCOS_ATE_O_PRIMEIRO_PASSO + self.janela) * BLOCO)
            .saturating_sub(primeira)
            + sorte.usize(..BLOCO);
        let mut cena = som::encenar(&tudo, silencio, (ATRASOS + 2) * BLOCO, ambiente, sorte);
        cena.som.truncate(cena.som.len() / BLOCO * BLOCO);
        let passos = Extrator::novo(self.material.modelos.clone()).passos(&cena.som);
        Trecho {
            passos: passos
                .iter()
                .map(|passo| self.escala.aplicar(passo))
                .collect(),
            livre: antes.map_or(0, |_| {
                passo_que_ouviu(cena.fala.start + ativacao).saturating_sub(ADIANTAMENTO)
            }),
            fim: passo_que_ouviu(cena.fala.end),
        }
    }

    /// Uma variação para o treino: ritmo, fundo, eco e volume sorteados. O fundo vai do silêncio à TV tão alta quanto
    /// a voz.
    fn variar(&self, antes: Option<&[f32]>, fala: &[f32], sorte: &mut Rng) -> Trecho {
        let entre = |de: f32, ate: f32, sorte: &mut Rng| de + (ate - de) * sorte.f32();
        let ritmo = f64::from(entre(0.93, 1.07, sorte));
        let (antes, fala) = (
            antes.map(|palavra| som::mudar_ritmo(palavra, ritmo)),
            som::mudar_ritmo(fala, ritmo),
        );
        let conversa = &self.material.base.fundo[..self.fundo_de_teste()];
        let fundo = match sorte.f32() {
            ..0.2 => None,
            ..0.44 => Some(som::ruido(FUNDO, sorte)),
            ..0.64 => Some(som::musica(FUNDO, sorte)),
            ..0.83 => Some(com_musica(pedaco(conversa, sorte), sorte)),
            _ => Some(pedaco(conversa, sorte).to_vec()),
        };
        let ambiente = Ambiente {
            fundo: fundo
                .as_deref()
                .map(|fundo| (fundo, entre(0.0, 30.0, sorte))),
            eco: (sorte.f32() < 0.8).then(|| Eco::sorteado(sorte)),
            volume: entre(-42.0, -16.0, sorte),
        };
        self.preparar(antes.as_deref(), &fala, &ambiente, sorte)
    }

    /// Uma cena de teste, no silêncio ou com uma conversa que o treino não usou.
    fn testar(
        &self,
        antes: Option<&[f32]>,
        fala: &[f32],
        com_conversa: bool,
        sorte: &mut Rng,
    ) -> Trecho {
        let conversa = &self.material.base.fundo[self.fundo_de_teste()..];
        let ambiente = Ambiente {
            fundo: com_conversa.then(|| (pedaco(conversa, sorte), CONVERSA)),
            eco: Some(Eco::sorteado(sorte)),
            volume: -42.0 + 26.0 * sorte.f32(),
        };
        self.preparar(antes, fala, &ambiente, sorte)
    }

    fn fundo_de_teste(&self) -> usize {
        self.material.base.fundo.len() * 3 / 4
    }

    /// Janelas que terminam logo depois do fim da fala.
    fn no_fim<'a>(&'a self, trecho: &'a Trecho) -> impl Iterator<Item = &'a [f32]> {
        (0..ATRASOS).filter_map(|atraso| self.ate(trecho, trecho.fim + atraso))
    }

    /// Janelas que terminam depois da ativação, mas antes de o comando estar completo.
    fn no_meio<'a>(&'a self, trecho: &'a Trecho) -> impl Iterator<Item = &'a [f32]> {
        (trecho.livre..trecho.fim.saturating_sub(QUASE)).filter_map(|passo| self.ate(trecho, passo))
    }

    fn ate<'a>(&self, trecho: &'a Trecho, passo: usize) -> Option<&'a [f32]> {
        let fim = passo + 1;
        let comeco = fim.checked_sub(self.janela)?;
        trecho.passos.get(comeco..fim).map(<[Passo]>::as_flattened)
    }

    fn janelas<'a>(
        &self,
        partes: impl IntoIterator<Item = &'a Vec<Passo>>,
        pulo: usize,
    ) -> Vec<&'a [f32]> {
        partes
            .into_iter()
            .flat_map(|parte| {
                parte
                    .windows(self.janela)
                    .step_by(pulo)
                    .map(<[Passo]>::as_flattened)
            })
            .collect()
    }

    fn detector(&self, frases: Vec<String>, redes: Vec<Rede>) -> Detector {
        Detector {
            frases,
            janela: self.janela,
            escala: self.escala.clone(),
            redes,
            limiar: 0.0,
        }
    }
}

fn pedaco<'a>(som: &'a [f32], sorte: &mut Rng) -> &'a [f32] {
    let tamanho = FUNDO.min(som.len());
    let comeco = sorte.usize(..=som.len() - tamanho);
    &som[comeco..comeco + tamanho]
}

/// A TV costuma tocar música embaixo da fala.
fn com_musica(fala: &[f32], sorte: &mut Rng) -> Vec<f32> {
    let mut som = fala.to_vec();
    som::padronizar(&mut som);
    let forca = 0.3 + 0.7 * sorte.f32();
    som.iter_mut()
        .zip(som::musica(fala.len(), sorte))
        .for_each(|(amostra, musica)| *amostra += forca * musica);
    som
}

/// Junta à rede definitiva, a última, as que serviram para a prova.
fn reunir(mut detectores: Vec<Detector>) -> Detector {
    let mut detector = detectores.pop().expect("a última rede é a definitiva");
    detector
        .redes
        .extend(detectores.into_iter().flat_map(|outro| outro.redes));
    detector
}

/// A janela cobre a frase mais longa, com folga.
fn janela_para<'a>(falas: impl Iterator<Item = &'a Vec<f32>>, menor: usize, maior: usize) -> usize {
    let mais_longa = falas.map(Vec::len).max().unwrap_or(0);
    let blocos = (mais_longa + TAXA / 3).div_ceil(BLOCO);
    (blocos + 1)
        .saturating_sub(BLOCOS_ATE_O_PRIMEIRO_PASSO)
        .clamp(menor, maior)
}

/// Uma etapa do treino, que avisa o andamento conforme as partes ficam prontas.
struct Etapa<'a> {
    nome: &'a str,
    partes: usize,
    prontas: AtomicUsize,
    avisar: Aviso<'a>,
}

impl<'a> Etapa<'a> {
    fn nova(nome: &'a str, partes: usize, avisar: Aviso<'a>) -> Self {
        avisar(nome, 0.0);
        Self {
            nome,
            partes,
            prontas: AtomicUsize::new(0),
            avisar,
        }
    }

    fn avancar(&self) {
        let prontas = self.prontas.fetch_add(1, Ordering::Relaxed) + 1;
        (self.avisar)(self.nome, prontas as f32 / self.partes as f32);
    }
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |tempo| tempo.as_secs())
}

/// As partes da fala comum que ficam de fora em cada rodízio.
struct FalaComum {
    partes: Vec<Vec<Passo>>,
}

impl FalaComum {
    fn nova(material: &Material, escala: &Escala) -> Self {
        let na_escala = |passos: &[Passo]| {
            passos
                .iter()
                .map(|passo| escala.aplicar(passo))
                .collect::<Vec<_>>()
        };
        let sala = material
            .sala
            .chunks(material.sala.len().div_ceil(PARTES).max(1));
        Self {
            partes: material
                .base
                .partes
                .iter()
                .map(Vec::as_slice)
                .chain(sala)
                .map(na_escala)
                .collect(),
        }
    }

    fn separar(&self, rodizio: usize) -> (Vec<&Vec<Passo>>, Vec<&Vec<Passo>>) {
        let (fora, dentro): (Vec<_>, Vec<_>) = self
            .partes
            .iter()
            .enumerate()
            .partition(|(parte, _)| parte % RODIZIOS == rodizio);
        let sem_numero =
            |partes: Vec<(usize, _)>| partes.into_iter().map(|(_, parte)| parte).collect();
        (sem_numero(dentro), sem_numero(fora))
    }
}

/// Treina a palavra que acorda a assistente. As falas já vêm recortadas.
pub fn palavra(
    material: &Material,
    nome: &str,
    falas: &[Vec<f32>],
    parecidas: &[Vec<f32>],
    avisar: Aviso,
) -> Result<(Detector, Relatorio), String> {
    if falas.len() < GRAVACOES_DA_PALAVRA {
        return Err(format!(
            "Grave a palavra pelo menos {GRAVACOES_DA_PALAVRA} vezes."
        ));
    }
    let estudio = Estudio {
        material,
        escala: Escala::medir(&material.base.partes),
        janela: janela_para(falas.iter(), 6, 16),
    };
    let comum = FalaComum::nova(material, &estudio.escala);
    let enganos: Vec<Vec<Passo>> = material
        .enganos
        .as_chunks::<PASSOS_DO_ENGANO>()
        .0
        .iter()
        .map(|passos| {
            passos
                .iter()
                .map(|passo| estudio.escala.aplicar(passo))
                .collect()
        })
        .collect();

    // Cada item: qual fala, se é parecida e a semente do sorteio.
    let pedidos: Vec<(usize, bool, u64)> = (0..falas.len() * VARIACOES_DA_PALAVRA)
        .map(|vez| (vez % falas.len(), false, vez as u64))
        .chain(
            (0..parecidas.len() * VARIACOES_DA_PARECIDA)
                .map(|vez| (vez % parecidas.len(), true, vez as u64)),
        )
        .collect();
    let etapa = Etapa::nova(
        "Imaginando a sua voz em várias salas",
        pedidos.len(),
        avisar,
    );
    let trechos = paralelo::mapear(&pedidos, |&(qual, parecida, semente)| {
        let fala = if parecida {
            &parecidas[qual]
        } else {
            &falas[qual]
        };
        let trecho = estudio.variar(None, fala, &mut Rng::with_seed(semente));
        etapa.avancar();
        trecho
    });
    let variacoes: Vec<_> = pedidos.iter().zip(&trechos).collect();
    let proximas: Vec<&[f32]> = variacoes
        .iter()
        .filter(|((_, parecida, _), _)| *parecida)
        .flat_map(|(_, trecho)| estudio.no_fim(trecho))
        .chain(estudio.janelas(&enganos, 1))
        .collect();

    let plano = Plano {
        meio: 32,
        rodadas: 600,
        exemplos: 128,
        parecidas: 64,
    };
    let redes: Vec<Option<usize>> = (0..RODIZIOS).map(Some).chain([None]).collect();
    let etapa = Etapa::nova(
        "Treinando e se testando",
        redes.len() * plano.rodadas,
        avisar,
    );
    let detectores = paralelo::mapear(&redes, |&rodizio| {
        let exemplos = variacoes
            .iter()
            .filter(|((qual, parecida, _), _)| {
                !parecida && rodizio.is_none_or(|rodizio| qual % RODIZIOS != rodizio)
            })
            .flat_map(|(_, trecho)| {
                estudio
                    .no_fim(trecho)
                    .map(|janela| Exemplo { janela, classe: 0 })
            })
            .collect();
        let dentro = rodizio.map_or_else(
            || comum.partes.iter().collect(),
            |rodizio| comum.separar(rodizio).0,
        );
        let aula = Aula {
            classes: 1,
            exemplos,
            parecidas: proximas.clone(),
            outras: estudio.janelas(dentro, 1),
        };
        let rede = Rede::aprender(&aula, &plano, rodizio.unwrap_or(RODIZIOS) as u64, &|| {
            etapa.avancar()
        });
        estudio.detector(vec![nome.to_owned()], vec![rede])
    });

    avisar("Conferindo os resultados", 0.0);
    // Maior nota de cada fala de teste e notas de toda a fala comum que ficou de fora.
    let rodizios: Vec<usize> = (0..RODIZIOS).collect();
    let provas = paralelo::mapear(&rodizios, |&rodizio| {
        let detector = &detectores[rodizio];
        let mut notas = [Vec::new(), Vec::new()];
        for (qual, fala) in falas
            .iter()
            .enumerate()
            .filter(|(qual, _)| qual % RODIZIOS == rodizio)
        {
            for vez in 0..4 {
                let sorte = &mut Rng::with_seed((qual * 10 + vez) as u64 + 1_000_000);
                let trecho = estudio.testar(None, fala, vez > 0, sorte);
                let palpites = detector.palpites(&trecho.passos);
                notas[usize::from(vez > 0)].push(
                    palpites
                        .iter()
                        .map(|palpite| palpite.nota)
                        .fold(f32::MIN, f32::max),
                );
            }
        }
        let fora: Vec<Vec<Palpite>> = comum
            .separar(rodizio)
            .1
            .into_iter()
            .map(|parte| detector.palpites(parte))
            .collect();
        (notas, fora)
    });
    let sem_querer = |limiar: f32| {
        provas
            .iter()
            .flat_map(|(_, fora)| fora)
            .map(|fora| ativacoes(fora, limiar))
            .sum::<usize>()
    };
    let horas = provas
        .iter()
        .flat_map(|(_, fora)| fora)
        .map(Vec::len)
        .sum::<usize>() as f32
        / PASSOS_POR_HORA;

    // Contar as desconfianças, que são muitas, é mais seguro do que contar as raras vezes em que ela acordaria.
    let desconfia_em = (-32..=24)
        .map(|quarto| quarto as f32 / 4.0)
        .find(|&nota| sem_querer(nota) as f32 <= horas * DESCONFIANCAS_POR_HORA)
        .unwrap_or(6.0);
    let mut detector = reunir(detectores);
    detector.limiar = desconfia_em + DUVIDA;
    let placar = |tipo: usize| {
        let mut placar = Placar::default();
        provas
            .iter()
            .flat_map(|(notas, _)| &notas[tipo])
            .for_each(|&nota| placar.anotar(nota >= detector.limiar));
        placar
    };
    let relatorio = Relatorio {
        quando: agora(),
        gravacoes: falas.len(),
        silencio: placar(0),
        conversa: placar(1),
        trocas: Vec::new(),
        sem_querer: sem_querer(detector.limiar),
        horas,
    };
    Ok((detector, relatorio))
}

/// Conta quantas vezes o detector acordaria.
fn ativacoes(palpites: &[Palpite], limiar: f32) -> usize {
    let mut livre_em = 0;
    palpites
        .iter()
        .enumerate()
        .filter(|(passo, palpite)| {
            let acordou = palpite.nota >= limiar && *passo >= livre_em;
            if acordou {
                livre_em = passo + DESCANSO;
            }
            acordou
        })
        .count()
}

/// Treina os comandos, ditos logo depois da palavra de ativação ou sozinhos.
pub fn comandos(
    material: &Material,
    palavra: &[Vec<f32>],
    comandos: &[Comando],
    avisar: Aviso,
) -> Result<(Detector, Relatorio), String> {
    if comandos.len() < 2 {
        return Err("Grave pelo menos dois comandos diferentes.".into());
    }
    if let Some(comando) = comandos
        .iter()
        .find(|comando| comando.falas.len() < GRAVACOES_POR_COMANDO)
    {
        return Err(format!(
            "O comando {} precisa de pelo menos {GRAVACOES_POR_COMANDO} gravações.",
            comando.id
        ));
    }
    let falas = || comandos.iter().flat_map(|comando| &comando.falas);
    let estudio = Estudio {
        material,
        escala: Escala::medir(&material.base.partes),
        janela: janela_para(falas(), 10, 20),
    };
    let comum = FalaComum::nova(material, &estudio.escala);
    let com_palavra = |chance: f32, sorte: &mut Rng| {
        (!palavra.is_empty() && sorte.f32() < chance)
            .then(|| palavra[sorte.usize(..palavra.len())].as_slice())
    };

    // Cada item: o comando, qual gravação dele e a semente do sorteio.
    let gravacoes: Vec<(usize, usize)> = comandos
        .iter()
        .enumerate()
        .flat_map(|(classe, comando)| (0..comando.falas.len()).map(move |qual| (classe, qual)))
        .collect();
    let pedidos: Vec<((usize, usize), u64)> = (0..gravacoes.len() * VARIACOES_DO_COMANDO)
        .map(|vez| (gravacoes[vez % gravacoes.len()], vez as u64))
        .collect();
    let etapa = Etapa::nova(
        "Imaginando os comandos em várias salas",
        pedidos.len(),
        avisar,
    );
    let trechos = paralelo::mapear(&pedidos, |&((classe, qual), semente)| {
        let sorte = &mut Rng::with_seed(semente);
        let antes = com_palavra(0.7, sorte);
        let trecho = estudio.variar(antes, &comandos[classe].falas[qual], sorte);
        etapa.avancar();
        trecho
    });

    let plano = Plano {
        meio: 48,
        rodadas: 900,
        exemplos: 256,
        parecidas: 160,
    };
    let usados = comandos
        .iter()
        .map(|comando| comando.falas.len())
        .max()
        .unwrap_or(0)
        .min(RODIZIOS);
    let redes: Vec<Option<usize>> = (0..usados).map(Some).chain([None]).collect();
    let etapa = Etapa::nova(
        "Treinando os comandos e se testando",
        redes.len() * plano.rodadas,
        avisar,
    );
    let detectores = paralelo::mapear(&redes, |&rodizio| {
        let vistos = pedidos
            .iter()
            .zip(&trechos)
            .filter(|(((_, qual), _), _)| rodizio.is_none_or(|rodizio| qual % RODIZIOS != rodizio));
        let exemplos = vistos
            .clone()
            .flat_map(|(&((classe, _), _), trecho)| {
                estudio
                    .no_fim(trecho)
                    .map(move |janela| Exemplo { janela, classe })
            })
            .collect();
        let pela_metade = vistos
            .flat_map(|(_, trecho)| estudio.no_meio(trecho))
            .collect();
        let dentro = rodizio.map_or_else(
            || comum.partes.iter().collect(),
            |rodizio| comum.separar(rodizio).0,
        );
        let aula = Aula {
            classes: comandos.len(),
            exemplos,
            parecidas: pela_metade,
            outras: estudio.janelas(dentro, 4),
        };
        let rede = Rede::aprender(&aula, &plano, rodizio.unwrap_or(RODIZIOS) as u64, &|| {
            etapa.avancar()
        });
        estudio.detector(
            comandos.iter().map(|comando| comando.id.clone()).collect(),
            vec![rede],
        )
    });

    avisar("Conferindo os resultados", 0.0);
    let provas = paralelo::mapear(&gravacoes, |&(classe, qual)| {
        let detector = &detectores[qual % RODIZIOS];
        [false, true].map(|com_conversa| {
            let sorte = &mut Rng::with_seed(
                (classe * 100 + qual * 2) as u64 + 1_000_000 + u64::from(com_conversa),
            );
            let antes = com_palavra(1.0, sorte);
            let trecho = estudio.testar(antes, &comandos[classe].falas[qual], com_conversa, sorte);
            // Como na escuta ao vivo, só vale o que for reconhecido depois da ativação.
            let palpites = detector.palpites(&trecho.passos).into_iter();
            let valendo = palpites.skip((trecho.livre + 1).saturating_sub(detector.alcance() - 1));
            let aceitos =
                valendo.map(|palpite| (palpite.nota >= detector.limiar).then_some(palpite));
            let mut escolha = Escolha::nova(PASSOS_PARA_ESCOLHER);
            let silencio = iter::repeat_n(None, PASSOS_PARA_ESCOLHER);
            aceitos
                .chain(silencio)
                .find_map(|palpite| escolha.ouvir(palpite))
                .map(|palpite| palpite.frase)
        })
    });
    let mut placares = [Placar::default(); 2];
    let mut trocas = Vec::new();
    for (&(classe, _), respostas) in gravacoes.iter().zip(&provas) {
        for (placar, &resposta) in placares.iter_mut().zip(respostas) {
            placar.anotar(resposta == Some(classe));
            if let Some(outra) = resposta.filter(|&resposta| resposta != classe) {
                trocas.push((comandos[classe].id.clone(), comandos[outra].id.clone()));
            }
        }
    }
    let [silencio, conversa] = placares;
    let relatorio = Relatorio {
        quando: agora(),
        gravacoes: gravacoes.len(),
        silencio,
        conversa,
        trocas,
        sem_querer: 0,
        horas: 0.0,
    };
    Ok((reunir(detectores), relatorio))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::apoio::{self, PALAVRA, falar};

    #[test]
    fn aprende_com_poucas_gravacoes() {
        let Some(treinados) = apoio::treinados() else {
            return;
        };
        let quase_todas = |placar: Placar| placar.certos * 10 >= placar.total * 9;

        let (_, palavra) = &treinados.palavra;
        assert_eq!(
            (
                palavra.gravacoes,
                palavra.silencio.total,
                palavra.conversa.total
            ),
            (8, 8, 24)
        );
        assert!(quase_todas(palavra.silencio), "{palavra:?}");
        assert!(palavra.sem_querer <= 1, "{palavra:?}");

        let (detector, comandos) = &treinados.comandos;
        assert_eq!(detector.frases, ["liga", "volta"]);
        assert!(quase_todas(comandos.silencio), "{comandos:?}");
    }

    #[test]
    fn explica_o_que_falta_para_treinar() {
        let Some(modelos) = apoio::modelos() else {
            return;
        };
        let base = Base {
            partes: Vec::new(),
            fundo: Vec::new(),
        };
        let material = Material {
            modelos: &modelos,
            base: &base,
            sala: &[],
            enganos: &[],
        };
        let avisar: Aviso = &|_, _| {};
        let fala = falar(PALAVRA, &mut Rng::with_seed(1));

        let poucas = vec![fala.clone(); GRAVACOES_DA_PALAVRA - 1];
        assert!(
            palavra(&material, "palavra", &poucas, &[], avisar)
                .is_err_and(|erro| erro.contains("6 vezes"))
        );

        let lista = [("liga", GRAVACOES_POR_COMANDO), ("volta", 1)].map(|(id, vezes)| Comando {
            id: id.to_owned(),
            falas: vec![fala.clone(); vezes],
        });
        assert!(
            comandos(&material, &[], &lista[..1], avisar)
                .is_err_and(|erro| erro.contains("dois comandos"))
        );
        assert!(comandos(&material, &[], &lista, avisar).is_err_and(|erro| erro.contains("volta")));
    }

    #[test]
    fn conta_uma_ativacao_por_vez() {
        let notas = [0.0, 3.0, 3.0, 0.0, 5.0]
            .iter()
            .chain([&0.0; DESCANSO])
            .chain([&2.0, &4.0]);
        let palpites: Vec<_> = notas.map(|&nota| Palpite { frase: 0, nota }).collect();
        assert_eq!(ativacoes(&palpites, 2.0), 2);
        assert_eq!(ativacoes(&palpites, 4.5), 1);
        assert_eq!(ativacoes(&palpites, 9.0), 0);
    }
}
