//! Serviço da assistente de voz: escuta o microfone, comanda a TV e mostra a página.

use std::error::Error;
use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use miniserver_voz::atributos::Modelos;
use miniserver_voz::base::Base;
use miniserver_voz::dados::Pasta;
use miniserver_voz::escriba;
use miniserver_voz::escuta::{Estado, Microfone, Motor, Painel};
use miniserver_voz::servidor::{self, Central};
use miniserver_voz::som;
use miniserver_voz::transcricao::Transcritor;
use tokio::net::TcpListener;
use tokio::sync::{mpsc::unbounded_channel, oneshot};

const TERMUX: &str = "/data/data/com.termux/files/home";

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

fn main() -> Resultado<()> {
    // `modelos` e `dados` ficam ao lado do programa.
    let pasta = match std::env::var_os("VOZ_PASTA") {
        Some(pasta) => PathBuf::from(pasta),
        None => std::env::current_exe()?
            .parent()
            .ok_or("o programa não está em uma pasta")?
            .to_owned(),
    };
    let recursos = pasta.join("modelos");

    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    match argumentos.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => servir(pasta.join("dados"), recursos),
        ["base", gravacoes] => Base::criar(
            Path::new(gravacoes),
            &recursos,
            &Arc::new(Modelos::abrir(&recursos)?),
        ),
        [escriba::TAREFA, modelo] => escrever(Path::new(modelo)),
        _ => Err(
            "uso: miniserver-voz [base <pasta com gravações em WAV> | escrever <pasta do modelo>]"
                .into(),
        ),
    }
}

/// Recebe o som pela entrada e escreve na saída o que foi falado.
fn escrever(modelo: &Path) -> Resultado<()> {
    escriba::sair_primeiro();
    let transcritor = Transcritor::abrir(modelo)?;
    let mut pedido = Vec::new();
    io::stdin().read_to_end(&mut pedido)?;
    println!("{}", transcritor.escrever(&som::de_bytes(&pedido))?);
    Ok(())
}

// Uma thread só dá conta da página. A escuta tem a dela, e o treino usa outras enquanto dura.
#[tokio::main(flavor = "current_thread")]
async fn servir(dados: PathBuf, recursos: PathBuf) -> Resultado<()> {
    let pasta = Pasta::abrir(dados)?;
    let modelos = Arc::new(Modelos::abrir(&recursos)?);
    // Quem escolhe a porta é a configuração do celular, e o watchdog a passa para cá.
    let porta: u16 = std::env::var("PORT")
        .map_err(|_| "defina a porta em PORT")?
        .parse()?;
    let microfone =
        std::env::var("MICROFONE").unwrap_or_else(|_| format!("{TERMUX}/bin/microfone"));
    let ouvinte = TcpListener::bind((Ipv4Addr::UNSPECIFIED, porta)).await?;

    let painel = Arc::new(Mutex::new(Painel::default()));
    let (pedir, pedidos) = mpsc::channel();
    let (avisar, avisos) = unbounded_channel();
    let central = Central::nova(
        pasta.clone(),
        recursos,
        modelos.clone(),
        painel.clone(),
        pedir,
    )?;
    let motor = Motor {
        abrir: move || Microfone::abrir(&microfone),
        pedidos,
        painel,
        pasta,
        modelos,
        avisos: avisar,
        aviso_de_bloqueio: Some(PathBuf::from(TERMUX).join(".microfone-bloqueado")),
        estado: Estado::default(),
    };
    let (viva, fim_da_escuta) = oneshot::channel::<()>();
    thread::Builder::new()
        .name("escuta".into())
        .spawn(move || {
            let _viva = viva;
            motor.rodar();
        })?;
    tokio::spawn(servidor::atender(central.clone(), avisos));

    println!("Assistente de voz na porta {porta}");
    // Sem a escuta, o serviço não tem função: ao sair, o watchdog o sobe de novo.
    tokio::select! {
        resultado = axum::serve(ouvinte, servidor::rotas(central)) => Ok(resultado?),
        _ = fim_da_escuta => Err("a escuta parou".into()),
    }
}
