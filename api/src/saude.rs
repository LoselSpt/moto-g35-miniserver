//! Junta as leituras em uma resposta e a publica em `GET /saude`.

use std::fmt::Display;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use jiff::Timestamp;
use serde::Serialize;
use tokio::sync::Mutex;

use crate::bateria::{self, Bateria};
use crate::memoria::{self, Memoria};

/// Ler a bateria leva segundos e abre um processo. Reaproveitar a leitura impede que várias chamadas pesem no celular.
const VALIDADE_EM_SEGUNDOS: i64 = 30;
const LIMITE_DA_BATERIA: Duration = Duration::from_secs(10);

/// Corpo do `GET /saude`. A medida que não puder ser lida vem como `null`, sem derrubar a outra.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Saude {
    medido_em: Timestamp,
    bateria: Option<Bateria>,
    memoria: Option<Memoria>,
}

impl Saude {
    /// Compara horas do relógio, porque `Instant` não conta o tempo em que o celular fica suspenso.
    /// Se o relógio for atrasado, a leitura também vence.
    fn ainda_vale(&self, agora: Timestamp) -> bool {
        (0..VALIDADE_EM_SEGUNDOS).contains(&(agora.as_second() - self.medido_em.as_second()))
    }
}

/// De onde vêm as medidas. Os testes trocam por comandos e arquivos de exemplo.
pub struct Sensores {
    comando_da_bateria: &'static [&'static str],
    meminfo: PathBuf,
}

impl Default for Sensores {
    fn default() -> Self {
        Self {
            comando_da_bateria: &["/data/data/com.termux/files/usr/bin/termux-battery-status"],
            meminfo: "/proc/meminfo".into(),
        }
    }
}

impl Sensores {
    async fn ler(&self) -> Saude {
        let bateria = bateria::ler(self.comando_da_bateria, LIMITE_DA_BATERIA).await;
        let memoria = memoria::ler(&self.meminfo);
        Saude {
            bateria: ou_avisa("Bateria", bateria),
            memoria: ou_avisa("Memória", memoria),
            medido_em: agora(),
        }
    }
}

fn ou_avisa<T, E: Display>(medida: &str, leitura: Result<T, E>) -> Option<T> {
    leitura
        .inspect_err(|erro| eprintln!("{} {medida} indisponível: {erro}", agora()))
        .ok()
}

/// Hora atual em UTC, sem frações de segundo.
pub fn agora() -> Timestamp {
    let agora = Timestamp::now();
    Timestamp::from_second(agora.as_second()).unwrap_or(agora)
}

struct Estado {
    sensores: Sensores,
    ultima: Mutex<Option<Saude>>,
}

pub fn rotas(sensores: Sensores) -> Router {
    let estado = Estado {
        sensores,
        ultima: Mutex::new(None),
    };
    Router::new()
        .route("/saude", get(saude))
        .with_state(Arc::new(estado))
}

async fn saude(State(estado): State<Arc<Estado>>) -> Result<Json<Saude>, StatusCode> {
    // Em uma tarefa própria, a leitura termina e fica guardada mesmo que o cliente desista de esperar.
    tokio::spawn(async move { ultima_ou_nova(&estado.ultima, estado.sensores.ler()).await })
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Quem chega durante uma leitura espera por ela e recebe o mesmo resultado.
async fn ultima_ou_nova(
    ultima: &Mutex<Option<Saude>>,
    leitura: impl Future<Output = Saude>,
) -> Saude {
    let mut ultima = ultima.lock().await;
    match &*ultima {
        Some(saude) if saude.ainda_vale(agora()) => saude.clone(),
        _ => ultima.insert(leitura.await).clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use serde_json::{Value, json};
    use tokio::time::{sleep, timeout};
    use tower::ServiceExt;

    use super::*;

    fn sensores(comando_da_bateria: &'static [&'static str]) -> Sensores {
        Sensores {
            comando_da_bateria,
            meminfo: "tests/dados/meminfo".into(),
        }
    }

    async fn consultar(comando_da_bateria: &'static [&'static str]) -> Value {
        let pedido = Request::get("/saude").body(Body::empty()).unwrap();
        let resposta = rotas(sensores(comando_da_bateria))
            .oneshot(pedido)
            .await
            .unwrap();

        assert_eq!(resposta.status(), StatusCode::OK);
        serde_json::from_slice(&to_bytes(resposta.into_body(), usize::MAX).await.unwrap()).unwrap()
    }

    fn medida_em(segundo: i64) -> Saude {
        Saude {
            medido_em: Timestamp::from_second(segundo).unwrap(),
            bateria: None,
            memoria: None,
        }
    }

    /// Leitura demorada, que conta quantas vezes aconteceu.
    async fn leitura(contador: &AtomicU32) -> Saude {
        contador.fetch_add(1, Ordering::Relaxed);
        sleep(Duration::from_millis(50)).await;
        medida_em(agora().as_second())
    }

    #[tokio::test]
    async fn devolve_bateria_temperatura_e_memoria() {
        let corpo = consultar(bateria::tests::NA_TOMADA).await;

        assert_eq!(
            corpo["bateria"],
            json!({"percentual": 80, "temperaturaCelsius": 31.4, "estado": "NOT_CHARGING", "naTomada": true})
        );
        assert_eq!(
            corpo["memoria"],
            json!({"totalMb": 3383, "disponivelMb": 1418})
        );
        assert!(corpo["medidoEm"].as_str().unwrap().ends_with('Z'));
    }

    #[tokio::test]
    async fn falha_na_bateria_nao_esconde_a_memoria() {
        let corpo = consultar(&["comando-que-nao-existe"]).await;

        assert_eq!(corpo["bateria"], Value::Null);
        assert_eq!(corpo["memoria"]["totalMb"], 3383);
    }

    #[test]
    fn leitura_vale_por_30_segundos() {
        let saude = medida_em(1000);
        let vale = |segundo| saude.ainda_vale(Timestamp::from_second(segundo).unwrap());

        assert!(vale(1000) && vale(1029));
        assert!(!vale(1030));
        assert!(!vale(999), "relógio atrasado");
    }

    #[tokio::test]
    async fn leitura_vencida_e_refeita() {
        let (ultima, contador) = (Mutex::new(Some(medida_em(1000))), AtomicU32::new(0));

        let saude = ultima_ou_nova(&ultima, leitura(&contador)).await;
        assert_eq!(contador.into_inner(), 1);
        assert!(saude.ainda_vale(agora()));
    }

    #[tokio::test]
    async fn chamadas_simultaneas_fazem_uma_leitura_so() {
        let (ultima, contador) = (Mutex::new(None), AtomicU32::new(0));

        tokio::join!(
            ultima_ou_nova(&ultima, leitura(&contador)),
            ultima_ou_nova(&ultima, leitura(&contador)),
        );
        assert_eq!(contador.into_inner(), 1);
    }

    #[tokio::test]
    async fn leitura_termina_mesmo_se_o_cliente_desistir() {
        let estado = Arc::new(Estado {
            sensores: sensores(bateria::tests::DEMORADO),
            ultima: Mutex::new(None),
        });

        let cliente = timeout(
            Duration::from_millis(100),
            saude(State(Arc::clone(&estado))),
        )
        .await;
        assert!(
            cliente.is_err(),
            "o cliente devia desistir antes do fim da leitura"
        );
        assert!(estado.ultima.lock().await.is_some());
    }
}
