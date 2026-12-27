//! O processo que escreve um pedido falado. Ele nasce quando a assistente acorda e some assim que entrega o texto, e com
//! ele vai embora a memória que o modelo ocupou.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::time::timeout;

/// Com este argumento e a pasta do modelo, o programa escreve um pedido em vez de servir a página.
pub const TAREFA: &str = "escrever";
/// Memória livre para abrir o modelo sem apertar o resto do servidor, em kB. Ele usa menos da metade disso.
const MEMORIA_LIVRE: u64 = 500_000;
/// Mais núcleos quase não ajudam, e os outros ficam para o servidor.
const NUCLEOS: &str = "2";
/// Um pedido leva perto de 1 s. Passando muito disso, algo deu errado.
const LIMITE: Duration = Duration::from_secs(12);

pub struct Escriba(Child);

impl Escriba {
    /// Já começa a abrir o modelo, para ele estar pronto quando a pessoa terminar de falar.
    pub fn chamar(programa: &Path, modelo: &Path) -> Result<Self, String> {
        if memoria_livre().is_some_and(|livre| livre < MEMORIA_LIVRE) {
            return Err("a memória do celular está quase cheia".into());
        }
        Command::new(programa)
            .arg(TAREFA)
            .arg(modelo)
            .env("RTEN_NUM_THREADS", NUCLEOS)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map(Self)
            .map_err(|erro| format!("não consegui abrir a transcrição: {erro}"))
    }

    /// Entrega o som, em amostras de 16 bits, e espera o texto.
    pub async fn escrever(mut self, som: &[u8]) -> Result<String, String> {
        let conversa = async {
            let mut entrada = self.0.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
            entrada.write_all(som).await?;
            drop(entrada);
            let mut saida = self.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
            let mut texto = String::new();
            saida.read_to_string(&mut texto).await?;
            if self.0.wait().await?.success() {
                Ok(texto.trim().to_owned())
            } else {
                Err(io::Error::other("o processo parou no meio"))
            }
        };
        match timeout(LIMITE, conversa).await {
            Ok(texto) => texto.map_err(|erro| format!("não consegui transcrever: {erro}")),
            Err(_) => Err("a transcrição demorou demais".into()),
        }
    }
}

/// Em kB. Fora do Linux, não dá para saber.
fn memoria_livre() -> Option<u64> {
    let memoria = fs::read_to_string("/proc/meminfo").ok()?;
    let livre = memoria
        .lines()
        .find_map(|linha| linha.strip_prefix("MemAvailable:"))?;
    livre.trim().split(' ').next()?.parse().ok()
}

/// Se faltar memória, o Android deve fechar este processo antes de qualquer outro.
pub fn sair_primeiro() {
    // Fora do Linux, este arquivo não existe, e não há o que ajustar.
    let _ = fs::write("/proc/self/oom_score_adj", "1000");
}
