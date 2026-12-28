//! Página e rotas para ensinar, ligar e acompanhar a assistente.
//!
//! O servidor nunca devolve som: quem abrir a página não consegue escutar a casa por ela.

use std::env;
use std::error::Error;
use std::fmt::Display;
use std::mem;
use std::net::{IpAddr, Ipv4Addr};
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::uri::Authority;
use axum::http::{HeaderName, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::atributos::Modelos;
use crate::base::{self, Base};
use crate::dados::{Comando, Config, Grupo, Modelo, Musica, Pasta, Qual, codigo};
use crate::detector::Detector;
use crate::escriba::Escriba;
use crate::escuta::{Aviso, Fim, Gravacao, Painel, Pedido, trancar};
use crate::intencao::{self, Intencao};
use crate::treino::{self, GRAVACOES_DA_PALAVRA, GRAVACOES_POR_COMANDO, Material, Relatorio};
use crate::tv::{self, Acao, App, Link, Tecla, Tv};

const CABECALHO: HeaderName = HeaderName::from_static("x-miniserver-voz");
const MAIOR_RIGOR: f32 = 3.0;
/// Mais do que isso só deixaria o treino lento.
const MAXIMO_DE_SALA: f32 = 240.0;
const MAXIMO_DE_COMANDOS: usize = 40;
const MAXIMO_DE_MUSICAS: usize = 200;
/// Se a TV demorar mais do que isso para dizer se está com som, a pessoa já está falando.
const PARA_CALAR: Duration = Duration::from_secs(1);

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Resposta de erro com uma explicação para a página mostrar.
pub struct Falha(StatusCode, String);

impl Falha {
    fn pedido(motivo: impl Display) -> Self {
        Self(StatusCode::BAD_REQUEST, motivo.to_string())
    }

    fn agora_nao(motivo: impl Display) -> Self {
        Self(StatusCode::CONFLICT, motivo.to_string())
    }

    fn interna(motivo: impl Display) -> Self {
        eprintln!("{motivo}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, motivo.to_string())
    }
}

impl IntoResponse for Falha {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "erro": self.1 }))).into_response()
    }
}

/// O treino em andamento ou o último que rodou.
#[derive(Clone, Default, Serialize)]
struct Treino {
    qual: Option<Qual>,
    rodando: bool,
    etapa: String,
    parte: f32,
    erro: Option<String>,
}

pub struct Central {
    pasta: Pasta,
    /// Onde ficam os modelos prontos e a base de fala comum.
    recursos: PathBuf,
    modelos: Arc<Modelos>,
    config: Mutex<Config>,
    painel: Arc<Mutex<Painel>>,
    treino: Mutex<Treino>,
    relatorios: Mutex<[Option<Relatorio>; 2]>,
    pedidos: Sender<Pedido>,
}

impl Central {
    pub fn nova(
        pasta: Pasta,
        recursos: PathBuf,
        modelos: Arc<Modelos>,
        painel: Arc<Mutex<Painel>>,
        pedidos: Sender<Pedido>,
    ) -> Resultado<Arc<Self>> {
        let config = pasta.config()?;
        let central = Self {
            config: Mutex::new(config),
            relatorios: Mutex::default(),
            treino: Mutex::default(),
            pasta,
            recursos,
            modelos,
            painel,
            pedidos,
        };
        for qual in [Qual::Palavra, Qual::Comandos] {
            match central.pasta.ler_modelo(qual) {
                Ok(Some(modelo)) => central.usar(qual, modelo),
                Ok(None) => {}
                // As gravações continuam valendo: basta treinar de novo.
                Err(erro) => eprintln!("Este treino é de outra versão e não serve mais. {erro}"),
            }
        }
        let config = trancar(&central.config).clone();
        central.ajustar(&config);
        central.pedir(Pedido::Escutar(config.escuta));
        Ok(Arc::new(central))
    }

    fn ajustar(&self, config: &Config) {
        self.pedir(Pedido::Rigor(config.rigor));
        let na_hora = config
            .comandos
            .iter()
            .filter(|comando| comando.acao.tem_pressa())
            .map(|comando| comando.id.clone())
            .collect();
        let livres = config.livres && self.sabe_transcrever();
        self.pedir(Pedido::AceitarLivres(livres.then_some(na_hora)));
    }

    fn modelo_de_fala(&self) -> PathBuf {
        self.recursos.join("fala")
    }

    /// O modelo que escreve a fala é opcional: sem ele, valem só os comandos gravados.
    fn sabe_transcrever(&self) -> bool {
        self.modelo_de_fala().is_dir()
    }

    fn chamar_escriba(&self) -> Result<Escriba, String> {
        if !trancar(&self.config).livres || !self.sabe_transcrever() {
            return Err("os pedidos livres estão desligados".into());
        }
        let programa = env::current_exe().map_err(|erro| erro.to_string())?;
        Escriba::chamar(&programa, &self.modelo_de_fala())
    }

    /// A escuta vive tanto quanto o servidor. Se ela tiver falhado, o painel já mostra o problema.
    fn pedir(&self, pedido: Pedido) {
        let _ = self.pedidos.send(pedido);
    }

    fn usar(&self, qual: Qual, modelo: Modelo) {
        let detector: Option<Arc<Detector>> = Some(Arc::new(modelo.detector));
        self.pedir(match qual {
            Qual::Palavra => Pedido::TrocarAtivacao(detector),
            Qual::Comandos => Pedido::TrocarComandos(detector),
        });
        trancar(&self.relatorios)[qual as usize] = Some(modelo.relatorio);
    }

    /// Muda, salva e conta à escuta.
    fn mudar_config(
        &self,
        mudanca: impl FnOnce(&mut Config) -> Result<(), Falha>,
    ) -> Result<(), Falha> {
        let mut config = trancar(&self.config);
        let mut nova = config.clone();
        mudanca(&mut nova)?;
        self.pasta.salvar_config(&nova).map_err(Falha::interna)?;
        self.ajustar(&nova);
        *config = nova;
        Ok(())
    }

    fn treinar(self: &Arc<Self>, qual: Qual) -> Result<(), Falha> {
        {
            let mut treino = trancar(&self.treino);
            if treino.rodando {
                return Err(Falha::agora_nao("Já há um treino em andamento."));
            }
            let etapa = "Lendo as gravações".into();
            *treino = Treino {
                qual: Some(qual),
                rodando: true,
                etapa,
                ..Treino::default()
            };
        }
        let central = self.clone();
        thread::spawn(move || {
            // Uma falha inesperada não pode deixar o treino marcado como em andamento para sempre.
            let resultado = panic::catch_unwind(AssertUnwindSafe(|| central.aprender(qual)));
            let erro = match resultado {
                Ok(resultado) => resultado.err().map(|erro| erro.to_string()),
                Err(_) => {
                    Some("O treino parou de repente. O motivo está no registro do serviço.".into())
                }
            };
            *trancar(&central.treino) = Treino {
                qual: Some(qual),
                erro,
                ..Treino::default()
            };
        });
        Ok(())
    }

    fn aprender(&self, qual: Qual) -> Resultado<()> {
        let config = trancar(&self.config).clone();
        let palavra = self.pasta.falas(&Grupo::Palavra)?;
        let base = Base::abrir(&self.recursos)?;
        let (sala, enganos) = (
            base::ler(&self.pasta.sala())?,
            base::ler(&self.pasta.enganos())?,
        );
        let material = Material {
            modelos: &self.modelos,
            base: &base,
            sala: &sala,
            enganos: &enganos,
        };
        let avisar = |etapa: &str, parte: f32| {
            let mut treino = trancar(&self.treino);
            treino.etapa = etapa.to_owned();
            treino.parte = parte;
        };
        let (detector, relatorio) = match qual {
            Qual::Palavra => {
                let parecidas = self.pasta.falas(&Grupo::Parecidas)?;
                treino::palavra(&material, &config.palavra, &palavra, &parecidas, &avisar)?
            }
            Qual::Comandos => {
                let mut comandos = Vec::new();
                for Comando { id, .. } in &config.comandos {
                    let falas = self.pasta.falas(&Grupo::Comando(id.clone()))?;
                    // Um comando sem gravações ainda não foi ensinado. Os outros não esperam por ele.
                    if !falas.is_empty() {
                        comandos.push(treino::Comando {
                            id: id.clone(),
                            falas,
                        });
                    }
                }
                treino::comandos(&material, &palavra, &comandos, &avisar)?
            }
        };
        let modelo = Modelo {
            detector,
            relatorio,
        };
        self.pasta.salvar_modelo(qual, &modelo)?;
        self.usar(qual, modelo);
        Ok(())
    }

    /// Fala com a TV. Se o endereço dela mudou, procura de novo antes de desistir.
    async fn na_tv(&self, acao: &Acao) -> Result<(), String> {
        let conhecida = trancar(&self.config).tv;
        if let Some(ip) = conhecida {
            match Tv::em(ip).executar(acao).await {
                Err(tv::Erro::SemResposta) => {}
                resultado => return resultado.map_err(|erro| erro.to_string()),
            }
        }
        let ip = self.procurar_tv().await?;
        if Some(ip) == conhecida {
            return Err(tv::Erro::SemResposta.to_string());
        }
        Tv::em(ip)
            .executar(acao)
            .await
            .map_err(|erro| erro.to_string())
    }

    async fn procurar_tv(&self) -> Result<Ipv4Addr, String> {
        let achada = tv::procurar()
            .await
            .map_err(|erro| format!("não consegui procurar a TV: {erro}"))?;
        let ip = achada.ok_or("nenhuma TV Roku respondeu na rede")?;
        self.mudar_config(|config| {
            config.tv = Some(ip);
            Ok(())
        })
        .map_err(|falha| falha.1)?;
        Ok(ip)
    }
}

/// Atende o que a escuta avisa: prepara a sala para ouvir melhor, entende o pedido e faz.
pub async fn atender(central: Arc<Central>, mut avisos: UnboundedReceiver<Aviso>) {
    let mut escriba = None;
    let mut calada = false;
    while let Some(aviso) = avisos.recv().await {
        let (evento, intencao) = match aviso {
            Aviso::Acordou => {
                escriba = Some(central.chamar_escriba());
                calada = central.calar_tv().await;
                continue;
            }
            Aviso::Nada => {
                escriba = None;
                central.devolver_som(mem::take(&mut calada)).await;
                continue;
            }
            Aviso::Comando { evento, id } => (evento, Ok(Intencao::Comando(id))),
            Aviso::Pedido {
                evento,
                som,
                palpite,
            } => {
                let texto = match escriba.take() {
                    Some(Ok(escriba)) => escriba.escrever(&som).await,
                    Some(Err(motivo)) => Err(motivo),
                    None => Err("a transcrição não estava pronta".into()),
                };
                (evento, central.entender(texto, palpite))
            }
        };
        escriba = None;
        central
            .cumprir(evento, intencao, mem::take(&mut calada))
            .await;
    }
}

impl Central {
    /// Do texto para o pedido. Se o texto não disser nada, vale o comando que a escuta achou que ouviu.
    fn entender(
        &self,
        texto: Result<String, String>,
        palpite: Option<String>,
    ) -> Result<Intencao, String> {
        let config = trancar(&self.config);
        let motivo = match texto {
            Ok(texto) => match intencao::entender(&texto, &config.comandos, &config.musicas) {
                Some(intencao) => return Ok(intencao),
                None if config.mostrar_ouvido => format!("ela não entendeu “{texto}”"),
                None => "ela não entendeu o pedido".into(),
            },
            Err(motivo) => motivo,
        };
        palpite.map(Intencao::Comando).ok_or(motivo)
    }

    /// O pedido em palavras, para mostrar na página, e o que a TV deve fazer.
    fn traduzir(&self, intencao: Intencao) -> (String, Result<Acao, String>) {
        match intencao {
            Intencao::Comando(id) => {
                let config = trancar(&self.config);
                match config.comandos.iter().find(|comando| comando.id == id) {
                    Some(comando) => (format!("“{}”", comando.frase), Ok(comando.acao.clone())),
                    None => (
                        format!("“{id}”"),
                        Err("este comando foi removido; treine de novo".into()),
                    ),
                }
            }
            Intencao::Pesquisar(texto) => (
                format!("pesquisar “{texto}” no YouTube"),
                Ok(Acao::Pesquisar { texto }),
            ),
            Intencao::Tocar(Musica { nome, link }) => {
                (format!("tocar {nome} no Spotify"), Ok(Acao::Tocar { link }))
            }
            Intencao::TocarSemLink(nome) => (
                format!("abrir o Spotify, porque falta o link de “{nome}” na página"),
                Ok(Acao::Abrir {
                    app: App::spotify(),
                }),
            ),
        }
    }

    /// Faz o que foi pedido e conta na página como terminou.
    async fn cumprir(&self, evento: u64, intencao: Result<Intencao, String>, calada: bool) {
        let concluir = |fim, detalhe| trancar(&self.painel).concluir(evento, fim, detalhe);
        let (pedido, acao) = match intencao {
            Ok(intencao) => self.traduzir(intencao),
            Err(motivo) => {
                self.devolver_som(calada).await;
                return concluir(Fim::NaoEntendi, Some(motivo));
            }
        };
        trancar(&self.painel).descrever(evento, pedido);
        let tirar_o_som = matches!(
            acao,
            Ok(Acao::Tecla {
                tecla: Tecla::VolumeMute,
                ..
            })
        );
        // Se a TV já calou para ouvir, "tira o som" é só deixar como está.
        let feito = if calada && tirar_o_som {
            Ok(())
        } else {
            self.devolver_som(calada).await;
            match acao {
                Ok(acao) => self.na_tv(&acao).await,
                Err(motivo) => Err(motivo),
            }
        };
        match feito {
            Ok(()) => concluir(Fim::Feito, None),
            Err(motivo) => concluir(Fim::Falhou, Some(motivo)),
        }
    }

    /// Deixa a TV sem som para a pessoa falar. Devolve se foi preciso.
    async fn calar_tv(&self) -> bool {
        let tv = {
            let config = trancar(&self.config);
            config.tv.filter(|_| config.calar_tv)
        };
        let Some(tv) = tv.map(Tv::em) else {
            return false;
        };
        let atrapalha = matches!(timeout(PARA_CALAR, tv.da_para_ouvir()).await, Ok(Ok(true)));
        if atrapalha {
            // Mesmo sem resposta, o botão pode ter funcionado. Quem devolve o som confere antes.
            let _ = tv.deixar_muda(true).await;
        }
        atrapalha
    }

    async fn devolver_som(&self, calada: bool) {
        let tv = trancar(&self.config).tv;
        if let Some(ip) = tv.filter(|_| calada)
            && let Err(erro) = Tv::em(ip).deixar_muda(false).await
        {
            eprintln!("Não consegui devolver o som da TV: {erro}.");
        }
    }
}

pub fn rotas(central: Arc<Central>) -> Router {
    Router::new()
        .route("/", get(pagina))
        .route("/estado", get(estado))
        .route("/gravar", post(gravar))
        .route("/apagar", post(apagar))
        .route("/sala", post(sala))
        .route("/treinar", post(treinar))
        .route("/escuta", post(escuta))
        .route("/engano", post(engano))
        .route("/ajustes", post(ajustes))
        .route("/comandos", post(criar_comando))
        .route("/comandos/apagar", post(apagar_comando))
        .route("/musicas", post(guardar_musica))
        .route("/musicas/apagar", post(apagar_musica))
        .route("/pedir", post(pedir_por_escrito))
        .route("/tv", get(situacao_da_tv))
        .route("/tv/procurar", post(procurar_tv))
        .route("/tv/testar", post(testar_tv))
        .layer(middleware::from_fn(so_a_propria_pagina))
        .with_state(central)
}

/// Outros sites abertos no navegador de quem está em casa não podem dar ordens à assistente. Eles não conseguem
/// enviar este cabeçalho, e um domínio que aponte para o endereço do celular também é recusado.
async fn so_a_propria_pagina(pedido: Request, proximo: Next) -> Result<Response, Falha> {
    let endereco = pedido
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok()?.parse::<Authority>().ok());
    if !endereco.is_some_and(|endereco| de_confianca(endereco.host())) {
        return Err(Falha(
            StatusCode::FORBIDDEN,
            "Abra a página pelo IP do celular.".into(),
        ));
    }
    if pedido.method() != Method::GET && !pedido.headers().contains_key(CABECALHO) {
        return Err(Falha(
            StatusCode::FORBIDDEN,
            "Este pedido não veio da página.".into(),
        ));
    }
    Ok(proximo.run(pedido).await)
}

fn de_confianca(endereco: &str) -> bool {
    let sem_colchetes = endereco.trim_start_matches('[').trim_end_matches(']');
    sem_colchetes.parse::<IpAddr>().is_ok()
        || !endereco.contains('.')
        || endereco.ends_with(".local")
        || endereco.ends_with(".ts.net")
}

async fn pagina() -> impl IntoResponse {
    const POLITICA: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                            connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
    let cabecalhos = [
        (header::CONTENT_SECURITY_POLICY, POLITICA),
        (header::CACHE_CONTROL, "no-cache"),
    ];
    (cabecalhos, Html(include_str!("pagina.html")))
}

async fn estado(State(central): State<Arc<Central>>) -> Json<Value> {
    let config = trancar(&central.config).clone();
    let [palavra, comandos] = trancar(&central.relatorios).clone();
    let falta = |qual, relatorio: &Option<Relatorio>| {
        relatorio.is_none() || central.pasta.falta_treinar(qual, &config)
    };
    Json(json!({
        "painel": *trancar(&central.painel),
        "treino": *trancar(&central.treino),
        "gravacoes": {
            "palavra": central.pasta.gravacoes(&Grupo::Palavra),
            "parecidas": central.pasta.gravacoes(&Grupo::Parecidas),
            "comandos": central.pasta.por_comando(&config),
        },
        "minutosDeSala": central.pasta.minutos_de_sala(),
        "modelos": {
            "palavra": { "faltaTreinar": falta(Qual::Palavra, &palavra), "relatorio": palavra },
            "comandos": { "faltaTreinar": falta(Qual::Comandos, &comandos), "relatorio": comandos },
        },
        "sabeTranscrever": central.sabe_transcrever(),
        "minimos": { "palavra": GRAVACOES_DA_PALAVRA, "comando": GRAVACOES_POR_COMANDO },
        "config": config,
    }))
}

#[derive(Deserialize)]
struct PedidoDeGravacao {
    grupo: String,
}

async fn gravar(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeGravacao>,
) -> Result<Json<Gravacao>, Falha> {
    let grupo = central.grupo(&pedido.grupo)?;
    let (resposta, espera) = oneshot::channel();
    central.pedir(Pedido::Gravar { grupo, resposta });
    let gravacao = espera
        .await
        .map_err(|_| Falha::interna("A escuta parou de funcionar. Reinicie o serviço."))?;
    gravacao.map(Json).map_err(Falha::agora_nao)
}

impl Central {
    fn grupo(&self, nome: &str) -> Result<Grupo, Falha> {
        let grupo: Grupo = nome.parse().map_err(Falha::pedido)?;
        match &grupo {
            Grupo::Comando(id)
                if !trancar(&self.config)
                    .comandos
                    .iter()
                    .any(|comando| comando.id == *id) =>
            {
                Err(Falha::pedido("Este comando não existe mais."))
            }
            _ => Ok(grupo),
        }
    }
}

#[derive(Deserialize)]
struct PedidoDeApagar {
    grupo: String,
    /// Sem número, apaga o grupo inteiro.
    numero: Option<u32>,
}

async fn apagar(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeApagar>,
) -> Result<(), Falha> {
    if pedido.grupo == "sala" {
        return central.pasta.apagar_sala().map_err(Falha::interna);
    }
    let grupo = central.grupo(&pedido.grupo)?;
    match pedido.numero {
        Some(numero) => central.pasta.apagar_gravacao(&grupo, numero),
        None => central.pasta.apagar_grupo(&grupo),
    }
    .map_err(Falha::pedido)
}

#[derive(Deserialize)]
struct PedidoDeSala {
    minutos: usize,
}

async fn sala(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeSala>,
) -> Result<(), Falha> {
    if central.pasta.minutos_de_sala() + pedido.minutos as f32 > MAXIMO_DE_SALA {
        return Err(Falha::agora_nao(
            "Ela já ouviu bastante. Para recomeçar, apague o que ela aprendeu da sala.",
        ));
    }
    central.pedir(Pedido::OuvirSala {
        minutos: pedido.minutos,
    });
    Ok(())
}

#[derive(Deserialize)]
struct PedidoDeTreino {
    qual: Qual,
}

async fn treinar(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeTreino>,
) -> Result<(), Falha> {
    central.treinar(pedido.qual)
}

#[derive(Deserialize)]
struct PedidoDeEscuta {
    ligada: bool,
}

async fn escuta(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeEscuta>,
) -> Result<(), Falha> {
    if pedido.ligada && trancar(&central.relatorios)[Qual::Palavra as usize].is_none() {
        return Err(Falha::agora_nao(
            "Treine a palavra de ativação antes de ligar a escuta.",
        ));
    }
    central.mudar_config(|config| {
        config.escuta = pedido.ligada;
        Ok(())
    })?;
    central.pedir(Pedido::Escutar(pedido.ligada));
    Ok(())
}

#[derive(Deserialize)]
struct PedidoDeEngano {
    evento: u64,
}

async fn engano(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeEngano>,
) -> Result<(), Falha> {
    let (resposta, espera) = oneshot::channel();
    central.pedir(Pedido::Desmentir {
        evento: pedido.evento,
        resposta,
    });
    match espera.await {
        Ok(true) => Ok(()),
        _ => Err(Falha::agora_nao("Esta ativação já saiu da memória.")),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PedidoDeAjustes {
    palavra: Option<String>,
    rigor: Option<f32>,
    tv: Option<Ipv4Addr>,
    livres: Option<bool>,
    calar_tv: Option<bool>,
    mostrar_ouvido: Option<bool>,
}

async fn ajustes(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeAjustes>,
) -> Result<(), Falha> {
    central.mudar_config(|config| {
        if let Some(palavra) = pedido.palavra {
            config.palavra = texto_curto(&palavra)?;
        }
        if let Some(rigor) = pedido.rigor.filter(|rigor| rigor.is_finite()) {
            config.rigor = rigor.clamp(-MAIOR_RIGOR, MAIOR_RIGOR);
        }
        if let Some(ip) = pedido.tv {
            if !tv::de_casa(ip) {
                return Err(Falha::pedido("A TV precisa estar na rede de casa."));
            }
            config.tv = Some(ip);
        }
        for (ajuste, novo) in [
            (&mut config.livres, pedido.livres),
            (&mut config.calar_tv, pedido.calar_tv),
            (&mut config.mostrar_ouvido, pedido.mostrar_ouvido),
        ] {
            *ajuste = novo.unwrap_or(*ajuste);
        }
        Ok(())
    })
}

fn texto_curto(texto: &str) -> Result<String, Falha> {
    let texto = texto.trim();
    if codigo(texto).is_empty() || texto.chars().count() > 40 || texto.chars().any(char::is_control)
    {
        return Err(Falha::pedido("Use de 1 a 40 letras ou números."));
    }
    Ok(texto.to_owned())
}

#[derive(Deserialize)]
struct PedidoDeComando {
    frase: String,
    acao: Acao,
}

async fn criar_comando(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeComando>,
) -> Result<Json<Comando>, Falha> {
    let frase = texto_curto(&pedido.frase)?;
    let comando = Comando {
        id: codigo(&frase),
        frase,
        acao: pedido.acao,
    };
    central.mudar_config(|config| {
        if config.comandos.iter().any(|outro| outro.id == comando.id) {
            return Err(Falha::agora_nao("Já existe um comando com esta frase."));
        }
        if config.comandos.len() == MAXIMO_DE_COMANDOS {
            return Err(Falha::agora_nao(format!(
                "O máximo é {MAXIMO_DE_COMANDOS} comandos."
            )));
        }
        config.comandos.push(comando.clone());
        Ok(())
    })?;
    Ok(Json(comando))
}

#[derive(Deserialize)]
struct PedidoDeApagarComando {
    id: String,
}

async fn apagar_comando(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeApagarComando>,
) -> Result<(), Falha> {
    let grupo = central.grupo(&format!("comandos/{}", pedido.id))?;
    central.pasta.apagar_grupo(&grupo).map_err(Falha::interna)?;
    central.mudar_config(|config| {
        config.comandos.retain(|comando| comando.id != pedido.id);
        Ok(())
    })?;
    Ok(())
}

#[derive(Deserialize)]
struct PedidoDeMusica {
    nome: String,
    link: String,
}

async fn guardar_musica(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeMusica>,
) -> Result<(), Falha> {
    let musica = Musica {
        nome: texto_curto(&pedido.nome)?,
        link: Link::try_from(pedido.link).map_err(Falha::pedido)?,
    };
    central.mudar_config(|config| {
        if config
            .musicas
            .iter()
            .any(|outra| codigo(&outra.nome) == codigo(&musica.nome))
        {
            return Err(Falha::agora_nao("Já existe um link com este nome."));
        }
        if config.musicas.len() == MAXIMO_DE_MUSICAS {
            return Err(Falha::agora_nao(format!(
                "O máximo é {MAXIMO_DE_MUSICAS} links."
            )));
        }
        config.musicas.push(musica);
        Ok(())
    })
}

#[derive(Deserialize)]
struct PedidoDeApagarMusica {
    nome: String,
}

async fn apagar_musica(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeApagarMusica>,
) -> Result<(), Falha> {
    central.mudar_config(|config| {
        config.musicas.retain(|musica| musica.nome != pedido.nome);
        Ok(())
    })
}

#[derive(Deserialize)]
struct PedidoPorEscrito {
    texto: String,
    /// Se for falso, só mostra o que entendeu.
    fazer: bool,
}

async fn pedir_por_escrito(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoPorEscrito>,
) -> Result<Json<Value>, Falha> {
    let intencao = central
        .entender(Ok(pedido.texto), None)
        .map_err(Falha::pedido)?;
    let (descricao, acao) = central.traduzir(intencao);
    let acao = acao.map_err(Falha::agora_nao)?;
    if pedido.fazer {
        central.na_tv(&acao).await.map_err(Falha::agora_nao)?;
    }
    Ok(Json(json!({ "pedido": descricao })))
}

async fn situacao_da_tv(State(central): State<Arc<Central>>) -> Json<Value> {
    let Some(ip) = trancar(&central.config).tv else {
        return Json(json!({ "ip": null }));
    };
    let tv = Tv::em(ip);
    match tv.situacao().await {
        Ok(situacao) => {
            // No modo limitado, a TV não conta quais aplicativos tem.
            let aplicativos = tv.aplicativos().await.unwrap_or_default();
            Json(json!({ "ip": ip, "situacao": situacao, "aplicativos": aplicativos }))
        }
        Err(erro) => Json(json!({ "ip": ip, "erro": erro.to_string() })),
    }
}

async fn procurar_tv(State(central): State<Arc<Central>>) -> Result<Json<Value>, Falha> {
    let ip = central.procurar_tv().await.map_err(Falha::agora_nao)?;
    Ok(Json(json!({ "ip": ip })))
}

#[derive(Deserialize)]
struct PedidoDeTeste {
    acao: Acao,
}

async fn testar_tv(
    State(central): State<Arc<Central>>,
    Json(pedido): Json<PedidoDeTeste>,
) -> Result<(), Falha> {
    central.na_tv(&pedido.acao).await.map_err(Falha::agora_nao)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::HashSet;
    use std::fs;
    use std::sync::mpsc::{self, Receiver};
    use std::time::Duration;

    use axum::body::Body;
    use http_body_util::BodyExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc::unbounded_channel;
    use tokio::time::sleep;
    use tower::ServiceExt;

    use crate::apoio::{self, PastaTemporaria};

    struct Bancada {
        central: Arc<Central>,
        pedidos: Receiver<Pedido>,
        _temporaria: PastaTemporaria,
    }

    fn montar() -> Option<Bancada> {
        let modelos = apoio::modelos()?;
        let temporaria = PastaTemporaria::nova();
        let pasta = Pasta::abrir(temporaria.0.join("dados")).unwrap();
        let (pedir, pedidos) = mpsc::channel();
        let central =
            Central::nova(pasta, temporaria.0.clone(), modelos, Arc::default(), pedir).unwrap();
        Some(Bancada {
            central,
            pedidos,
            _temporaria: temporaria,
        })
    }

    impl Bancada {
        async fn enviar(&self, pedido: Request) -> (StatusCode, Value) {
            let resposta = rotas(self.central.clone()).oneshot(pedido).await.unwrap();
            let codigo = resposta.status();
            let corpo = resposta.into_body().collect().await.unwrap().to_bytes();
            (
                codigo,
                serde_json::from_slice(&corpo).unwrap_or(Value::Null),
            )
        }

        async fn postar(&self, caminho: &str, dados: Value) -> (StatusCode, Value) {
            let pedido = Request::post(caminho)
                .header(header::HOST, "192.0.2.10:1234")
                .header(header::CONTENT_TYPE, "application/json")
                .header(CABECALHO, "1");
            self.enviar(pedido.body(Body::from(dados.to_string())).unwrap())
                .await
        }

        async fn estado(&self) -> Value {
            let pedido = Request::get("/estado").header(header::HOST, "mini.local:1234");
            self.enviar(pedido.body(Body::empty()).unwrap()).await.1
        }
    }

    #[tokio::test]
    async fn so_atende_a_propria_pagina() {
        let Some(bancada) = montar() else { return };
        for (endereco, esperado) in [
            ("192.0.2.10:1234", StatusCode::OK),
            ("[fd00::1]:1234", StatusCode::OK),
            ("mini", StatusCode::OK),
            ("mini.exemplo.ts.net:1234", StatusCode::OK),
            ("site.example", StatusCode::FORBIDDEN),
            ("192.0.2.10.site.example", StatusCode::FORBIDDEN),
        ] {
            let pedido = Request::get("/")
                .header(header::HOST, endereco)
                .body(Body::empty())
                .unwrap();
            assert_eq!(bancada.enviar(pedido).await.0, esperado, "{endereco}");
        }
        assert_eq!(
            bancada
                .enviar(Request::get("/").body(Body::empty()).unwrap())
                .await
                .0,
            StatusCode::FORBIDDEN
        );

        let sem_cabecalho = Request::post("/sala")
            .header(header::HOST, "192.0.2.10")
            .body(Body::from(r#"{"minutos":1}"#));
        assert_eq!(
            bancada.enviar(sem_cabecalho.unwrap()).await.0,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn cria_ensina_e_apaga_um_comando() {
        let Some(bancada) = montar() else { return };
        let comando = json!({ "frase": " Aumenta o volume ", "acao": { "tipo": "tecla", "tecla": "VolumeUp", "vezes": 3 } });
        let (codigo, criado) = bancada.postar("/comandos", comando.clone()).await;
        assert_eq!(
            (codigo, &criado["id"], &criado["frase"]),
            (
                StatusCode::OK,
                &json!("aumenta-o-volume"),
                &json!("Aumenta o volume")
            )
        );
        assert_eq!(
            bancada.postar("/comandos", comando).await.0,
            StatusCode::CONFLICT
        );

        assert_eq!(
            bancada
                .postar("/gravar", json!({ "grupo": "comandos/outro" }))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            bancada
                .postar("/gravar", json!({ "grupo": "../dados" }))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        let gravar = bancada.postar("/gravar", json!({ "grupo": "comandos/aumenta-o-volume" }));
        let responder = async {
            sleep(Duration::from_millis(20)).await;
            let gravacao = bancada.pedidos.try_iter().find_map(|pedido| match pedido {
                Pedido::Gravar { grupo, resposta } => Some((grupo, resposta)),
                _ => None,
            });
            let (grupo, resposta) = gravacao.unwrap();
            let numero = bancada
                .central
                .pasta
                .salvar_gravacao(&grupo, &[0.0; 100])
                .unwrap();
            resposta
                .send(Ok(Gravacao {
                    numero,
                    volume: -30.0,
                }))
                .unwrap();
        };
        assert_eq!(
            tokio::join!(gravar, responder).0,
            (StatusCode::OK, json!({ "numero": 1, "volume": -30.0 }))
        );
        let estado = bancada.estado().await;
        assert_eq!(
            estado["gravacoes"]["comandos"],
            json!({ "aumenta-o-volume": [1] })
        );
        assert_eq!(
            estado["modelos"]["comandos"],
            json!({ "relatorio": null, "faltaTreinar": true })
        );

        assert_eq!(
            bancada
                .postar("/comandos/apagar", json!({ "id": "aumenta-o-volume" }))
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(bancada.estado().await["config"]["comandos"], json!([]));
        assert!(
            bancada
                .central
                .pasta
                .gravacoes(&Grupo::Comando("aumenta-o-volume".into()))
                .is_empty()
        );
    }

    #[tokio::test]
    async fn so_liga_a_escuta_depois_do_treino() {
        let (Some(bancada), Some(treinados)) = (montar(), apoio::treinados()) else {
            return;
        };
        let ligar = json!({ "ligada": true });
        assert_eq!(
            bancada.postar("/escuta", ligar.clone()).await.0,
            StatusCode::CONFLICT
        );

        let (detector, relatorio) = &treinados.palavra;
        let modelo = Modelo {
            detector: (**detector).clone(),
            relatorio: relatorio.clone(),
        };
        bancada
            .central
            .pasta
            .salvar_modelo(Qual::Palavra, &modelo)
            .unwrap();
        bancada.central.usar(
            Qual::Palavra,
            bancada
                .central
                .pasta
                .ler_modelo(Qual::Palavra)
                .unwrap()
                .unwrap(),
        );
        assert_eq!(bancada.postar("/escuta", ligar).await.0, StatusCode::OK);

        assert!(bancada.central.pasta.config().unwrap().escuta);
        assert!(
            bancada
                .pedidos
                .try_iter()
                .any(|pedido| matches!(pedido, Pedido::Escutar(true)))
        );
        assert_eq!(
            bancada.estado().await["modelos"]["palavra"]["relatorio"]["gravacoes"],
            8
        );
    }

    #[tokio::test]
    async fn um_treino_de_outra_versao_pede_outro_em_vez_de_impedir_o_inicio() {
        let Some(bancada) = montar() else { return };
        let dados = bancada._temporaria.0.join("dados");
        std::fs::write(dados.join("modelo-palavra.json"), r#"{"detector":{}}"#).unwrap();
        let (pedir, _pedidos) = mpsc::channel();
        let central = Central::nova(
            bancada.central.pasta.clone(),
            dados,
            bancada.central.modelos.clone(),
            Arc::default(),
            pedir,
        );
        let bancada = Bancada {
            central: central.unwrap(),
            ..bancada
        };
        assert_eq!(
            bancada.estado().await["modelos"]["palavra"],
            json!({ "relatorio": null, "faltaTreinar": true })
        );
    }

    #[tokio::test]
    async fn conta_por_que_o_treino_falhou() {
        let Some(bancada) = montar() else { return };
        assert_eq!(
            bancada
                .postar("/treinar", json!({ "qual": "palavra" }))
                .await
                .0,
            StatusCode::OK
        );
        let treino = timeout(Duration::from_secs(10), async {
            loop {
                let treino = bancada.estado().await["treino"].clone();
                if treino["rodando"] == false {
                    return treino;
                }
                sleep(Duration::from_millis(5)).await;
            }
        });
        let treino = treino.await.unwrap();
        assert_eq!(treino["qual"], "palavra");
        assert!(
            treino["erro"]
                .as_str()
                .is_some_and(|erro| erro.contains("base-2.bin")),
            "{treino}"
        );
    }

    /// Uma TV de mentira, que toca com som e sabe quando fica muda. Devolve o que pediram a ela, na ordem.
    async fn tv_com_som(ip: Ipv4Addr) -> Arc<Mutex<Vec<String>>> {
        let rede = TcpListener::bind((ip, tv::PORTA)).await.unwrap();
        let pedidos = Arc::new(Mutex::new(Vec::new()));
        let anotados = pedidos.clone();
        tokio::spawn(async move {
            let mut muda = false;
            while let Ok((mut conexao, _)) = rede.accept().await {
                let mut dados = [0; 2048];
                let tamanho = conexao.read(&mut dados).await.unwrap();
                let pedido = String::from_utf8_lossy(&dados[..tamanho]).into_owned();
                if let Some(botao) = pedido.strip_prefix("POST /") {
                    let botao = botao.split(' ').next().unwrap().to_owned();
                    muda ^= botao == "keypress/VolumeMute";
                    trancar(&anotados).push(botao);
                }
                let resposta = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n<power-mode>PowerOn</power-mode><muted>{muda}</muted>"
                );
                conexao.write_all(resposta.as_bytes()).await.unwrap();
            }
        });
        pedidos
    }

    #[tokio::test]
    async fn cala_a_tv_para_ouvir_e_devolve_o_som_antes_de_atender() {
        let Some(bancada) = montar() else { return };
        let ip = Ipv4Addr::new(127, 0, 0, 81);
        let pedidos = tv_com_som(ip).await;
        let comando = |frase: &str, acao| Comando {
            id: codigo(frase),
            frase: frase.into(),
            acao,
        };
        let tecla = |tecla| Acao::Tecla { tecla, vezes: 1 };
        bancada
            .central
            .mudar_config(|config| {
                config.tv = Some(ip);
                config.comandos = vec![
                    comando("tira o som", tecla(Tecla::VolumeMute)),
                    comando("volta", tecla(Tecla::Back)),
                ];
                Ok(())
            })
            .ok()
            .unwrap();
        let (avisar, avisos) = unbounded_channel();
        tokio::spawn(atender(bancada.central.clone(), avisos));

        let gravado = |id: &str| Aviso::Comando {
            evento: 1,
            id: id.into(),
        };
        // Sem o modelo de fala, o que resta de um pedido livre é o comando que a escuta achou que ouviu.
        let livre = |palpite: Option<&str>| Aviso::Pedido {
            evento: 1,
            som: Vec::new(),
            palpite: palpite.map(str::to_owned),
        };
        let mudo = "keypress/VolumeMute";
        let voltar = "keypress/Back";
        for (fim, esperados) in [
            (gravado("volta"), vec![mudo, mudo, voltar]),
            (livre(Some("volta")), vec![mudo, mudo, voltar]),
            (livre(None), vec![mudo, mudo]),
            (Aviso::Nada, vec![mudo, mudo]),
            // A TV já calou para ouvir. Apertar de novo devolveria o som.
            (gravado("tira-o-som"), vec![mudo]),
            // Agora ela já estava sem som, então não há o que tirar nem devolver.
            (gravado("volta"), vec![voltar]),
        ] {
            trancar(&pedidos).clear();
            avisar.send(Aviso::Acordou).unwrap();
            avisar.send(fim).unwrap();
            let chegou = timeout(Duration::from_secs(10), async {
                while trancar(&pedidos).len() < esperados.len() {
                    sleep(Duration::from_millis(5)).await;
                }
                sleep(Duration::from_millis(100)).await;
            });
            chegou.await.unwrap();
            assert_eq!(*trancar(&pedidos), esperados);
        }
    }

    #[tokio::test]
    async fn conta_a_escuta_quais_comandos_valem_na_hora() {
        let Some(bancada) = montar() else { return };
        let combinado = || {
            let avisos = bancada
                .pedidos
                .try_iter()
                .filter_map(|pedido| match pedido {
                    Pedido::AceitarLivres(livres) => Some(livres),
                    _ => None,
                });
            avisos.last().expect("a escuta deveria saber")
        };
        // Sem o modelo que escreve a fala, todos valem na hora.
        assert_eq!(combinado(), None);

        fs::create_dir(bancada.central.modelo_de_fala()).unwrap();
        for (frase, acao) in [
            ("abre o YouTube", json!({ "tipo": "abrir", "app": "837" })),
            (
                "aumenta o volume",
                json!({ "tipo": "tecla", "tecla": "VolumeUp", "vezes": 3 }),
            ),
            (
                "desliga a TV",
                json!({ "tipo": "tecla", "tecla": "PowerOff", "vezes": 1 }),
            ),
        ] {
            let comando = json!({ "frase": frase, "acao": acao });
            assert_eq!(bancada.postar("/comandos", comando).await.0, StatusCode::OK);
        }
        let com_pressa = HashSet::from(["aumenta-o-volume".to_owned()]);
        assert_eq!(combinado(), Some(com_pressa));

        let desligar = json!({ "livres": false });
        assert_eq!(bancada.postar("/ajustes", desligar).await.0, StatusCode::OK);
        assert_eq!(combinado(), None);
    }

    #[tokio::test]
    async fn entende_o_texto_e_so_mostra_o_que_ouviu_se_deixarem() {
        let Some(bancada) = montar() else { return };
        let entender = |texto: Result<&str, &str>, palpite: Option<&str>| {
            bancada.central.entender(
                texto.map(str::to_owned).map_err(str::to_owned),
                palpite.map(str::to_owned),
            )
        };
        assert_eq!(
            entender(Ok("Pesquisa gatos no YouTube."), Some("volta")),
            Ok(Intencao::Pesquisar("gatos".into()))
        );
        let volta = Ok(Intencao::Comando("volta".into()));
        assert_eq!(entender(Ok("conversa da sala"), Some("volta")), volta);
        assert_eq!(entender(Err("sem memória"), Some("volta")), volta);
        assert_eq!(
            entender(Err("sem memória"), None),
            Err("sem memória".into())
        );

        let motivo = entender(Ok("conversa da sala"), None).unwrap_err();
        assert!(!motivo.contains("conversa"), "{motivo}");
        let ajuste = json!({ "mostrarOuvido": true });
        assert_eq!(bancada.postar("/ajustes", ajuste).await.0, StatusCode::OK);
        let motivo = entender(Ok("conversa da sala"), None).unwrap_err();
        assert!(motivo.contains("conversa da sala"), "{motivo}");
    }

    #[tokio::test]
    async fn guarda_links_do_spotify_e_toca_pelo_nome() {
        let Some(bancada) = montar() else { return };
        let ip = Ipv4Addr::new(127, 0, 0, 82);
        let pedidos = tv_com_som(ip).await;
        let usar_tv = bancada.central.mudar_config(|config| {
            config.tv = Some(ip);
            Ok(())
        });
        usar_tv.ok().unwrap();

        let link = "https://open.spotify.com/artist/4gzpq5DPGxSnKTe4SA8HAU?si=1";
        let guardar = |nome: &str, link: &str| json!({ "nome": nome, "link": link });
        for (dados, esperado) in [
            (guardar("Coldplay", link), StatusCode::OK),
            (guardar("COLDPLAY", link), StatusCode::CONFLICT),
            (
                guardar("Outro", "https://site.example"),
                StatusCode::BAD_REQUEST,
            ),
            (guardar(" ", link), StatusCode::BAD_REQUEST),
        ] {
            assert_eq!(bancada.postar("/musicas", dados).await.0, esperado);
        }

        let pedir = |fazer| json!({ "texto": "toca codeplay no Spotify", "fazer": fazer });
        let entendido = (
            StatusCode::OK,
            json!({ "pedido": "tocar Coldplay no Spotify" }),
        );
        assert_eq!(bancada.postar("/pedir", pedir(false)).await, entendido);
        assert!(trancar(&pedidos).is_empty());
        assert_eq!(bancada.postar("/pedir", pedir(true)).await, entendido);
        assert_eq!(
            *trancar(&pedidos),
            ["launch/22297?contentId=spotify%3Aartist%3A4gzpq5DPGxSnKTe4SA8HAU&mediaType=artist"]
        );

        let apagar = json!({ "nome": "Coldplay" });
        assert_eq!(
            bancada.postar("/musicas/apagar", apagar).await.0,
            StatusCode::OK
        );
        let (_, resposta) = bancada.postar("/pedir", pedir(false)).await;
        assert_eq!(
            resposta["pedido"],
            "abrir o Spotify, porque falta o link de “codeplay” na página"
        );
    }

    #[tokio::test]
    async fn recusa_ajustes_sem_sentido() {
        let Some(bancada) = montar() else { return };
        for errado in [
            json!({ "palavra": "  !! " }),
            json!({ "tv": "8.8.8.8" }),
            json!({ "palavra": "a".repeat(41) }),
        ] {
            assert_eq!(
                bancada.postar("/ajustes", errado.clone()).await.0,
                StatusCode::BAD_REQUEST,
                "{errado}"
            );
        }
        assert_eq!(
            bancada
                .postar(
                    "/ajustes",
                    json!({ "palavra": "Jarbas", "rigor": 99, "tv": "10.0.0.9" })
                )
                .await
                .0,
            StatusCode::OK
        );
        let config = bancada.central.pasta.config().unwrap();
        assert_eq!(
            (config.palavra.as_str(), config.rigor, config.tv),
            ("Jarbas", MAIOR_RIGOR, Some(Ipv4Addr::new(10, 0, 0, 9)))
        );
    }
}
