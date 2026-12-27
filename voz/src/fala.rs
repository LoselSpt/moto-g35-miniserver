//! Percebe quando a pessoa terminou de falar, para o pedido não sair cortado nem demorar a ser atendido.
//!
//! O volume da palavra que acorda serve de medida. O que chega perto dele é a pessoa falando, e o que fica bem abaixo é
//! a sala.

use std::slice::Chunks;

use crate::atributos::{BLOCO, TAXA};
use crate::som;

/// Até quantos decibéis abaixo da voz um som ainda conta como fala.
const FOLGA: f32 = 12.0;
/// A voz pode ficar mais alta no meio do pedido, mas um estalo não pode mudar a medida de uma vez.
const SUBIDA: f32 = 3.0;
/// Onde procurar a palavra no som que veio antes: 1,2 s. Daqui em diante, tudo é contado em blocos de 80 ms.
const DA_PALAVRA: usize = 15;
/// Silêncio que encerra o pedido: quase 1 s.
const SILENCIO: usize = 12;
/// Um som curto pode ser só a TV, no instante antes de ela ficar sem som. Depois dele, a espera é de 1,6 s.
const FALA_CURTA: usize = 8;
const SILENCIO_DEPOIS_DE_FALA_CURTA: usize = 20;
/// Menos do que isso é um estalo, e não alguém falando.
const ESTALO: usize = 2;
/// Tempo para começar a falar: 5 s.
const PARA_COMECAR: usize = 5 * TAXA / BLOCO;
/// Com barulho alto, o silêncio pode nunca chegar. O pedido termina em 10 s de qualquer jeito.
const MAXIMO: usize = 10 * TAXA / BLOCO;
/// Um comando sozinho dura até 1,6 s, e depois dele vem ao menos uma pausa de 0,24 s.
const COMANDO: usize = 20;
const PAUSA: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fim {
    NinguemFalou,
    Terminou,
}

pub struct Fala {
    voz: f32,
    falados: usize,
    quietos: usize,
    ouvidos: usize,
}

impl Fala {
    /// `antes` termina no momento em que a assistente acordou.
    pub fn nova(antes: &[f32]) -> Self {
        Self {
            voz: ultimos_blocos(antes)
                .map(som::decibeis)
                .fold(f32::MIN, f32::max),
            falados: 0,
            quietos: 0,
            ouvidos: 0,
        }
    }

    /// Quando a assistente percebeu, a pessoa já estava fazendo o pedido.
    pub fn em_andamento(antes: &[f32]) -> Self {
        let mut fala = Self::nova(antes);
        for bloco in ultimos_blocos(antes) {
            fala.ouvir(bloco);
        }
        fala
    }

    /// Ouve mais um bloco de 80 ms.
    pub fn ouvir(&mut self, bloco: &[f32]) -> Option<Fim> {
        let volume = som::decibeis(bloco);
        self.ouvidos += 1;
        if volume > self.voz - FOLGA {
            self.voz = self.voz.max(volume.min(self.voz + SUBIDA));
            self.falados += 1;
            self.quietos = 0;
        } else {
            self.quietos += 1;
        }
        let silencio = if self.falados < ESTALO {
            PARA_COMECAR
        } else if self.falados < FALA_CURTA {
            SILENCIO_DEPOIS_DE_FALA_CURTA
        } else {
            SILENCIO
        };
        if self.quietos < silencio && self.ouvidos < MAXIMO {
            return None;
        }
        Some(if self.falados < ESTALO {
            Fim::NinguemFalou
        } else {
            Fim::Terminou
        })
    }

    /// A pessoa disse pouca coisa e parou, como quem dá um comando?
    pub fn foi_curta(&self) -> bool {
        self.quietos >= PAUSA && self.falados <= COMANDO
    }
}

fn ultimos_blocos(som: &[f32]) -> Chunks<'_, f32> {
    som[som.len().saturating_sub(DA_PALAVRA * BLOCO)..].chunks(BLOCO)
}

#[cfg(test)]
mod testes {
    use super::*;
    use fastrand::Rng;

    /// Monta um som em que cada par diz quantos blocos dura e quantos decibéis fica abaixo da palavra.
    fn cena(partes: &[(usize, f32)]) -> Vec<f32> {
        let sorte = &mut Rng::with_seed(40);
        let mut cena = Vec::new();
        for &(blocos, abaixo) in partes {
            let mut parte = som::ruido(blocos * BLOCO, sorte);
            som::ajustar_volume(&mut parte, -30.0 - abaixo);
            cena.extend(parte);
        }
        cena
    }

    /// Em que bloco o pedido termina, contando de quando a assistente acordou.
    fn fim(partes: &[(usize, f32)]) -> (usize, Fim) {
        let mut fala = Fala::nova(&cena(&[(10, 40.0), (8, 0.0), (3, 30.0)]));
        cena(partes)
            .chunks(BLOCO)
            .enumerate()
            .find_map(|(bloco, som)| Some((bloco + 1, fala.ouvir(som)?)))
            .expect("todo pedido termina")
    }

    #[test]
    fn termina_quando_a_pessoa_se_cala() {
        let partes = [(5, 30.0), (12, 4.0), (6, 30.0), (12, 8.0), (60, 30.0)];
        assert_eq!(fim(&partes), (35 + SILENCIO, Fim::Terminou));
    }

    #[test]
    fn a_tv_que_acabou_de_calar_nao_conta_como_pedido() {
        // A TV ainda toca por 5 blocos, a pessoa espera 1,4 s e só então fala.
        let partes = [(5, 3.0), (18, 30.0), (15, 2.0), (60, 30.0)];
        assert_eq!(fim(&partes), (38 + SILENCIO, Fim::Terminou));
    }

    #[test]
    fn desiste_se_ninguem_fala_e_nao_espera_para_sempre() {
        assert_eq!(fim(&[(200, 30.0)]), (PARA_COMECAR, Fim::NinguemFalou));
        assert_eq!(fim(&[(200, 5.0)]), (MAXIMO, Fim::Terminou));
    }

    #[test]
    fn separa_um_comando_curto_de_uma_frase_maior() {
        let curta = |partes: &[(usize, f32)]| {
            let mut fala = Fala::nova(&cena(&[(15, 0.0)]));
            for bloco in cena(partes).chunks(BLOCO) {
                fala.ouvir(bloco);
            }
            fala.foi_curta()
        };
        assert!(!curta(&[(15, 0.0), (2, 30.0)]));
        assert!(curta(&[(15, 0.0), (3, 30.0)]));
        assert!(!curta(&[(30, 0.0), (3, 30.0)]));
    }

    #[test]
    fn se_o_pedido_ja_comecou_basta_o_silencio() {
        let mut fala = Fala::em_andamento(&cena(&[(20, 30.0), (12, 0.0), (3, 30.0)]));
        let fins: Vec<_> = cena(&[(SILENCIO - 3, 30.0)])
            .chunks(BLOCO)
            .map(|bloco| fala.ouvir(bloco))
            .collect();
        let (ultimo, antes) = fins.split_last().unwrap();
        assert!(antes.iter().all(Option::is_none));
        assert_eq!(*ultimo, Some(Fim::Terminou));
    }
}
