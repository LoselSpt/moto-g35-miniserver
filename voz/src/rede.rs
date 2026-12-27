//! Rede neural pequena, com uma camada no meio, que olha uma janela de passos e diz qual frase ouviu.
//!
//! A última saída significa "nada disso". A nota de uma frase compara a chance dela com a de todas as outras
//! saídas: zero é metade a metade, e acima disso a frase é a resposta mais provável.

use std::ops::Range;

use fastrand::Rng;
use serde::{Deserialize, Serialize};

const LOTE: usize = 512;
const VELOCIDADE: f32 = 2e-3;
const FREIO: f32 = 1e-3;
/// Parte dos números apagada em cada exemplo, para a rede não decorar as gravações.
const APAGADOS: f32 = 0.2;
/// Falas comuns que mais confundem a rede e voltam a aparecer no treino.
const DIFICEIS: usize = 1500;

pub struct Exemplo<'a> {
    pub janela: &'a [f32],
    pub classe: usize,
}

/// O que a rede vai ver durante o treino.
pub struct Aula<'a> {
    pub classes: usize,
    pub exemplos: Vec<Exemplo<'a>>,
    /// Erros prováveis, como palavras parecidas. Aparecem em todos os lotes.
    pub parecidas: Vec<&'a [f32]>,
    /// Fala comum. Aparece sorteada, com preferência para a que mais confunde.
    pub outras: Vec<&'a [f32]>,
}

pub struct Plano {
    pub meio: usize,
    pub rodadas: usize,
    /// Quantos dos 512 exemplos de cada lote vêm de `exemplos` e de `parecidas`. O resto é fala comum.
    pub exemplos: usize,
    pub parecidas: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Rede {
    entradas: usize,
    meio: usize,
    saidas: usize,
    pesos: Vec<f32>,
}

impl Rede {
    fn nova(entradas: usize, meio: usize, saidas: usize, sorte: &mut Rng) -> Self {
        let mut rede = Self {
            entradas,
            meio,
            saidas,
            pesos: vec![0.0; (entradas + 1) * meio + (meio + 1) * saidas],
        };
        let [primeira, _, segunda, _] = rede.camadas();
        for (camada, largura) in [(primeira, entradas), (segunda, meio)] {
            // Soma de sorteios: quase uma curva normal, centrada em zero.
            let sorteio = |sorte: &mut Rng| (0..12).map(|_| sorte.f32()).sum::<f32>() - 6.0;
            rede.pesos[camada].fill_with(|| sorteio(sorte) / (largura as f32).sqrt());
        }
        rede
    }

    /// Pesos e vieses da primeira camada, pesos e vieses da segunda.
    fn camadas(&self) -> [Range<usize>; 4] {
        let a = self.entradas * self.meio;
        let b = a + self.meio;
        let c = b + self.meio * self.saidas;
        [0..a, a..b, b..c, c..c + self.saidas]
    }

    fn calcular(&self, janela: &[f32], meio: &mut [f32], saida: &mut [f32]) {
        let [pesos1, vies1, pesos2, vies2] = self.camadas().map(|camada| &self.pesos[camada]);
        meio.copy_from_slice(vies1);
        for (&entrada, pesos) in janela.iter().zip(pesos1.chunks_exact(self.meio)) {
            somar(meio, entrada, pesos);
        }
        saida.copy_from_slice(vies2);
        for (valor, pesos) in meio.iter_mut().zip(pesos2.chunks_exact(self.saidas)) {
            *valor = valor.max(0.0);
            somar(saida, *valor, pesos);
        }
    }

    fn maior_nota(&self, janela: &[f32]) -> f32 {
        notas(std::slice::from_ref(self), janela)
            .into_iter()
            .fold(f32::MIN, f32::max)
    }

    /// Chama `rodada_pronta` ao fim de cada rodada, para quem quiser mostrar o andamento.
    pub fn aprender(aula: &Aula, plano: &Plano, semente: u64, rodada_pronta: &dyn Fn()) -> Self {
        let sorte = &mut Rng::with_seed(semente);
        let entradas = aula
            .exemplos
            .first()
            .map_or(0, |exemplo| exemplo.janela.len());
        let nada = aula.classes;
        let mut rede = Self::nova(entradas, plano.meio, aula.classes + 1, sorte);
        let mut adam = Adam::novo(rede.pesos.len());
        let mut dificeis: Vec<&[f32]> = Vec::new();

        let mut correcao = vec![0.0; rede.pesos.len()];
        let (mut meio, mut saida) = (vec![0.0; plano.meio], vec![0.0; nada + 1]);
        let mut volta = vec![0.0; plano.meio];
        let mut janela = vec![0.0; entradas];
        for rodada in 1..=plano.rodadas {
            if [1, 2, 3]
                .iter()
                .any(|quarto| rodada == quarto * plano.rodadas / 4)
            {
                dificeis = rede.mais_dificeis(&aula.outras);
            }
            correcao.fill(0.0);
            for vez in 0..LOTE {
                let (original, classe) = if vez < plano.exemplos {
                    let exemplo = &aula.exemplos[sorte.usize(..aula.exemplos.len())];
                    (exemplo.janela, exemplo.classe)
                } else if vez < plano.exemplos + plano.parecidas && !aula.parecidas.is_empty() {
                    (aula.parecidas[sorte.usize(..aula.parecidas.len())], nada)
                } else if vez % 2 == 0 && !dificeis.is_empty() {
                    (dificeis[sorte.usize(..dificeis.len())], nada)
                } else {
                    (aula.outras[sorte.usize(..aula.outras.len())], nada)
                };
                for (destino, &valor) in janela.iter_mut().zip(original) {
                    *destino = if sorte.f32() < APAGADOS {
                        0.0
                    } else {
                        valor / (1.0 - APAGADOS)
                    };
                }

                rede.calcular(&janela, &mut meio, &mut saida);
                probabilidades(&mut saida);
                saida[classe] -= 1.0;
                rede.acumular(&janela, &meio, &saida, &mut volta, &mut correcao);
            }
            let ritmo = VELOCIDADE * (1.0 - 0.9 * rodada as f32 / plano.rodadas as f32);
            let [pesos1, _, pesos2, _] = rede.camadas();
            for (lugar, valor) in correcao.iter_mut().enumerate() {
                *valor /= LOTE as f32;
                if pesos1.contains(&lugar) || pesos2.contains(&lugar) {
                    *valor += FREIO * rede.pesos[lugar];
                }
            }
            adam.corrigir(&mut rede.pesos, &correcao, ritmo);
            rodada_pronta();
        }
        rede
    }

    /// Soma em `correcao` quanto cada peso contribuiu para o `erro` da saída.
    fn acumular(
        &self,
        janela: &[f32],
        meio: &[f32],
        erro: &[f32],
        volta: &mut [f32],
        correcao: &mut [f32],
    ) {
        let [pesos1, vies1, pesos2, vies2] = self.camadas();
        for ((volta, &valor), pesos) in volta
            .iter_mut()
            .zip(meio)
            .zip(self.pesos[pesos2.clone()].chunks_exact(self.saidas))
        {
            *volta = if valor > 0.0 {
                pesos.iter().zip(erro).map(|(peso, erro)| peso * erro).sum()
            } else {
                0.0
            };
        }
        for (&entrada, destino) in janela
            .iter()
            .zip(correcao[pesos1].chunks_exact_mut(self.meio))
        {
            if entrada != 0.0 {
                somar(destino, entrada, volta);
            }
        }
        somar(&mut correcao[vies1], 1.0, volta);
        for (&valor, destino) in meio
            .iter()
            .zip(correcao[pesos2].chunks_exact_mut(self.saidas))
        {
            somar(destino, valor, erro);
        }
        somar(&mut correcao[vies2], 1.0, erro);
    }

    fn mais_dificeis<'a>(&self, outras: &[&'a [f32]]) -> Vec<&'a [f32]> {
        let mut notas: Vec<(f32, &[f32])> = outras
            .iter()
            .map(|janela| (self.maior_nota(janela), *janela))
            .collect();
        if notas.len() > DIFICEIS {
            notas.select_nth_unstable_by(DIFICEIS, |a, b| b.0.total_cmp(&a.0));
            notas.truncate(DIFICEIS);
        }
        notas.into_iter().map(|(_, janela)| janela).collect()
    }
}

/// Nota de cada frase, sem a saída "nada disso". Com várias redes, vale a média do que elas dizem: o erro de uma
/// raramente é o das outras.
pub fn notas(redes: &[Rede], janela: &[f32]) -> Vec<f32> {
    let saidas = redes.first().map_or(1, |rede| rede.saidas);
    let (mut meio, mut parcial, mut saida) = (Vec::new(), vec![0.0; saidas], vec![0.0; saidas]);
    for rede in redes {
        meio.resize(rede.meio, 0.0);
        rede.calcular(janela, &mut meio, &mut parcial);
        somar(&mut saida, 1.0 / redes.len() as f32, &parcial);
    }
    (0..saidas - 1)
        .map(|classe| {
            let outras = saida
                .iter()
                .enumerate()
                .filter(|(outra, _)| *outra != classe)
                .map(|(_, &valor)| valor);
            let maior = outras.clone().fold(f32::MIN, f32::max);
            saida[classe] - maior - outras.map(|valor| (valor - maior).exp()).sum::<f32>().ln()
        })
        .collect()
}

fn somar(destino: &mut [f32], vezes: f32, valores: &[f32]) {
    for (destino, valor) in destino.iter_mut().zip(valores) {
        *destino += vezes * valor;
    }
}

fn probabilidades(saida: &mut [f32]) {
    let maior = saida.iter().copied().fold(f32::MIN, f32::max);
    saida
        .iter_mut()
        .for_each(|valor| *valor = (*valor - maior).exp());
    let soma: f32 = saida.iter().sum();
    saida.iter_mut().for_each(|valor| *valor /= soma);
}

/// Método Adam: cada peso anda no seu próprio ritmo.
struct Adam {
    media: Vec<f32>,
    variacao: Vec<f32>,
    vezes: i32,
}

impl Adam {
    fn novo(pesos: usize) -> Self {
        Self {
            media: vec![0.0; pesos],
            variacao: vec![0.0; pesos],
            vezes: 0,
        }
    }

    fn corrigir(&mut self, pesos: &mut [f32], correcao: &[f32], ritmo: f32) {
        const A: f32 = 0.9;
        const B: f32 = 0.999;
        self.vezes += 1;
        let (ajuste_a, ajuste_b) = (1.0 - A.powi(self.vezes), 1.0 - B.powi(self.vezes));
        let memoria = self.media.iter_mut().zip(&mut self.variacao);
        for ((peso, &valor), (media, variacao)) in pesos.iter_mut().zip(correcao).zip(memoria) {
            *media = A * *media + (1.0 - A) * valor;
            *variacao = B * *variacao + (1.0 - B) * valor * valor;
            *peso -= ritmo * (*media / ajuste_a) / ((*variacao / ajuste_b).sqrt() + 1e-8);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Pontos em volta de um centro.
    fn nuvem(centro: [f32; 2], sorte: &mut Rng) -> Vec<Vec<f32>> {
        (0..200)
            .map(|_| {
                centro
                    .iter()
                    .map(|valor| valor + sorte.f32() - 0.5)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn aprende_a_separar_as_classes_e_a_recusar_o_resto() {
        let sorte = &mut Rng::with_seed(3);
        let (a, b) = (nuvem([3.0, 0.0], sorte), nuvem([0.0, 3.0], sorte));
        let (perto_de_a, resto) = (nuvem([3.0, 3.0], sorte), nuvem([0.0, 0.0], sorte));
        let exemplos = a
            .iter()
            .map(|janela| Exemplo { janela, classe: 0 })
            .chain(b.iter().map(|janela| Exemplo { janela, classe: 1 }))
            .collect();
        let aula = Aula {
            classes: 2,
            exemplos,
            parecidas: perto_de_a.iter().map(Vec::as_slice).collect(),
            outras: resto.iter().map(Vec::as_slice).collect(),
        };
        let plano = Plano {
            meio: 16,
            rodadas: 400,
            exemplos: 256,
            parecidas: 128,
        };

        let rede = Rede::aprender(&aula, &plano, 1, &|| {});

        let acima = |ponto: [f32; 2]| {
            notas(std::slice::from_ref(&rede), &ponto)
                .iter()
                .map(|&nota| nota > 0.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(acima([3.0, 0.0]), [true, false]);
        assert_eq!(acima([0.0, 3.0]), [false, true]);
        assert_eq!(acima([3.0, 3.0]), [false, false]);
        assert_eq!(acima([0.0, 0.0]), [false, false]);
    }

    #[test]
    fn a_correcao_aponta_para_onde_o_erro_diminui() {
        let sorte = &mut Rng::with_seed(5);
        let mut rede = Rede::nova(3, 4, 3, sorte);
        let (janela, classe) = ([0.5, -1.0, 2.0], 1);
        let (mut meio, mut saida, mut volta) = (vec![0.0; 4], vec![0.0; 3], vec![0.0; 4]);
        let mut correcao = vec![0.0; rede.pesos.len()];
        rede.calcular(&janela, &mut meio, &mut saida);
        probabilidades(&mut saida);
        saida[classe] -= 1.0;
        rede.acumular(&janela, &meio, &saida, &mut volta, &mut correcao);

        let mut erro = |rede: &Rede| {
            rede.calcular(&janela, &mut meio, &mut saida);
            probabilidades(&mut saida);
            -saida[classe].ln()
        };
        for lugar in 0..correcao.len() {
            let original = rede.pesos[lugar];
            rede.pesos[lugar] = original + 1e-2;
            let acima = erro(&rede);
            rede.pesos[lugar] = original - 1e-2;
            let abaixo = erro(&rede);
            rede.pesos[lugar] = original;
            let medida = (acima - abaixo) / 2e-2;
            assert!(
                (medida - correcao[lugar]).abs() < 5e-3,
                "peso {lugar}: {medida} e {}",
                correcao[lugar]
            );
        }
    }
}
