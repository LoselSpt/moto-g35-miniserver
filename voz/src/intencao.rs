//! Descobre o que a pessoa pediu a partir do texto que a assistente escreveu.
//!
//! O modelo escreve como soa: "Rihanna" vira "Rirana", e "no Spotify" pode virar "nos Patifai". Por isso os nomes são
//! comparados pelo som, e trocar uma letra por outra de som vizinho custa pouco.

use crate::dados::{Comando, sem_acento};

#[derive(Clone, Debug, PartialEq)]
pub enum Intencao {
    /// Um dos comandos da página, pelo código dele.
    Comando(String),
    /// Procurar no YouTube.
    Pesquisar(String),
    /// Tocar no Spotify.
    Tocar(String),
}

/// O texto começa pela palavra que acorda, que pode sair em pedaços. O pedido vem logo depois dela.
const PALAVRAS_ANTES_DO_PEDIDO: usize = 6;
/// O que cabe a mais entre as duas: "abre o YouTube e".
const PALAVRAS_PARA_ABRIR: usize = 4;
/// A partir daqui, a frase dita e a frase de um comando são a mesma.
const MESMA_FRASE: f32 = 0.8;
/// O nome de um aplicativo costuma sair torto, mas no fim do pedido quase nada mais se parece com ele.
const MESMO_APLICATIVO: f32 = 0.6;

const PESQUISAR: &[&str] = &[
    "pesquisa",
    "pesquisar",
    "pesquise",
    "procura",
    "procurar",
    "procure",
    "busca",
    "buscar",
    "busque",
    "assistir",
    "ver",
];
const TOCAR: &[&str] = &[
    "toca", "tocar", "toque", "ouvir", "escutar", "coloca", "colocar", "coloque", "bota", "botar",
    "bote", "poe",
];
/// Palavras que ligam o verbo ao assunto e não fazem parte dele.
const LIGACOES: &[&str] = &["a", "o", "as", "os", "um", "uma", "por", "sobre"];
/// Em um pedido de música, o que interessa é o nome: "uma música da banda X" é "X".
const RODEIOS: &[&str] = &[
    "musica", "musicas", "alguma", "coisa", "banda", "cantor", "cantora", "de", "da", "do",
];
const CORTESIAS: &[&[&str]] = &[
    &["por", "favor"],
    &["pra", "mim"],
    &["para", "mim"],
    &["na", "tv"],
    &["na", "televisao"],
];

pub fn entender(texto: &str, comandos: &[Comando]) -> Option<Intencao> {
    let palavras = palavras(texto);
    let palavras: Vec<&str> = palavras.iter().map(String::as_str).collect();
    comando_dito(&palavras, comandos)
        .map(Intencao::Comando)
        .or_else(|| pedido_livre(&palavras))
}

/// O comando cuja frase é a mesma que foi dita, com ou sem a palavra que acorda antes.
fn comando_dito(palavras: &[&str], comandos: &[Comando]) -> Option<String> {
    let nota = |comando: &Comando| {
        (0..palavras.len().min(PALAVRAS_ANTES_DO_PEDIDO))
            .map(|inicio| semelhanca(&palavras[inicio..].join(" "), &comando.frase))
            .fold(0.0, f32::max)
    };
    comandos
        .iter()
        .map(|comando| (nota(comando), comando))
        .filter(|(nota, _)| *nota >= MESMA_FRASE)
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, comando)| comando.id.clone())
}

fn pedido_livre(palavras: &[&str]) -> Option<Intencao> {
    let (lugar, (verbo, colado)) = palavras
        .iter()
        .take(PALAVRAS_ANTES_DO_PEDIDO + PALAVRAS_PARA_ABRIR)
        .enumerate()
        .find_map(|(lugar, palavra)| Some((lugar, verbo(palavra)?)))?;
    let (antes, depois) = (&palavras[..lugar], &palavras[lugar + 1..]);
    let aberto = |nome| {
        antes
            .iter()
            .any(|dito| semelhanca(dito, nome) >= MESMO_APLICATIVO)
    };
    let (youtube_antes, spotify_antes) = (aberto("youtube"), aberto("spotify"));
    if lugar >= PALAVRAS_ANTES_DO_PEDIDO && !youtube_antes && !spotify_antes {
        return None;
    }
    let mut assunto: Vec<&str> = colado.into_iter().chain(depois.iter().copied()).collect();

    while let Some(cortesia) = CORTESIAS.iter().find(|c| assunto.starts_with(c)) {
        assunto.drain(..cortesia.len());
    }
    while let Some(cortesia) = CORTESIAS.iter().find(|c| assunto.ends_with(c)) {
        assunto.truncate(assunto.len() - cortesia.len());
    }
    let no_youtube = tirar_aplicativo(&mut assunto, "youtube") || youtube_antes;
    let no_spotify = !no_youtube && (tirar_aplicativo(&mut assunto, "spotify") || spotify_antes);
    if assunto.is_empty() {
        return None;
    }
    let assunto = assunto.join(" ");
    Some(match verbo {
        Verbo::Pesquisar if !no_spotify => Intencao::Pesquisar(sem_comeco(&assunto, &[LIGACOES])),
        Verbo::Tocar if no_youtube => Intencao::Pesquisar(sem_comeco(&assunto, &[LIGACOES])),
        _ => Intencao::Tocar(assunto),
    })
}

#[derive(Clone, Copy)]
enum Verbo {
    Pesquisar,
    Tocar,
}

/// O verbo do pedido e o que tiver ficado colado nele: "tocaquin" é "toca" e "quin".
fn verbo(palavra: &str) -> Option<(Verbo, Option<&str>)> {
    if PESQUISAR.contains(&palavra) {
        return Some((Verbo::Pesquisar, None));
    }
    if TOCAR.contains(&palavra) {
        return Some((Verbo::Tocar, None));
    }
    let colado = palavra
        .strip_prefix("tocar")
        .or_else(|| palavra.strip_prefix("toca"))?;
    Some((Verbo::Tocar, (colado.len() > 2).then_some(colado)))
}

/// Tira "no YouTube" ou "no Spotify" do fim do pedido, mesmo que tenha saído em pedaços.
fn tirar_aplicativo(assunto: &mut Vec<&str>, nome: &str) -> bool {
    let nome = format!("no {nome}");
    let inicio = (assunto.len().saturating_sub(4)..assunto.len())
        .map(|inicio| (semelhanca(&assunto[inicio..].join(" "), &nome), inicio))
        .filter(|(nota, _)| *nota >= MESMO_APLICATIVO)
        .max_by(|(a, _), (b, _)| a.total_cmp(b));
    if let Some((_, inicio)) = inicio {
        assunto.truncate(inicio);
    }
    inicio.is_some()
}

/// Só o nome do que tocar, sem "uma música da banda".
pub fn sem_rodeios(assunto: &str) -> String {
    sem_comeco(assunto, &[LIGACOES, RODEIOS])
}

/// Tira do começo as palavras que não dizem nada. A última fica, qualquer que seja.
fn sem_comeco(assunto: &str, sobras: &[&[&str]]) -> String {
    let mut resto = assunto;
    while let Some((palavra, depois)) = resto.split_once(' ')
        && sobras.iter().any(|sobras| sobras.contains(&palavra))
    {
        resto = depois;
    }
    resto.to_owned()
}

/// Letras minúsculas sem acento e números, separados por espaço.
fn palavras(texto: &str) -> Vec<String> {
    let texto: String = texto.to_lowercase().chars().map(sem_acento).collect();
    texto
        .split(|letra: char| !letra.is_ascii_alphanumeric())
        .filter(|palavra| !palavra.is_empty())
        .map(str::to_owned)
        .collect()
}

/// De 0 (nada a ver) a 1 (mesmo som).
pub fn semelhanca(a: &str, b: &str) -> f32 {
    let (a, b) = (sons(a), sons(b));
    let maior = peso(&a).max(peso(&b));
    if maior == 0.0 {
        return 0.0;
    }
    1.0 - distancia(&a, &b) / maior
}

/// Escreve do jeito que um brasileiro lê, com uma letra para cada som.
fn sons(texto: &str) -> Vec<u8> {
    #[rustfmt::skip]
    const TROCAS: &[(&str, &str)] = &[
        ("sch", "x"), ("sh", "x"), ("ch", "x"), ("ph", "f"), ("th", "t"), ("ck", "k"), ("qu", "k"), ("ee", "i"),
        ("oo", "u"), ("nh", "n"), ("lh", "l"), ("ce", "se"), ("ci", "si"), ("cy", "si"), ("ge", "je"), ("gi", "ji"),
        ("c", "k"), ("q", "k"), ("w", "u"), ("y", "i"), ("z", "s"), ("h", "r"),
    ];
    let mut sons = palavras(&texto.replace('&', " e "))
        .into_iter()
        .map(|palavra| match palavra.as_str() {
            "the" => "de".to_owned(),
            "jr" => "junior".to_owned(),
            _ => TROCAS
                .iter()
                .fold(palavra, |palavra, (de, para)| palavra.replace(de, para)),
        })
        .collect::<String>()
        .into_bytes();
    sons.dedup();
    sons
}

fn vogal(som: u8) -> bool {
    matches!(som, b'a' | b'e' | b'i' | b'o' | b'u')
}

/// Quanto custa um som sumir. Vogais e sons de fim de sílaba somem fácil na fala.
fn sumir(som: u8) -> f32 {
    match som {
        _ if vogal(som) => 0.4,
        b's' | b'n' | b'm' | b'r' | b'l' => 0.6,
        _ => 0.9,
    }
}

fn trocar(a: u8, b: u8) -> f32 {
    const VIZINHOS: &[&[u8; 2]] = &[
        b"pb", b"td", b"kg", b"fv", b"sx", b"xj", b"mn", b"lr", b"lu", b"ij", b"vu", b"gj", b"tx",
        b"dj",
    ];
    if a == b {
        0.0
    } else if vogal(a) && vogal(b) {
        0.35
    } else if VIZINHOS.contains(&&[a, b]) || VIZINHOS.contains(&&[b, a]) {
        0.4
    } else {
        1.1
    }
}

fn peso(sons: &[u8]) -> f32 {
    sons.iter().map(|&som| sumir(som)).sum()
}

/// O menor custo para transformar um som no outro.
fn distancia(a: &[u8], b: &[u8]) -> f32 {
    let mut linha: Vec<f32> = (0..=b.len()).map(|ate| peso(&b[..ate])).collect();
    for &de in a {
        let mut diagonal = linha[0];
        linha[0] += sumir(de);
        for (i, &para) in b.iter().enumerate() {
            let custo = (diagonal + trocar(de, para))
                .min(linha[i + 1] + sumir(de))
                .min(linha[i] + sumir(para));
            diagonal = std::mem::replace(&mut linha[i + 1], custo);
        }
    }
    linha[b.len()]
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::dados::codigo;
    use crate::tv::{Acao, Tecla};

    fn entendido(dito: &str) -> Option<Intencao> {
        let comandos = [
            "abre a Netflix",
            "abre o YouTube",
            "aumenta o volume",
            "abaixa o volume",
            "tira o som",
            "pausa o vídeo",
            "volta pro início",
            "desliga a TV",
            "ligar a TV",
            "TV ao vivo",
        ]
        .map(|frase| Comando {
            id: codigo(frase),
            frase: frase.into(),
            acao: Acao::Tecla {
                tecla: Tecla::Home,
                vezes: 1,
            },
        });
        entender(dito, &comandos)
    }

    #[test]
    fn entende_o_que_procurar_no_youtube() {
        for (dito, assunto) in [
            (
                "Computa dor, pesquisa a receita de bolo de senoura no YouTube.",
                "receita de bolo de senoura",
            ),
            (
                "Abre o YouTube e pesquisa Gameplay de Valorant.",
                "gameplay de valorant",
            ),
            (
                "Procura música para estudar no YouTube",
                "musica para estudar",
            ),
            (
                "Pesquisa pra mim sobre a história do Egito antigo, por favor",
                "historia do egito antigo",
            ),
            (
                "Quero ver melhores momentos do jogo",
                "melhores momentos do jogo",
            ),
            ("Toca Beyoncé no YouTube", "beyonce"),
            (
                "Compu ta do abra o YouTube e procura história do Egito antigo",
                "historia do egito antigo",
            ),
        ] {
            let certo = Some(Intencao::Pesquisar(assunto.into()));
            assert_eq!(entendido(dito), certo, "{dito}");
        }
    }

    #[test]
    fn entende_o_que_tocar_no_spotify() {
        for (dito, assunto) in [
            ("Computadô toca Marília Mendonça", "marilia mendonca"),
            ("Toca codeplay no Spativai.", "codeplay"),
            ("Quero ouvir Billy Eles.", "billy eles"),
            ("Toca Matheus e Kauan nos Patifai", "matheus e kauan"),
            ("Pesquisa Legião Urbana no Spotify", "legiao urbana"),
            ("Abre o Spotify e toca Legião Urbana", "legiao urbana"),
            ("Abre o Spativai e toca Queen", "queen"),
            ("Tocaquin", "quin"),
            ("Toca uma música da Anita, por favor", "uma musica da anita"),
        ] {
            let certo = Some(Intencao::Tocar(assunto.into()));
            assert_eq!(entendido(dito), certo, "{dito}");
        }
    }

    #[test]
    fn reconhece_os_comandos_da_pagina_pelo_texto() {
        for (dito, id) in [
            ("Computa dor, desliga a TV.", "desliga-a-tv"),
            ("Tira o som", "tira-o-som"),
            ("Abra o YouTube.", "abre-o-youtube"),
            ("Compu ta do abre a Netflix", "abre-a-netflix"),
            ("Volta para o início.", "volta-pro-inicio"),
            ("Computador liga a TV.", "ligar-a-tv"),
            ("Computador, tevê ao vivo", "tv-ao-vivo"),
        ] {
            let certo = Some(Intencao::Comando(id.into()));
            assert_eq!(entendido(dito), certo, "{dito}");
        }
    }

    #[test]
    fn nao_inventa_pedidos() {
        for dito in [
            "",
            "Computador",
            "E aí, tudo bem com você?",
            "Eu acho que amanhã a gente vai ver o filme",
            "Pesquisa no YouTube.",
            "Toca",
        ] {
            assert_eq!(entendido(dito), None, "{dito}");
        }
    }

    #[test]
    fn do_pedido_de_musica_fica_so_o_nome() {
        assert_eq!(sem_rodeios("uma musica da anita"), "anita");
        assert_eq!(
            sem_rodeios("os paralamas do sucesso"),
            "paralamas do sucesso"
        );
        assert_eq!(sem_rodeios("a"), "a");
    }

    #[test]
    fn compara_pelo_som() {
        assert_eq!(semelhanca("RIHANNA", "rihana"), 1.0);
        assert!(semelhanca("Rirana", "Rihanna") > 0.9);
        assert!(semelhanca("codeplay", "Coldplay") > semelhanca("codeplay", "Adele") + 0.3);
        assert_eq!(semelhanca("", ""), 0.0);
    }
}
