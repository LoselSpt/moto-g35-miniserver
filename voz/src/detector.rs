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

    /// `rigor` soma ao limiar: acima de zero, fica mais difícil aceitar a frase.
    fn ouvir(&mut self, passo: &Passo, rigor: f32) -> Option<Palpite> {
        if self.ultimos.len() == self.detector.alcance() {
            self.ultimos.remove(0);
        }
        self.ultimos.push(self.detector.escala.aplicar(passo));
        let palpite = self.detector.palpites(&self.ultimos).pop()?;
        (palpite.nota >= self.detector.limiar + rigor).then_some(palpite)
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

/// Tempo para dizer o comando depois da ativação: 5 s.
const PASSOS_PARA_O_COMANDO: usize = 5 * TAXA / BLOCO;

/// O que a assistente percebeu ao ouvir mais um passo.
#[derive(Clone, Debug, PartialEq)]
pub enum Percepcao {
    Acordou,
    Comando(String),
    /// O tempo acabou sem um comando.
    Desistiu,
}

/// Espera pela palavra de ativação e, depois dela, por um comando.
#[derive(Default)]
pub struct Assistente {
    /// Soma ao limiar da ativação: acima de zero, acorda menos.
    pub rigor: f32,
    ativacao: Option<Vigia>,
    comandos: Option<Vigia>,
    /// Enquanto espera o comando, guarda também os passos que faltam para desistir.
    acordada: Option<(Escolha, usize)>,
}

impl Assistente {
    pub fn trocar_ativacao(&mut self, detector: Option<Arc<Detector>>) {
        self.ativacao = detector.map(Vigia::novo);
    }

    pub fn trocar_comandos(&mut self, detector: Option<Arc<Detector>>) {
        self.comandos = detector.map(Vigia::novo);
    }

    /// Já sabe qual é a palavra de ativação?
    pub fn pronta(&self) -> bool {
        self.ativacao.is_some()
    }

    pub fn acordada(&self) -> bool {
        self.acordada.is_some()
    }

    /// Esquece o que ouviu, mas não o que aprendeu.
    pub fn esquecer(&mut self) {
        self.acordada = None;
        for vigia in [&mut self.ativacao, &mut self.comandos]
            .into_iter()
            .flatten()
        {
            vigia.ultimos.clear();
        }
    }

    pub fn ouvir(&mut self, passo: &Passo) -> Option<Percepcao> {
        // Ouve os comandos sempre, para já conhecer o que veio antes quando a ativação acontecer.
        let palpite = self
            .comandos
            .as_mut()
            .and_then(|vigia| vigia.ouvir(passo, 0.0));
        let Some((escolha, faltam)) = &mut self.acordada else {
            self.ativacao.as_mut()?.ouvir(passo, self.rigor)?;
            self.acordada = Some((Escolha::nova(PASSOS_PARA_ESCOLHER), PASSOS_PARA_O_COMANDO));
            return Some(Percepcao::Acordou);
        };
        *faltam -= 1;
        let mut escolhido = escolha.ouvir(palpite);
        if *faltam == 0 {
            escolhido = escolhido.or(escolha.melhor);
        } else if escolhido.is_none() {
            return None;
        }
        self.esquecer();
        let comando = escolhido
            .zip(self.comandos.as_ref())
            .map(|(palpite, vigia)| &vigia.detector.frases[palpite.frase]);
        Some(comando.map_or(Percepcao::Desistiu, |comando| {
            Percepcao::Comando(comando.clone())
        }))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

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
