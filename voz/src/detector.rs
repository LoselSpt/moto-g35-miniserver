//! O resultado do treino: ouve os passos e avisa quando reconhece uma frase.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::atributos::{BLOCO, Passo, TAMANHO, TAXA};
use crate::rede::{self, Rede};

/// Deixa os 96 números de cada passo na mesma escala, medida na fala comum.
#[derive(Clone, Serialize, Deserialize)]
pub struct Escala {
    media: Vec<f32>,
    desvio: Vec<f32>,
}

impl Escala {
    pub fn medir(partes: &[Vec<Passo>]) -> Self {
        let total = partes.iter().map(Vec::len).sum::<usize>().max(1) as f64;
        let medir = |numero: usize, conta: &dyn Fn(f64) -> f64| {
            partes
                .iter()
                .flatten()
                .map(|passo| conta(f64::from(passo[numero])))
                .sum::<f64>()
                / total
        };
        let media: Vec<f64> = (0..TAMANHO)
            .map(|numero| medir(numero, &|valor| valor))
            .collect();
        let desvio = (0..TAMANHO)
            .map(|numero| {
                medir(numero, &|valor| (valor - media[numero]).powi(2))
                    .sqrt()
                    .max(1e-6) as f32
            })
            .collect();
        Self {
            media: media.into_iter().map(|valor| valor as f32).collect(),
            desvio,
        }
    }

    pub fn aplicar(&self, passo: &Passo) -> Passo {
        std::array::from_fn(|numero| (passo[numero] - self.media[numero]) / self.desvio[numero])
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Detector {
    pub frases: Vec<String>,
    /// Quantos passos seguidos as redes olham de uma vez.
    pub janela: usize,
    pub escala: Escala,
    /// Cada uma aprendeu com uma parte diferente das gravações. Vale a média delas.
    pub redes: Vec<Rede>,
    /// Nota mínima para aceitar uma frase.
    pub limiar: f32,
}

/// A frase mais provável em um momento e a nota dela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palpite {
    pub frase: usize,
    pub nota: f32,
}

/// Dois passos seguidos precisam concordar: um estalo ou uma sílaba solta não basta.
const CONFIRMACOES: usize = 2;

impl Detector {
    /// Palpites para cada momento em que já há passos suficientes. Os passos já vêm na escala.
    pub fn palpites(&self, passos: &[Passo]) -> Vec<Palpite> {
        let notas: Vec<Vec<f32>> = passos
            .windows(self.janela)
            .map(|janela| rede::notas(&self.redes, janela.as_flattened()))
            .collect();
        notas
            .windows(CONFIRMACOES)
            .map(|seguidas| {
                (0..self.frases.len())
                    .map(|frase| Palpite {
                        frase,
                        nota: seguidas
                            .iter()
                            .map(|notas| notas[frase])
                            .fold(f32::MAX, f32::min),
                    })
                    .max_by(|a, b| a.nota.total_cmp(&b.nota))
                    .expect("o treino exige pelo menos uma frase")
            })
            .collect()
    }

    /// Passos necessários para o primeiro palpite.
    pub fn alcance(&self) -> usize {
        self.janela + CONFIRMACOES - 1
    }
}

/// Usa um detector ao vivo, um passo de cada vez.
struct Vigia {
    detector: Arc<Detector>,
    ultimos: Vec<Passo>,
}

impl Vigia {
    fn novo(detector: Arc<Detector>) -> Self {
        Self {
            detector,
            ultimos: Vec::new(),
        }
    }

    /// O palpite vem com a nota já descontada do limiar: a partir de zero, vale.
    fn ouvir(&mut self, passo: &Passo) -> Option<Palpite> {
        if self.ultimos.len() == self.detector.alcance() {
            self.ultimos.remove(0);
        }
        self.ultimos.push(self.detector.escala.aplicar(passo));
        let palpite = self.detector.palpites(&self.ultimos).pop()?;
        Some(Palpite {
            nota: palpite.nota - self.detector.limiar,
            ..palpite
        })
    }
}

/// Espera antes de escolher entre comandos parecidos, em passos.
pub const PASSOS_PARA_ESCOLHER: usize = 5;

/// Escolhe entre comandos parecidos. Depois do primeiro palpite aceito, ainda ouve mais um pouco e fica com o
/// de maior nota, porque "desliga a TV" termina igual a "liga a TV".
pub struct Escolha {
    espera: usize,
    melhor: Option<Palpite>,
    passos: usize,
}

impl Escolha {
    pub fn nova(espera: usize) -> Self {
        Self {
            espera,
            melhor: None,
            passos: 0,
        }
    }

    pub fn ouvir(&mut self, palpite: Option<Palpite>) -> Option<Palpite> {
        if let Some(novo) = palpite
            && self.melhor.is_none_or(|melhor| novo.nota > melhor.nota)
        {
            self.melhor = Some(novo);
        }
        let melhor = self.melhor?;
        if self.passos < self.espera {
            self.passos += 1;
            return None;
        }
        Some(melhor)
    }
}

/// Quanto a nota da palavra pode ficar abaixo do limiar para a assistente desconfiar que foi chamada.
pub const DUVIDA: f32 = 4.5;
/// Um comando é claro se a nota dele passa do limiar por esta folga. Na dúvida, só vale um assim.
const FOLGA_DE_UM_COMANDO_CLARO: f32 = 1.5;
/// Entre a palavra e o fim do comando passam pelo menos 0,8 s, o tempo de dizer o comando.
const PASSOS_DE_UM_COMANDO: usize = 10;
/// Tempo para dizer o comando depois da ativação: 5 s.
const PASSOS_PARA_O_COMANDO: usize = 5 * TAXA / BLOCO;
/// Na dúvida, ela não mostra que ouviu, e o comando precisa vir logo em seguida: 2,8 s.
const PASSOS_NA_DUVIDA: usize = 35;

/// O que a assistente percebeu ao ouvir mais um passo.
#[derive(Clone, Debug, PartialEq)]
pub enum Percepcao {
    /// Talvez tenha sido chamada. Quem confirma é o comando.
    Desconfiou,
    Acordou,
    Comando {
        frase: String,
        /// A nota passou do limiar com folga.
        claro: bool,
    },
    /// O tempo acabou sem um comando.
    Desistiu,
}

/// O que acontece entre a palavra e o comando.
struct Espera {
    escolha: Escolha,
    /// Passos até desistir.
    faltam: usize,
    /// Passos desde o começo.
    ouvidos: usize,
    /// Maior nota da palavra, descontado o limiar. Abaixo de zero, é só uma desconfiança.
    folga: f32,
}

impl Espera {
    fn nova() -> Self {
        Self {
            escolha: Escolha::nova(PASSOS_PARA_ESCOLHER),
            faltam: 0,
            ouvidos: 0,
            folga: f32::MIN,
        }
    }

    fn certa(&self) -> bool {
        self.folga >= 0.0
    }

    /// Ouviu a palavra, ou algo parecido com ela? Dita de novo, a palavra recomeça a contagem.
    fn notar(&mut self, folga: f32) -> Option<Percepcao> {
        let estava_certa = self.certa();
        if folga < if estava_certa { 0.0 } else { -DUVIDA } {
            return None;
        }
        let cresceu = folga > self.folga;
        self.folga = self.folga.max(folga);
        if self.certa() {
            self.faltam = PASSOS_PARA_O_COMANDO;
            (!estava_certa).then_some(Percepcao::Acordou)
        } else {
            self.faltam = PASSOS_NA_DUVIDA;
            cresceu.then_some(Percepcao::Desconfiou)
        }
    }
}

/// Espera pela palavra de ativação e, depois dela, por um comando.
///
/// Com a TV alta, a palavra pode chegar pela metade. Se a nota fica pouco abaixo do limiar, a assistente continua
/// quieta, mas presta atenção: um comando claro logo depois confirma que era com ela.
#[derive(Default)]
pub struct Assistente {
    /// Soma ao limiar da ativação: acima de zero, acorda menos.
    pub rigor: f32,
    ativacao: Option<Vigia>,
    comandos: Option<Vigia>,
    espera: Option<Espera>,
}

impl Assistente {
    pub fn trocar_ativacao(&mut self, detector: Option<Arc<Detector>>) {
        self.ativacao = detector.map(Vigia::novo);
    }

    pub fn trocar_comandos(&mut self, detector: Option<Arc<Detector>>) {
        self.comandos = detector.map(Vigia::novo);
    }

    pub fn sabe_comandos(&self) -> bool {
        self.comandos.is_some()
    }

    /// Já sabe qual é a palavra de ativação?
    pub fn pronta(&self) -> bool {
        self.ativacao.is_some()
    }

    /// Esquece o que ouviu, mas não o que aprendeu.
    pub fn esquecer(&mut self) {
        self.espera = None;
        for vigia in [&mut self.ativacao, &mut self.comandos]
            .into_iter()
            .flatten()
        {
            vigia.ultimos.clear();
        }
    }

    pub fn ouvir(&mut self, passo: &Passo) -> Option<Percepcao> {
        // Os dois ouvem sempre, para já conhecerem o que veio antes quando a vez de cada um chegar.
        let comando = self.comandos.as_mut().and_then(|vigia| vigia.ouvir(passo));
        let palavra = self.ativacao.as_mut()?.ouvir(passo);
        let folga = palavra.map_or(f32::MIN, |palpite| palpite.nota - self.rigor);

        let Some(espera) = &mut self.espera else {
            let mut espera = Espera::nova();
            let percepcao = espera.notar(folga)?;
            self.espera = Some(espera);
            return Some(percepcao);
        };
        let percepcao = espera.notar(folga);
        espera.faltam -= 1;
        espera.ouvidos += 1;
        let minima = if espera.certa() {
            0.0
        } else {
            FOLGA_DE_UM_COMANDO_CLARO
        };
        let comando = comando.filter(|palpite| palpite.nota >= minima);
        if comando.is_some() && !espera.certa() && espera.ouvidos < PASSOS_DE_UM_COMANDO {
            // O que parecia a palavra era o começo do próprio comando, dito sem chamar ninguém.
            self.espera = None;
            return None;
        }
        let mut escolhido = espera.escolha.ouvir(comando);
        if espera.faltam == 0 {
            escolhido = escolhido.or(espera.escolha.melhor);
        } else if escolhido.is_none() {
            return percepcao;
        }

        if escolhido.is_none() && !espera.certa() {
            // Não era com ela. Como ninguém viu a desconfiança, ela também não conta.
            self.espera = None;
            return None;
        }
        self.esquecer();
        let comando = escolhido
            .zip(self.comandos.as_ref())
            .map(|(palpite, vigia)| Percepcao::Comando {
                frase: vigia.detector.frases[palpite.frase].clone(),
                claro: palpite.nota >= FOLGA_DE_UM_COMANDO_CLARO,
            });
        Some(comando.unwrap_or(Percepcao::Desistiu))
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use fastrand::Rng;

    use crate::apoio::{self, LIGA, PALAVRA, falar, gravacao};
    use crate::atributos::Extrator;

    fn ouvir(escolha: &mut Escolha, notas: &[Option<(usize, f32)>]) -> Vec<Option<usize>> {
        let palpites = notas
            .iter()
            .map(|nota| nota.map(|(frase, nota)| Palpite { frase, nota }));
        palpites
            .map(|palpite| escolha.ouvir(palpite).map(|palpite| palpite.frase))
            .collect()
    }

    #[test]
    fn espera_um_pouco_e_fica_com_a_maior_nota() {
        // "liga" aparece antes, mas a frase completa era "desliga".
        let notas = [None, Some((0, 1.0)), Some((1, 4.0)), Some((0, 2.0)), None];
        assert_eq!(
            ouvir(&mut Escolha::nova(2), &notas),
            [None, None, None, Some(1), Some(1)]
        );
        assert_eq!(ouvir(&mut Escolha::nova(0), &notas)[1], Some(0));
    }

    #[test]
    fn a_palavra_repetida_recomeca_a_contagem() {
        let mut espera = Espera::nova();
        assert_eq!(espera.notar(-DUVIDA - 0.1), None);
        assert_eq!(espera.notar(-2.0), Some(Percepcao::Desconfiou));
        assert_eq!((espera.certa(), espera.faltam), (false, PASSOS_NA_DUVIDA));

        espera.faltam = 3;
        assert_eq!(espera.notar(-2.5), None);
        assert_eq!(espera.faltam, PASSOS_NA_DUVIDA);

        assert_eq!(espera.notar(1.0), Some(Percepcao::Acordou));
        espera.faltam = 3;
        assert_eq!(espera.notar(-1.0), None);
        assert_eq!((espera.certa(), espera.faltam), (true, 3));
        assert_eq!(espera.notar(0.5), None);
        assert_eq!(espera.faltam, PASSOS_PARA_O_COMANDO);
    }

    #[test]
    fn na_duvida_so_se_mostra_se_vier_um_comando_claro() {
        let (Some(modelos), Some(treinados)) = (apoio::modelos(), apoio::treinados()) else {
            return;
        };
        let sorte = &mut Rng::with_seed(30);
        let (palavra, liga) = (falar(PALAVRA, sorte), falar(LIGA, sorte));
        let passos = |falas: &[(f32, Vec<f32>)]| {
            Extrator::novo(modelos.clone()).passos(&gravacao(10, falas))
        };
        let so_a_palavra = passos(&[(2.0, palavra.clone())]);
        let so_o_comando = passos(&[(3.0, liga.clone())]);
        let conversa = passos(&[(2.0, palavra), (3.0, liga)]);

        let (ativacao, comandos) = (&treinados.palavra.0, &treinados.comandos.0);
        let na_escala: Vec<Passo> = conversa
            .iter()
            .map(|passo| ativacao.escala.aplicar(passo))
            .collect();
        let pico = ativacao
            .palpites(&na_escala)
            .iter()
            .fold(f32::MIN, |pico, palpite| pico.max(palpite.nota));
        let ouvir = |passos: &[Passo], rigor: f32| -> Vec<Percepcao> {
            let mut assistente = Assistente {
                rigor,
                ..Assistente::default()
            };
            assistente.trocar_ativacao(Some(ativacao.clone()));
            assistente.trocar_comandos(Some(comandos.clone()));
            passos
                .iter()
                .filter_map(|passo| assistente.ouvir(passo))
                .filter(|percepcao| *percepcao != Percepcao::Desconfiou)
                .collect()
        };

        let liga = Percepcao::Comando {
            frase: "liga".into(),
            claro: true,
        };
        assert_eq!(ouvir(&conversa, 0.0), [Percepcao::Acordou, liga.clone()]);
        // Com este rigor, a mesma palavra fica um pouco abaixo do limiar.
        let na_duvida = pico - ativacao.limiar + DUVIDA / 2.0;
        assert_eq!(ouvir(&conversa, na_duvida), [liga]);
        assert_eq!(ouvir(&so_a_palavra, na_duvida), []);
        assert_eq!(ouvir(&so_o_comando, na_duvida), []);
        assert_eq!(ouvir(&conversa, na_duvida + DUVIDA), []);
    }

    #[test]
    fn a_escala_deixa_a_fala_comum_em_torno_de_zero() {
        let parte: Vec<Passo> = (0..100)
            .map(|i| std::array::from_fn(|numero| (i % 10) as f32 * 3.0 + numero as f32))
            .collect();
        let escala = Escala::medir(std::slice::from_ref(&parte));
        let numeros: Vec<f32> = parte.iter().map(|passo| escala.aplicar(passo)[7]).collect();
        let media = numeros.iter().sum::<f32>() / 100.0;
        let variancia = numeros.iter().map(|numero| numero * numero).sum::<f32>() / 100.0;
        assert!(
            media.abs() < 1e-3 && (variancia - 1.0).abs() < 1e-3,
            "{media} {variancia}"
        );
    }
}
