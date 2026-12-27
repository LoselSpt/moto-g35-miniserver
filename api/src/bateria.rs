//! Lê a bateria pelo Termux:API, porque sem root o Android não libera `/sys/class/power_supply`.

use std::error::Error;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bateria {
    percentual: u8,
    temperatura_celsius: f64,
    estado: String,
    na_tomada: bool,
}

/// Campos usados da resposta do `termux-battery-status`.
#[derive(Deserialize)]
struct Resposta {
    percentage: u8,
    temperature: f64,
    status: String,
    plugged: String,
}

impl From<Resposta> for Bateria {
    fn from(resposta: Resposta) -> Self {
        Self {
            percentual: resposta.percentage,
            temperatura_celsius: resposta.temperature,
            estado: resposta.status,
            na_tomada: resposta.plugged != "UNPLUGGED",
        }
    }
}

pub async fn ler(
    comando: &[&str],
    limite: Duration,
) -> Result<Bateria, Box<dyn Error + Send + Sync>> {
    let (programa, argumentos) = comando.split_first().ok_or("comando vazio")?;
    let mut processo = Command::new(programa);
    processo
        .args(argumentos)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    processo.process_group(0);

    let filho = processo.spawn()?;
    #[cfg(unix)]
    let _grupo = Grupo(filho.id());

    let saida = timeout(limite, filho.wait_with_output())
        .await
        .map_err(|_| format!("o Termux:API não respondeu em {limite:?}"))??;
    Ok(serde_json::from_slice::<Resposta>(&saida.stdout)?.into())
}

/// O comando é um script que abre outro processo. Ao sair de cena, no fim da leitura ou no limite
/// de tempo, encerra o grupo inteiro, para uma leitura travada não ficar presa no celular.
#[cfg(unix)]
struct Grupo(Option<u32>);

#[cfg(unix)]
impl Drop for Grupo {
    fn drop(&mut self) {
        use nix::sys::signal::{Signal, killpg};
        use nix::unistd::Pid;

        if let Some(lider) = self.0.and_then(|id| i32::try_from(id).ok()) {
            // Falha quando o grupo já terminou, que é o caso normal.
            let _ = killpg(Pid::from_raw(lider), Signal::SIGKILL);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Instant;

    use super::*;

    const FOLGA: Duration = Duration::from_secs(20);

    // Comandos do sistema fazem o papel do termux-battery-status, mostrando um arquivo de exemplo.
    #[cfg(windows)]
    pub(crate) const NA_TOMADA: &[&str] = &["cmd", "/C", "type", r"tests\dados\na-tomada.json"];
    #[cfg(unix)]
    pub(crate) const NA_TOMADA: &[&str] = &["cat", "tests/dados/na-tomada.json"];
    #[cfg(windows)]
    const FORA_DA_TOMADA: &[&str] = &["cmd", "/C", "type", r"tests\dados\fora-da-tomada.json"];
    #[cfg(unix)]
    const FORA_DA_TOMADA: &[&str] = &["cat", "tests/dados/fora-da-tomada.json"];
    #[cfg(windows)]
    const INCOMPLETA: &[&str] = &["cmd", "/C", "type", r"tests\dados\incompleta.json"];
    #[cfg(unix)]
    const INCOMPLETA: &[&str] = &["cat", "tests/dados/incompleta.json"];
    #[cfg(windows)]
    const SEM_RESPOSTA: &[&str] = &["cmd", "/C", "rem"];
    #[cfg(unix)]
    const SEM_RESPOSTA: &[&str] = &["true"];
    /// Leva cerca de um segundo e não devolve uma leitura válida.
    #[cfg(windows)]
    pub(crate) const DEMORADO: &[&str] = &["ping", "-n", "2", "127.0.0.1"];
    #[cfg(unix)]
    pub(crate) const DEMORADO: &[&str] = &["sleep", "1"];
    #[cfg(windows)]
    const TRAVADO: &[&str] = &["ping", "-n", "60", "127.0.0.1"];
    #[cfg(unix)]
    const TRAVADO: &[&str] = &["sh", "-c", "sleep 60; true"];

    #[tokio::test]
    async fn le_a_bateria_na_tomada() {
        let esperada = Bateria {
            percentual: 80,
            temperatura_celsius: 31.4,
            estado: "NOT_CHARGING".into(),
            na_tomada: true,
        };
        assert_eq!(ler(NA_TOMADA, FOLGA).await.unwrap(), esperada);
    }

    #[tokio::test]
    async fn le_a_bateria_fora_da_tomada() {
        let esperada = Bateria {
            percentual: 57,
            temperatura_celsius: 28.0,
            estado: "DISCHARGING".into(),
            na_tomada: false,
        };
        assert_eq!(ler(FORA_DA_TOMADA, FOLGA).await.unwrap(), esperada);
    }

    #[tokio::test]
    async fn resposta_invalida_e_erro() {
        assert!(ler(SEM_RESPOSTA, FOLGA).await.is_err());
        assert!(ler(INCOMPLETA, FOLGA).await.is_err());
    }

    #[tokio::test]
    async fn comando_inexistente_e_erro() {
        assert!(ler(&["comando-que-nao-existe"], FOLGA).await.is_err());
    }

    #[tokio::test]
    async fn comando_travado_nao_prende_a_chamada() {
        let inicio = Instant::now();

        assert!(ler(TRAVADO, Duration::from_millis(500)).await.is_err());
        assert!(inicio.elapsed() < Duration::from_secs(5));
    }

    /// O líder do grupo é o `sh`, e o `sleep` é filho dele.
    #[cfg(unix)]
    #[tokio::test]
    async fn encerra_tambem_os_processos_filhos() {
        const MARCA: &str = "61.7531";
        assert!(
            ler(
                &["sh", "-c", "sleep 61.7531; true"],
                Duration::from_millis(500)
            )
            .await
            .is_err()
        );
        tokio::time::sleep(Duration::from_millis(300)).await;

        let vivos = std::fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .filter(|pasta| {
                std::fs::read(pasta.path().join("cmdline"))
                    .is_ok_and(|c| c == format!("sleep\0{MARCA}\0").as_bytes())
            });
        assert_eq!(vivos.count(), 0);
    }
}
