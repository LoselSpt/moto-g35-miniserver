//! Lê a memória em `/proc/meminfo`, que no proot é o arquivo real do Android.
//! Já `/proc/loadavg`, `/proc/uptime` e `/proc/stat` são cópias fixas criadas pelo proot-distro, e por isso não entram na API.

use std::path::Path;

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memoria {
    total_mb: u64,
    /// O que ainda pode ser usado sem recorrer ao swap.
    disponivel_mb: u64,
}

pub fn ler(arquivo: &Path) -> Result<Memoria, String> {
    let meminfo = std::fs::read_to_string(arquivo).map_err(|erro| erro.to_string())?;
    Ok(Memoria {
        total_mb: megabytes(&meminfo, "MemTotal:")?,
        disponivel_mb: megabytes(&meminfo, "MemAvailable:")?,
    })
}

/// As linhas têm o formato `MemTotal:        3464688 kB`.
fn megabytes(meminfo: &str, campo: &str) -> Result<u64, String> {
    meminfo
        .lines()
        .find_map(|linha| linha.strip_prefix(campo))
        .and_then(|valor| valor.trim().trim_end_matches(" kB").parse::<u64>().ok())
        .map(|kb| kb / 1024)
        .ok_or_else(|| format!("falta {campo}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converte_o_meminfo_para_megabytes() {
        let memoria = ler(Path::new("tests/dados/meminfo"));
        assert_eq!(
            memoria,
            Ok(Memoria {
                total_mb: 3383,
                disponivel_mb: 1418
            })
        );
    }

    #[test]
    fn arquivo_ausente_e_erro() {
        assert!(ler(Path::new("tests/dados/nao-existe")).is_err());
    }

    #[test]
    fn campo_ausente_e_erro() {
        assert_eq!(
            megabytes("MemTotal:        3464688 kB\n", "MemAvailable:"),
            Err("falta MemAvailable:".into())
        );
    }
}
