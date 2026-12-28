//! API de saúde do mini server: bateria, temperatura e memória do celular em `GET /saude`.

mod bateria;
mod memoria;
mod saude;

use std::error::Error;
use std::net::Ipv4Addr;

use tokio::net::TcpListener;

// Uma thread só dá conta de consultas esporádicas e gasta menos memória.
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    // Quem escolhe a porta é a configuração do celular, e o watchdog a passa para cá.
    let porta: u16 = std::env::var("PORT")
        .map_err(|_| "defina a porta em PORT")?
        .parse()?;
    let ouvinte = TcpListener::bind((Ipv4Addr::UNSPECIFIED, porta)).await?;
    println!("{} API de saúde na porta {porta}", saude::agora());

    axum::serve(ouvinte, saude::rotas(saude::Sensores::default())).await?;
    Ok(())
}
