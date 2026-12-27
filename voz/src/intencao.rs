//! Descobre o que a pessoa pediu a partir do texto que a assistente escreveu.
//!
//! O modelo escreve como soa: "Rihanna" vira "Rirana", e "no Spotify" pode virar "nos Patifai". Por isso os nomes são
//! comparados pelo som, e trocar uma letra por outra de som vizinho custa pouco.

use crate::dados::{Comando, Musica, sem_acento};

#[derive(Clone, Debug, PartialEq)]
pub enum Intencao {
    /// Um dos comandos da página, pelo código dele.
    Comando(String),
    /// Procurar no YouTube.
    Pesquisar(String),
    /// Tocar no Spotify uma das músicas da página.
    Tocar(Musica),
    /// Tocar no Spotify algo que não está na página.
    TocarSemLink(String),
}

/// O texto começa pela palavra que acorda, que pode sair em pedaços. O pedido vem logo depois dela.
const PALAVRAS_ANTES_DO_PEDIDO: usize = 6;
/// O que cabe a mais entre as duas: "abre o YouTube e".
const PALAVRAS_PARA_ABRIR: usize = 4;
/// Palavras soltas que podem ter vindo depois do pedido, como um resto de conversa.
const SOBRA: usize = 2;
/// A partir daqui, a frase dita e a frase de um comando são a mesma.
const MESMA_FRASE: f32 = 0.8;
/// Nomes de artistas saem mais tortos do que frases, principalmente os estrangeiros.
const MESMO_NOME: f32 = 0.7;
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
const CORTESIAS: &[&[&str]] = &[
    &["por", "favor"],
    &["pra", "mim"],
    &["para", "mim"],
    &["na", "tv"],
    &["na", "televisao"],
];

pub fn entender(texto: &str, comandos: &[Comando], musicas: &[Musica]) -> Option<Intencao> {
    let palavras = palavras(texto);
    let palavras: Vec<&str> = palavras.iter().map(String::as_str).collect();
    let comando = |sobra| {
        let frase = |dito: &str, comando: &Comando| semelhanca(dito, &comando.frase);
        mais_parecido(&palavras, sobra, comandos, MESMA_FRASE, frase)
            .map(|comando| Intencao::Comando(comando.id.clone()))
    };
    let comando_com_sobra = || (1..=SOBRA).find_map(comando);
    let musica = |palavras: &[&str], sobra| {
        let nome = |dito: &str, musica: &Musica| semelhanca_com_nome(dito, &musica.nome);
        mais_parecido(palavras, sobra, musicas, MESMO_NOME, nome)
            .map(|musica| Intencao::Tocar(musica.clone()))
    };

    if let Some(comando) = comando(0) {
        return Some(comando);
    }
    let Some((assunto, onde)) = pedido_livre(&palavras) else {
        // Sem um verbo conhecido, ainda pode ser só o nome da música.
        return musica(&palavras, 0).or_else(comando_com_sobra);
    };
    let texto = sem_ligacoes(&assunto).join(" ");
    let pedida = || (0..=SOBRA).find_map(|sobra| musica(&assunto, sobra));
    match onde {
        Onde::YouTube => Some(Intencao::Pesquisar(texto)),
        Onde::Spotify => pedida()
            .or_else(|| musica(&sem_no(&assunto), 0))
            .or(Some(Intencao::TocarSemLink(texto))),
        // "Coloca na TV ao vivo" é um comando, e não uma música.
        Onde::TantoFaz => pedida()
            .or_else(comando_com_sobra)
            .or(Some(Intencao::Pesquisar(texto))),
    }
}

/// O item que soa como o fim do que foi dito, sem contar a `sobra`. O começo pode ter a palavra que acorda ou rodeios,
/// como em "uma música da Anitta". Se mais de um servir, vale o que mais se parece com a frase inteira: "This Is
/// Coldplay" também termina com "Coldplay".
fn mais_parecido<'a, T>(
    palavras: &[&str],
    sobra: usize,
    itens: &'a [T],
    corte: f32,
    semelhanca: impl Fn(&str, &T) -> f32,
) -> Option<&'a T> {
    let palavras = &palavras[..palavras.len().saturating_sub(sobra)];
    let finais: Vec<String> = (0..palavras.len().min(PALAVRAS_ANTES_DO_PEDIDO))
        .map(|inicio| palavras[inicio..].join(" "))
        .collect();
    let frase = finais.first()?;
    itens
        .iter()
        .filter(|item| finais.iter().any(|dito| semelhanca(dito, item) >= corte))
        .max_by(|a, b| semelhanca(frase, a).total_cmp(&semelhanca(frase, b)))
}

#[derive(Clone, Copy, PartialEq)]
enum Onde {
    YouTube,
    Spotify,
    TantoFaz,
}

/// O assunto de um pedido que ninguém gravou e o aplicativo que a pessoa citou.
fn pedido_livre<'a>(palavras: &[&'a str]) -> Option<(Vec<&'a str>, Onde)> {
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
    let onde = if tirar_aplicativo(&mut assunto, "youtube") || youtube_antes {
        Onde::YouTube
    } else if tirar_aplicativo(&mut assunto, "spotify") || spotify_antes {
        Onde::Spotify
    } else if matches!(verbo, Verbo::Pesquisar) {
        Onde::YouTube
    } else {
        Onde::TantoFaz
    };
    (!assunto.is_empty()).then_some((assunto, onde))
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

/// Sem os artigos do começo. A última palavra fica, qualquer que seja.
fn sem_ligacoes<'a, 'b>(assunto: &'b [&'a str]) -> &'b [&'a str] {
    let ultima = assunto.len().saturating_sub(1);
    let sobras = assunto[..ultima]
        .iter()
        .take_while(|palavra| LIGACOES.contains(palavra))
        .count();
    &assunto[sobras..]
}

/// Em "toca Izanos Spotify", o "no" grudou no nome.
fn sem_no<'a>(assunto: &[&'a str]) -> Vec<&'a str> {
    let mut assunto = assunto.to_vec();
    if let Some(ultima) = assunto.last_mut() {
        let nome = ["nos", "no", "nu"]
            .iter()
            .find_map(|no| ultima.strip_suffix(no));
        *ultima = nome.unwrap_or(ultima);
    }
    assunto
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
fn semelhanca(a: &str, b: &str) -> f32 {
    comparar(&sons(a), &sons(b), 0.0)
}

/// Compara com um nome, mesmo que "no Spotify" tenha grudado no fim dele. Esse fim conta metade, para um nome curto não
/// ser aceito só por causa dele.
fn semelhanca_com_nome(dito: &str, nome: &str) -> f32 {
    const FIM: &str = "no spotify";
    let desconto = peso(&sons(FIM)) / 2.0;
    let com_fim = comparar(&sons(dito), &sons(&format!("{nome} {FIM}")), desconto);
    semelhanca(dito, nome).max(com_fim)
}

/// O `desconto` é a parte que as duas têm em comum sem que isso queira dizer alguma coisa.
fn comparar(a: &[u8], b: &[u8], desconto: f32) -> f32 {
    let maior = peso(a).max(peso(b)) - desconto;
    if maior <= 0.0 {
        return 0.0;
    }
    1.0 - distancia(a, b) / maior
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
    use crate::tv::{Acao, Link, Tecla};

    fn musica(nome: &str) -> Musica {
        let link = "https://open.spotify.com/playlist/5xddIVAtLrZKtt4YGLM1SQ".to_owned();
        Musica {
            nome: nome.into(),
            link: Link::try_from(link).unwrap(),
        }
    }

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
        let musicas = [
            "Marília Mendonça",
            "This Is Coldplay",
            "Coldplay",
            "Billie Eilish",
            "Matheus & Kauan",
            "Legião Urbana",
            "Queen",
            "Anitta",
            "Djavan",
            "Iza",
            "Treino",
        ]
        .map(musica);
        entender(dito, &comandos, &musicas)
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
    fn toca_as_musicas_da_pagina_mesmo_com_o_nome_torto() {
        for (dito, nome) in [
            ("Computadô toca Marília Mendonça", "Marília Mendonça"),
            ("Toca codeplay no Spativai.", "Coldplay"),
            ("Quero ouvir Billy Eles.", "Billie Eilish"),
            ("Toca Matheus e Kauan nos Patifai", "Matheus & Kauan"),
            ("Toca de javanos pattivai", "Djavan"),
            ("Pesquisa Legião Urbana no Spotify", "Legião Urbana"),
            ("Abre o Spotify e toca Legião Urbana", "Legião Urbana"),
            ("Tocaquin", "Queen"),
            ("Toca uma música da Anita, por favor", "Anitta"),
            ("Toca a minha playlist de treino", "Treino"),
            ("Computador, Coldplay", "Coldplay"),
            ("Toca Coldplay no Spotify", "Coldplay"),
            ("Toca dizes codeplay", "This Is Coldplay"),
            ("Toca dis is codeplay nos Patifai", "This Is Coldplay"),
            ("Toca Izanos Spotify", "Iza"),
            ("Toca Matheus e Kauan ao vivo", "Matheus & Kauan"),
        ] {
            let certo = Some(Intencao::Tocar(musica(nome)));
            assert_eq!(entendido(dito), certo, "{dito}");
        }
    }

    #[test]
    fn sem_o_link_procura_no_youtube_ou_abre_o_aplicativo_pedido() {
        for (dito, certo) in [
            ("Toca Rirana", Intencao::Pesquisar("rirana".into())),
            (
                "Toca uma música da Rirana",
                Intencao::Pesquisar("musica da rirana".into()),
            ),
            (
                "Toca Rirana no Spotify",
                Intencao::TocarSemLink("rirana".into()),
            ),
            // Quem pede o YouTube quer o vídeo.
            (
                "Toca Coldplay no YouTube",
                Intencao::Pesquisar("coldplay".into()),
            ),
        ] {
            assert_eq!(entendido(dito), Some(certo), "{dito}");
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
            ("Computador, coloca na tevê ao vivo indici", "tv-ao-vivo"),
            ("Computador, aumenta o volume da música", "aumenta-o-volume"),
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
            "Abre o Spotify",
        ] {
            assert_eq!(entendido(dito), None, "{dito}");
        }
    }

    #[test]
    fn compara_pelo_som() {
        assert_eq!(semelhanca("RIHANNA", "rihana"), 1.0);
        assert!(semelhanca("Rirana", "Rihanna") > 0.9);
        assert!(semelhanca("codeplay", "Coldplay") > semelhanca("codeplay", "Adele") + 0.3);
        assert_eq!(semelhanca("", ""), 0.0);
    }
}
