//! Treina com parte das gravações de uma pasta e testa com as outras. Serve para medir mudanças no motor.
//!
//! Uso: avaliar <modelos> <gravações da palavra> <quantas para treinar> [<palavras parecidas> [<comandos>]]
//! A pasta de comandos tem uma subpasta para cada comando, e o treino usa 4 gravações de cada um.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use fastrand::Rng;
use miniserver_voz::atributos::{BLOCO, Extrator, Modelos, Passo, TAXA};
use miniserver_voz::base::Base;
use miniserver_voz::detector::{Assistente, Detector, Percepcao};
use miniserver_voz::paralelo;
use miniserver_voz::som::{self, Ambiente, Eco};
use miniserver_voz::treino::{self, Comando, Material};

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

const GRAVACOES_POR_COMANDO: usize = 4;

fn main() -> Resultado<()> {
    let argumentos: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [pasta, palavra, quantas, resto @ ..] = &argumentos[..] else {
        return Err("uso: avaliar <modelos> <palavra> <quantas> [<parecidas> [<comandos>]]".into());
    };
    let quantas: usize = quantas.to_string_lossy().parse()?;
    let modelos = Arc::new(Modelos::abrir(pasta)?);
    let base = Base::abrir(pasta)?;
    let material = Material {
        modelos: &modelos,
        base: &base,
        sala: &[],
        enganos: &[],
    };
    // O treino usa só os primeiros três quartos do fundo.
    let sala = Sala {
        modelos: &modelos,
        fundo: &base.fundo[base.fundo.len() * 3 / 4..],
    };

    let mut falas = ler_falas(palavra)?;
    Rng::with_seed(1).shuffle(&mut falas);
    let (para_treinar, para_testar) = falas.split_at(quantas);
    let parecidas = resto
        .first()
        .map_or(Ok(Vec::new()), |pasta| ler_falas(pasta))?;
    // Só algumas parecidas entram no treino. O teste usa todas, em outras cenas.
    let algumas: Vec<_> = parecidas.iter().step_by(11).cloned().collect();

    let inicio = Instant::now();
    let (detector, relatorio) =
        treino::palavra(&material, "palavra", para_treinar, &algumas, &|_, _| {})?;
    println!(
        "palavra: {quantas} gravações, {:.0} s, janela de {} passos, limiar {}",
        inicio.elapsed().as_secs_f32(),
        detector.janela,
        detector.limiar
    );
    println!("  previsto: {relatorio:?}");
    let ativacao = Arc::new(detector);
    for relacao in [None, Some(15.0), Some(10.0), Some(5.0), Some(0.0)] {
        println!(
            "  {}: acordou {} de {}",
            nome(relacao),
            sala.acordou(&ativacao, para_testar, relacao),
            para_testar.len()
        );
    }
    let acordou = sala.acordou(&ativacao, &parecidas, Some(20.0));
    println!(
        "  parecidas, conversa 20 dB abaixo da voz: acordou {acordou} de {}",
        parecidas.len()
    );

    let Some(pasta) = resto.get(1) else {
        return Ok(());
    };
    let mut comandos = Vec::new();
    let mut testes = Vec::new();
    let mut pastas: Vec<PathBuf> = std::fs::read_dir(pasta)?
        .map(|item| Ok(item?.path()))
        .collect::<Resultado<_>>()?;
    pastas.sort();
    for pasta in pastas {
        let mut falas = ler_falas(&pasta)?;
        Rng::with_seed(2).shuffle(&mut falas);
        testes.push(falas.split_off(GRAVACOES_POR_COMANDO));
        comandos.push(Comando {
            id: pasta
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            falas,
        });
    }
    let inicio = Instant::now();
    let (escolha, relatorio) = treino::comandos(&material, para_treinar, &comandos, &|_, _| {})?;
    println!(
        "{} comandos: {:.0} s, janela de {} passos",
        comandos.len(),
        inicio.elapsed().as_secs_f32(),
        escolha.janela
    );
    println!("  previsto: {relatorio:?}");
    let escolha = Arc::new(escolha);
    let falas: Vec<(&str, &Vec<f32>)> = comandos
        .iter()
        .zip(&testes)
        .flat_map(|(comando, falas)| falas.iter().map(|fala| (comando.id.as_str(), fala)))
        .collect();
    for relacao in [None, Some(15.0), Some(8.0)] {
        let conversas = sala.conversar(&ativacao, &escolha, para_testar, &falas, relacao);
        let mut trocas = BTreeMap::new();
        let (mut acordou, mut certas) = (0, 0);
        for ((certo, _), percepcoes) in falas.iter().zip(&conversas) {
            acordou += usize::from(percepcoes.contains(&Percepcao::Acordou));
            let comando = percepcoes.iter().find_map(|percepcao| match percepcao {
                Percepcao::Comando { frase, .. } => Some(frase),
                _ => None,
            });
            match comando {
                Some(ouvido) if ouvido == certo => certas += 1,
                Some(ouvido) => *trocas.entry((*certo, ouvido.clone())).or_insert(0) += 1,
                None => {}
            }
        }
        let trocadas: usize = trocas.values().sum();
        println!(
            "  {}: de {} conversas, acordou em {acordou}, {certas} certas e {trocadas} trocadas {trocas:?}",
            nome(relacao),
            falas.len()
        );
    }
    Ok(())
}

fn nome(relacao: Option<f32>) -> String {
    relacao.map_or("no silêncio".into(), |relacao| {
        format!("conversa {relacao} dB abaixo da voz")
    })
}

fn ler_falas(pasta: &Path) -> Resultado<Vec<Vec<f32>>> {
    let mut arquivos: Vec<PathBuf> = std::fs::read_dir(pasta)?
        .map(|item| Ok(item?.path()))
        .collect::<Resultado<_>>()?;
    arquivos.sort();
    let ler = |arquivo: &PathBuf| {
        let som = som::ler_wav(arquivo)?;
        som::recortar(&som).map_err(|erro| format!("{}: {erro}", arquivo.display()).into())
    };
    arquivos.iter().map(ler).collect()
}

struct Sala<'a> {
    modelos: &'a Arc<Modelos>,
    fundo: &'a [f32],
}

impl Sala<'_> {
    /// Uma cena com 2 s de sala antes da fala e 1 s depois, já em passos, ouvida como ao vivo.
    fn encenar(&self, fala: &[f32], relacao: Option<f32>, sorte: &mut Rng) -> Vec<Passo> {
        let comeco = sorte.usize(..self.fundo.len() - 7 * TAXA);
        let ambiente = Ambiente {
            fundo: relacao.map(|relacao| (&self.fundo[comeco..], relacao)),
            eco: Some(Eco::sorteado(sorte)),
            volume: -42.0 + 26.0 * sorte.f32(),
        };
        let mut cena = som::encenar(
            fala,
            2 * TAXA + sorte.usize(..BLOCO),
            TAXA,
            &ambiente,
            sorte,
        );
        cena.som.truncate(cena.som.len() / BLOCO * BLOCO);
        let mut extrator = Extrator::novo(self.modelos.clone());
        cena.som
            .chunks(2 * BLOCO)
            .flat_map(|som| extrator.passos(som))
            .collect()
    }

    /// Em quantas falas a assistente acordaria.
    fn acordou(&self, ativacao: &Arc<Detector>, falas: &[Vec<f32>], relacao: Option<f32>) -> usize {
        let itens: Vec<(usize, &Vec<f32>)> = falas.iter().enumerate().collect();
        let acordou = paralelo::mapear(&itens, |(vez, fala)| {
            let mut assistente = Assistente::default();
            assistente.trocar_ativacao(Some(ativacao.clone()));
            let passos = self.encenar(fala, relacao, &mut Rng::with_seed(*vez as u64 + 5000));
            passos
                .iter()
                .any(|passo| assistente.ouvir(passo) == Some(Percepcao::Acordou))
        });
        acordou.into_iter().filter(|&acordou| acordou).count()
    }

    /// A palavra, uma pausa curta e o comando. Devolve o que a assistente percebeu em cada conversa.
    fn conversar(
        &self,
        ativacao: &Arc<Detector>,
        comandos: &Arc<Detector>,
        palavras: &[Vec<f32>],
        falas: &[(&str, &Vec<f32>)],
        relacao: Option<f32>,
    ) -> Vec<Vec<Percepcao>> {
        let itens: Vec<(usize, &Vec<f32>)> =
            falas.iter().map(|(_, fala)| *fala).enumerate().collect();
        paralelo::mapear(&itens, |(vez, fala)| {
            let sorte = &mut Rng::with_seed(*vez as u64 + 5000);
            let mut tudo = palavras[vez % palavras.len()].clone();
            tudo.resize(tudo.len() + sorte.usize(TAXA / 10..TAXA / 2), 0.0);
            tudo.extend(*fala);
            let mut assistente = Assistente::default();
            assistente.trocar_ativacao(Some(ativacao.clone()));
            assistente.trocar_comandos(Some(comandos.clone()));
            self.encenar(&tudo, relacao, sorte)
                .iter()
                .filter_map(|passo| assistente.ouvir(passo))
                .collect()
        })
    }
}
