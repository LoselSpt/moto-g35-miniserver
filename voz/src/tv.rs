//! Comanda uma TV Roku pela rede de casa, com o External Control Protocol (ECP) dela.

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use http_body_util::{BodyExt, Empty, Limited};
use hyper::body::Bytes;
use hyper::header::HOST;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::{sleep, timeout};

use crate::dados::sem_acento;

pub const PORTA: u16 = 8060;
const LIMITE: Duration = Duration::from_secs(4);
const TAMANHO_MAXIMO: usize = 256 * 1024;
/// Botões repetidos sem pausa se perdem.
const ENTRE_TOQUES: Duration = Duration::from_millis(150);
const MAXIMO_DE_TOQUES: u8 = 20;

/// O caminho até o campo de pesquisa do YouTube, com os segundos de espera antes de cada passo. O aplicativo não avisa
/// quando uma tela fica pronta, e um botão apertado cedo demais se perde ou sai do aplicativo.
const ATE_A_PESQUISA: [(u64, &str); 6] = [
    // Só ao abrir o YouTube começa sempre da mesma tela. Se ele já estiver aberto, isto fecha.
    (0, "keypress/Home"),
    (2, "launch/837"),
    // "Quem está assistindo?": fica com a conta destacada.
    (8, "keypress/Select"),
    // Abre o menu do lado, sobe do início para a pesquisa e entra.
    (5, "keypress/Left"),
    (1, "keypress/Up"),
    (1, "keypress/Select"),
];
const PARA_LIGAR: u64 = 6;
const SPOTIFY: &str = "22297";
const O_QUE_TOCA: [&str; 4] = ["artist", "album", "playlist", "track"];
const ATE_O_TECLADO: u64 = 3;
const MAIOR_PESQUISA: usize = 100;
/// Nos testes, a TV é de mentira e não precisa de tempo para trocar de tela.
const PRESSA: u32 = if cfg!(test) { 500 } else { 1 };

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Acao {
    Abrir {
        app: App,
    },
    Tecla {
        tecla: Tecla,
        vezes: u8,
    },
    /// Procura no YouTube e deixa os resultados na tela.
    Pesquisar {
        texto: String,
    },
    /// Abre o Spotify já no que é para tocar.
    Tocar {
        link: Link,
    },
}

impl Acao {
    /// Quem mexe no volume ou pausa espera resposta na hora. Já abrir um aplicativo leva segundos, e desligar a TV por
    /// engano incomoda: nesses casos, compensa ter certeza antes.
    pub fn tem_pressa(&self) -> bool {
        let Self::Tecla { tecla, .. } = self else {
            return false;
        };
        !matches!(tecla, Tecla::PowerOn | Tecla::PowerOff)
    }
}

/// Botões do controle. Os nomes são os que a TV espera.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tecla {
    Home,
    Back,
    Select,
    Up,
    Down,
    Left,
    Right,
    Play,
    Rev,
    Fwd,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    PowerOn,
    PowerOff,
    InputTuner,
    InputHDMI1,
    InputHDMI2,
    InputHDMI3,
}

/// Código de um aplicativo da TV. Como vai no endereço do pedido, só aceita letras, números e pontos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct App(String);

impl TryFrom<String> for App {
    type Error = &'static str;

    fn try_from(codigo: String) -> Result<Self, Self::Error> {
        let valido = |letra: char| letra.is_ascii_alphanumeric() || letra == '.';
        if codigo.is_empty() || codigo.len() > 40 || !codigo.chars().all(valido) {
            return Err("código de aplicativo inválido");
        }
        Ok(Self(codigo))
    }
}

impl App {
    pub fn spotify() -> Self {
        Self(SPOTIFY.into())
    }
}

/// Algo do Spotify, na forma que a TV espera: "spotify:playlist:" e um código de 22 letras e números.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Link(String);

impl TryFrom<String> for Link {
    type Error = &'static str;

    /// Aceita o link que o Spotify copia, como `https://open.spotify.com/intl-pt/artist/CODIGO?si=...`.
    fn try_from(texto: String) -> Result<Self, Self::Error> {
        let partes: Vec<&str> = texto.trim().split([':', '/', '?']).collect();
        let do_spotify = partes
            .iter()
            .any(|parte| ["spotify", "open.spotify.com"].contains(parte));
        let valido = |codigo: &str| {
            codigo.len() == 22 && codigo.chars().all(|letra| letra.is_ascii_alphanumeric())
        };
        partes
            .windows(2)
            .find(|par| do_spotify && O_QUE_TOCA.contains(&par[0]) && valido(par[1]))
            .map(|par| Self(format!("spotify:{}:{}", par[0], par[1])))
            .ok_or("Use o link de um artista, álbum, playlist ou música do Spotify.")
    }
}

impl Link {
    fn tipo(&self) -> &str {
        self.0.split(':').nth(1).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Erro {
    SemResposta,
    Recusou,
    Estranha(StatusCode),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SemResposta => f.write_str("a TV não respondeu"),
            Self::Recusou => f.write_str(
                "a TV recusou: o controle por aplicativos está limitado nas configurações dela",
            ),
            Self::Estranha(codigo) => write!(f, "a TV respondeu {codigo}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Situacao {
    pub modelo: String,
    pub ligada: bool,
    /// Quando limitado, a TV recusa parte dos comandos.
    pub limitada: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Aplicativo {
    pub app: String,
    pub nome: String,
}

/// Uma TV em um endereço da rede.
#[derive(Clone, Copy)]
pub struct Tv(pub SocketAddr);

impl Tv {
    pub fn em(ip: Ipv4Addr) -> Self {
        Self((ip, PORTA).into())
    }

    pub async fn executar(self, acao: &Acao) -> Result<(), Erro> {
        match acao {
            Acao::Abrir { app } => {
                self.ligar().await?;
                self.mandar(&format!("launch/{}", app.0)).await
            }
            Acao::Tecla { tecla, vezes } => {
                for vez in 0..(*vezes).clamp(1, MAXIMO_DE_TOQUES) {
                    if vez > 0 {
                        sleep(ENTRE_TOQUES).await;
                    }
                    self.apertar(&format!("{tecla:?}")).await?;
                }
                Ok(())
            }
            Acao::Pesquisar { texto } => {
                self.ligar().await?;
                self.pesquisar(texto).await
            }
            Acao::Tocar { link } => {
                self.ligar().await?;
                let (conteudo, tipo) = (em_codigo(&link.0), link.tipo());
                self.mandar(&format!(
                    "launch/{SPOTIFY}?contentId={conteudo}&mediaType={tipo}"
                ))
                .await
            }
        }
    }

    /// Acende a tela, se a TV estiver em espera.
    async fn ligar(self) -> Result<(), Erro> {
        if !self.situacao().await?.ligada {
            self.apertar("PowerOn").await?;
            esperar(PARA_LIGAR).await;
        }
        Ok(())
    }

    async fn apertar(self, botao: &str) -> Result<(), Erro> {
        self.mandar(&format!("keypress/{botao}")).await
    }

    async fn mandar(self, ordem: &str) -> Result<(), Erro> {
        self.pedir(Method::POST, &format!("/{ordem}"))
            .await
            .map(drop)
    }

    async fn pesquisar(self, texto: &str) -> Result<(), Erro> {
        for (segundos, ordem) in ATE_A_PESQUISA {
            esperar(segundos).await;
            self.mandar(ordem).await?;
        }
        esperar(ATE_O_TECLADO).await;
        let letras = texto.to_lowercase();
        for letra in letras.chars().map(sem_acento).take(MAIOR_PESQUISA) {
            let letra = em_codigo(letra.encode_utf8(&mut [0; 4]));
            self.apertar(&format!("Lit_{letra}")).await?;
            sleep(ENTRE_TOQUES).await;
        }
        self.apertar("Enter").await
    }

    /// Está ligada e com som?
    pub async fn da_para_ouvir(self) -> Result<bool, Erro> {
        Ok(self.situacao().await?.ligada && !self.muda().await?)
    }

    /// Tira ou devolve o som, se já não estiver do jeito pedido.
    pub async fn deixar_muda(self, muda: bool) -> Result<(), Erro> {
        if self.muda().await? != muda {
            self.apertar("VolumeMute").await?;
        }
        Ok(())
    }

    async fn muda(self) -> Result<bool, Erro> {
        let audio = self.pedir(Method::GET, "/query/audio-device").await?;
        Ok(entre(&audio, "<muted>", "</muted>").is_some_and(|(muda, _)| muda == "true"))
    }

    pub async fn situacao(self) -> Result<Situacao, Erro> {
        let ficha = self.pedir(Method::GET, "/query/device-info").await?;
        let campo = |nome: &str| {
            entre(&ficha, &format!("<{nome}>"), &format!("</{nome}>")).map(|(valor, _)| valor)
        };
        Ok(Situacao {
            modelo: campo("model-name").map(sem_codigos).unwrap_or_default(),
            ligada: campo("power-mode") == Some("PowerOn"),
            limitada: campo("ecp-setting-mode") == Some("limited"),
        })
    }

    pub async fn aplicativos(self) -> Result<Vec<Aplicativo>, Erro> {
        let lista = self.pedir(Method::GET, "/query/apps").await?;
        let mut resto = lista.as_str();
        let mut aplicativos = Vec::new();
        while let Some((item, depois)) = entre(resto, "<app ", "</app>") {
            resto = depois;
            if let (Some((app, _)), Some((_, nome))) =
                (entre(item, "id=\"", "\""), item.split_once('>'))
            {
                aplicativos.push(Aplicativo {
                    app: app.to_owned(),
                    nome: sem_codigos(nome),
                });
            }
        }
        Ok(aplicativos)
    }

    async fn pedir(self, metodo: Method, caminho: &str) -> Result<String, Erro> {
        let conversa = async {
            let conexao = TokioIo::new(TcpStream::connect(self.0).await.ok()?);
            let (mut envio, conexao) = hyper::client::conn::http1::handshake(conexao).await.ok()?;
            tokio::spawn(conexao);
            let pedido = Request::builder()
                .method(metodo)
                .uri(caminho)
                .header(HOST, self.0.to_string());
            let resposta = envio
                .send_request(pedido.body(Empty::<Bytes>::new()).ok()?)
                .await
                .ok()?;
            let codigo = resposta.status();
            let corpo = Limited::new(resposta.into_body(), TAMANHO_MAXIMO)
                .collect()
                .await
                .ok()?
                .to_bytes();
            Some((codigo, String::from_utf8_lossy(&corpo).into_owned()))
        };
        match timeout(LIMITE, conversa).await {
            Ok(Some((codigo, corpo))) if codigo.is_success() => Ok(corpo),
            Ok(Some((StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED, _))) => Err(Erro::Recusou),
            Ok(Some((codigo, _))) => Err(Erro::Estranha(codigo)),
            Ok(None) | Err(_) => Err(Erro::SemResposta),
        }
    }
}

async fn esperar(segundos: u64) {
    sleep(Duration::from_secs(segundos) / PRESSA).await;
}

/// O que não é letra nem número vai em código, para não mudar o endereço do pedido.
fn em_codigo(texto: &str) -> String {
    texto
        .bytes()
        .map(|byte| match byte {
            _ if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// O texto entre duas marcas e o que vem depois dele.
fn entre<'a>(texto: &'a str, antes: &str, depois: &str) -> Option<(&'a str, &'a str)> {
    texto.split_once(antes)?.1.split_once(depois)
}

fn sem_codigos(texto: &str) -> String {
    let trocas = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ];
    trocas
        .iter()
        .fold(texto.to_owned(), |texto, (codigo, letra)| {
            texto.replace(codigo, letra)
        })
}

/// Pergunta na rede de casa quem é uma TV Roku e devolve o endereço da primeira que responder.
pub async fn procurar() -> io::Result<Option<Ipv4Addr>> {
    const GRUPO: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
    const PERGUNTA: &str = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: roku:ecp\r\n\r\n";

    let rede = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    // O Wi-Fi pode perder um dos avisos.
    for _ in 0..2 {
        rede.send_to(PERGUNTA.as_bytes(), GRUPO).await?;
    }
    let resposta = async {
        let mut dados = [0; 1500];
        loop {
            let (tamanho, quem) = rede.recv_from(&mut dados).await?;
            let texto = String::from_utf8_lossy(&dados[..tamanho]).to_lowercase();
            if let SocketAddr::V4(quem) = quem
                && texto.contains("roku:ecp")
                && de_casa(*quem.ip())
            {
                return Ok(*quem.ip());
            }
        }
    };
    timeout(LIMITE, resposta).await.ok().transpose()
}

/// Só endereços de rede doméstica valem como TV, para o serviço não virar ponte para outros lugares.
pub fn de_casa(ip: Ipv4Addr) -> bool {
    ip.is_private()
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    type Pedidos = Arc<Mutex<Vec<String>>>;

    /// Uma TV de mentira, que anota os pedidos e responde sempre igual.
    async fn tv_de_teste(resposta: &'static str) -> (Tv, Pedidos) {
        let rede = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let tv = Tv(rede.local_addr().unwrap());
        let pedidos = Pedidos::default();
        let anotados = pedidos.clone();
        tokio::spawn(async move {
            while let Ok((mut conexao, _)) = rede.accept().await {
                let mut dados = [0; 2048];
                let tamanho = conexao.read(&mut dados).await.unwrap();
                let pedido = String::from_utf8_lossy(&dados[..tamanho]).into_owned();
                anotados
                    .lock()
                    .unwrap()
                    .push(pedido.lines().next().unwrap_or_default().to_owned());
                conexao.write_all(resposta.as_bytes()).await.unwrap();
            }
        });
        (tv, pedidos)
    }

    #[tokio::test]
    async fn aperta_os_botoes_e_abre_aplicativos() {
        let (tv, pedidos) = tv_de_teste(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n<power-mode>PowerOn</power-mode>",
        )
        .await;
        for acao in [
            r#"{"tipo":"tecla","tecla":"VolumeUp","vezes":2}"#,
            r#"{"tipo":"abrir","app":"12"}"#,
            r#"{"tipo":"tocar","link":"spotify:artist:4gzpq5DPGxSnKTe4SA8HAU"}"#,
        ] {
            tv.executar(&serde_json::from_str(acao).unwrap())
                .await
                .unwrap();
        }
        let mut pedidos = pedidos.lock().unwrap().clone();
        pedidos.retain(|pedido| pedido.starts_with("POST"));
        assert_eq!(
            pedidos,
            [
                "POST /keypress/VolumeUp HTTP/1.1",
                "POST /keypress/VolumeUp HTTP/1.1",
                "POST /launch/12 HTTP/1.1",
                "POST /launch/22297?contentId=spotify%3Aartist%3A4gzpq5DPGxSnKTe4SA8HAU&mediaType=artist HTTP/1.1",
            ]
        );
    }

    #[test]
    fn aceita_os_links_do_spotify_e_so_eles() {
        let ler = |texto: &str| Link::try_from(texto.to_owned());
        let certo = ler("spotify:playlist:5xddIVAtLrZKtt4YGLM1SQ").unwrap();
        assert_eq!(certo.tipo(), "playlist");
        for igual in [
            "https://open.spotify.com/playlist/5xddIVAtLrZKtt4YGLM1SQ",
            " https://open.spotify.com/intl-pt/playlist/5xddIVAtLrZKtt4YGLM1SQ?si=0123456789abcdef ",
        ] {
            assert_eq!(ler(igual).as_ref(), Ok(&certo), "{igual}");
        }
        for errado in [
            "",
            "Coldplay",
            "https://open.spotify.com/user/5xddIVAtLrZKtt4YGLM1SQ",
            "https://open.spotify.com/playlist/curto",
            "https://open.spotify.com/playlist/5xddIVAtLrZKtt4YGLM1S&",
            "https://site.example/playlist/5xddIVAtLrZKtt4YGLM1SQ",
        ] {
            assert!(ler(errado).is_err(), "{errado}");
        }
    }

    #[tokio::test]
    async fn digita_a_pesquisa_no_youtube() {
        for (situacao, antes) in [("PowerOn", None), ("DisplayOff", Some("keypress/PowerOn"))] {
            let resposta = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n<power-mode>{situacao}</power-mode>"
            );
            let (tv, pedidos) = tv_de_teste(resposta.leak()).await;
            let texto = "a é/".to_owned();
            tv.executar(&Acao::Pesquisar { texto }).await.unwrap();
            let esperados: Vec<String> = antes
                .into_iter()
                .chain([
                    "keypress/Home",
                    "launch/837",
                    "keypress/Select",
                    "keypress/Left",
                    "keypress/Up",
                    "keypress/Select",
                    "keypress/Lit_a",
                    "keypress/Lit_%20",
                    "keypress/Lit_e",
                    "keypress/Lit_%2F",
                    "keypress/Enter",
                ])
                .map(|ordem| format!("POST /{ordem} HTTP/1.1"))
                .collect();
            let mut pedidos = pedidos.lock().unwrap().clone();
            pedidos.retain(|pedido| pedido.starts_with("POST"));
            assert_eq!(pedidos, esperados);
        }
    }

    #[tokio::test]
    async fn so_mexe_no_som_quando_precisa() {
        for (situacao, muda, da_para_ouvir) in [
            ("PowerOn", false, true),
            ("PowerOn", true, false),
            ("DisplayOff", false, false),
        ] {
            let resposta = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n<power-mode>{situacao}</power-mode><muted>{muda}</muted>"
            );
            let (tv, pedidos) = tv_de_teste(resposta.leak()).await;
            assert_eq!(tv.da_para_ouvir().await, Ok(da_para_ouvir));
            for pedida in [muda, !muda] {
                tv.deixar_muda(pedida).await.unwrap();
                let pedidos = pedidos.lock().unwrap();
                let apertou = pedidos.iter().any(|p| p.contains("/keypress/VolumeMute "));
                assert_eq!(apertou, pedida != muda);
            }
        }
    }

    #[tokio::test]
    async fn le_a_situacao_e_os_aplicativos() {
        let (tv, _) = tv_de_teste(concat!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n",
            "<device-info><model-name>Sala &amp; TV</model-name><power-mode>PowerOn</power-mode>",
            "<ecp-setting-mode>limited</ecp-setting-mode>",
            "<app id=\"12\" type=\"appl\" version=\"5.1\">Netflix</app>\n<app id=\"837\">You&amp;Tube</app></device-info>",
        ))
        .await;
        assert_eq!(
            tv.situacao().await.unwrap(),
            Situacao {
                modelo: "Sala & TV".into(),
                ligada: true,
                limitada: true
            }
        );
        let nomes: Vec<_> = tv
            .aplicativos()
            .await
            .unwrap()
            .into_iter()
            .map(|app| (app.app, app.nome))
            .collect();
        assert_eq!(
            nomes,
            [
                ("12".into(), "Netflix".into()),
                ("837".into(), "You&Tube".into())
            ]
        );
    }

    #[tokio::test]
    async fn explica_quando_a_tv_recusa_ou_some() {
        let (tv, _) = tv_de_teste("HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await;
        assert_eq!(tv.situacao().await, Err(Erro::Recusou));

        let livre = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        assert_eq!(Tv(livre).situacao().await, Err(Erro::SemResposta));
    }

    #[test]
    fn recusa_acoes_fora_da_lista() {
        let ler = |texto: &str| serde_json::from_str::<Acao>(texto);
        assert!(ler(r#"{"tipo":"tecla","tecla":"VolumeUp","vezes":3}"#).is_ok());
        assert!(ler(r#"{"tipo":"abrir","app":"tvinput.hdmi1"}"#).is_ok());
        assert!(ler(r#"{"tipo":"tecla","tecla":"Lit_a","vezes":1}"#).is_err());
        assert!(ler(r#"{"tipo":"abrir","app":"12?x=/../keypress/Home"}"#).is_err());
        assert!(de_casa(Ipv4Addr::new(192, 168, 0, 9)) && !de_casa(Ipv4Addr::new(8, 8, 8, 8)));
    }
}
