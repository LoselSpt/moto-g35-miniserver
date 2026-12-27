//! O que fica guardado no celular: gravações, modelos treinados e configurações.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::SystemTime;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::base;
use crate::detector::Detector;
use crate::som;
use crate::treino::Relatorio;
use crate::tv::{Acao, Link};

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub palavra: String,
    pub escuta: bool,
    /// Soma ao limiar da ativação: acima de zero, acorda menos.
    pub rigor: f32,
    pub tv: Option<Ipv4Addr>,
    /// Entende pedidos ditos de qualquer jeito, além dos comandos gravados.
    pub livres: bool,
    /// Tira o som da TV enquanto a pessoa fala.
    pub calar_tv: bool,
    /// Mostra na página o que foi ouvido e não foi entendido.
    pub mostrar_ouvido: bool,
    pub comandos: Vec<Comando>,
    pub musicas: Vec<Musica>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            palavra: "Computador".into(),
            escuta: false,
            rigor: 0.0,
            tv: None,
            livres: true,
            calar_tv: true,
            mostrar_ouvido: false,
            comandos: Vec::new(),
            musicas: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comando {
    pub id: String,
    pub frase: String,
    pub acao: Acao,
}

/// Um artista, álbum, playlist ou música do Spotify, com o nome que a pessoa vai falar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Musica {
    pub nome: String,
    pub link: Link,
}

/// Um conjunto de gravações. Cada um tem a sua pasta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grupo {
    Palavra,
    Parecidas,
    Comando(String),
}

impl fmt::Display for Grupo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Palavra => f.write_str("palavra"),
            Self::Parecidas => f.write_str("parecidas"),
            Self::Comando(id) => write!(f, "comandos/{id}"),
        }
    }
}

impl FromStr for Grupo {
    type Err = &'static str;

    /// O nome vira caminho de pasta, então só passa o que tiver a forma de um código criado por `codigo`.
    fn from_str(nome: &str) -> Result<Self, Self::Err> {
        match nome {
            "palavra" => Ok(Self::Palavra),
            "parecidas" => Ok(Self::Parecidas),
            _ => match nome.strip_prefix("comandos/") {
                Some(id) if !id.is_empty() && codigo(id) == id => Ok(Self::Comando(id.to_owned())),
                _ => Err("grupo de gravações desconhecido"),
            },
        }
    }
}

/// Troca uma letra minúscula com acento pela mesma letra sem ele.
pub fn sem_acento(letra: char) -> char {
    match letra {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        letra => letra,
    }
}

/// Transforma uma frase em código: letras sem acento, números e hífens.
pub fn codigo(frase: &str) -> String {
    let letras: String = frase
        .to_lowercase()
        .chars()
        .map(sem_acento)
        .take(40)
        .collect();
    letras
        .split(|letra: char| !letra.is_ascii_alphanumeric())
        .filter(|parte| !parte.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Um detector treinado e o que esperar dele.
#[derive(Serialize, Deserialize)]
pub struct Modelo {
    pub detector: Detector,
    pub relatorio: Relatorio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Qual {
    Palavra,
    Comandos,
}

#[derive(Clone)]
pub struct Pasta(PathBuf);

impl Pasta {
    pub fn abrir(raiz: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(raiz.join("comandos"))?;
        // São gravações da voz de alguém: só o dono da pasta pode ler.
        #[cfg(unix)]
        fs::set_permissions(&raiz, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(Self(raiz))
    }

    pub fn config(&self) -> Resultado<Config> {
        Ok(ler_json(&self.0.join("config.json"))?.unwrap_or_default())
    }

    pub fn salvar_config(&self, config: &Config) -> Resultado<()> {
        salvar_json(&self.0.join("config.json"), config)
    }

    pub fn sala(&self) -> PathBuf {
        self.0.join("sala.bin")
    }

    pub fn minutos_de_sala(&self) -> f32 {
        let bytes = fs::metadata(self.sala()).map_or(0, |dados| dados.len());
        base::segundos(bytes) / 60.0
    }

    pub fn apagar_sala(&self) -> io::Result<()> {
        match fs::remove_file(self.sala()) {
            Err(erro) if erro.kind() != io::ErrorKind::NotFound => Err(erro),
            _ => Ok(()),
        }
    }

    pub fn enganos(&self) -> PathBuf {
        self.0.join("enganos.bin")
    }

    fn modelo(&self, qual: Qual) -> PathBuf {
        self.0.join(match qual {
            Qual::Palavra => "modelo-palavra.json",
            Qual::Comandos => "modelo-comandos.json",
        })
    }

    pub fn ler_modelo(&self, qual: Qual) -> Resultado<Option<Modelo>> {
        ler_json(&self.modelo(qual))
    }

    pub fn salvar_modelo(&self, qual: Qual, modelo: &Modelo) -> Resultado<()> {
        salvar_json(&self.modelo(qual), modelo)
    }

    /// Há gravações mais novas do que o último treino?
    pub fn falta_treinar(&self, qual: Qual, config: &Config) -> bool {
        let quando = |arquivo: &Path| {
            fs::metadata(arquivo)
                .and_then(|dados| dados.modified())
                .ok()
        };
        let Some(treino) = quando(&self.modelo(qual)) else {
            return true;
        };
        // A data de uma pasta muda quando um arquivo entra ou sai dela.
        let fontes: Vec<PathBuf> = match qual {
            Qual::Palavra => vec![
                self.pasta(&Grupo::Palavra),
                self.pasta(&Grupo::Parecidas),
                self.sala(),
                self.enganos(),
            ],
            Qual::Comandos => {
                let pastas = config
                    .comandos
                    .iter()
                    .map(|comando| self.pasta(&Grupo::Comando(comando.id.clone())));
                pastas.chain([self.0.join("comandos")]).collect()
            }
        };
        fontes
            .iter()
            .filter_map(|fonte| quando(fonte))
            .max()
            .unwrap_or(SystemTime::UNIX_EPOCH)
            > treino
    }

    fn pasta(&self, grupo: &Grupo) -> PathBuf {
        self.0.join(grupo.to_string())
    }

    /// Números das gravações de um grupo, em ordem.
    pub fn gravacoes(&self, grupo: &Grupo) -> Vec<u32> {
        let mut numeros: Vec<u32> = fs::read_dir(self.pasta(grupo))
            .into_iter()
            .flatten()
            .filter_map(|item| {
                item.ok()?
                    .file_name()
                    .to_str()?
                    .strip_suffix(".wav")?
                    .parse()
                    .ok()
            })
            .collect();
        numeros.sort_unstable();
        numeros
    }

    fn arquivo(&self, grupo: &Grupo, numero: u32) -> PathBuf {
        self.pasta(grupo).join(format!("{numero:03}.wav"))
    }

    pub fn salvar_gravacao(&self, grupo: &Grupo, som: &[f32]) -> Resultado<u32> {
        fs::create_dir_all(self.pasta(grupo))?;
        let numero = self.gravacoes(grupo).last().map_or(1, |ultimo| ultimo + 1);
        som::gravar_wav(&self.arquivo(grupo, numero), som)?;
        Ok(numero)
    }

    pub fn apagar_gravacao(&self, grupo: &Grupo, numero: u32) -> io::Result<()> {
        fs::remove_file(self.arquivo(grupo, numero))
    }

    /// Apaga todas as gravações de um grupo.
    pub fn apagar_grupo(&self, grupo: &Grupo) -> io::Result<()> {
        match fs::remove_dir_all(self.pasta(grupo)) {
            Err(erro) if erro.kind() != io::ErrorKind::NotFound => Err(erro),
            _ => Ok(()),
        }
    }

    /// As falas de um grupo, já recortadas para o treino.
    pub fn falas(&self, grupo: &Grupo) -> Resultado<Vec<Vec<f32>>> {
        self.gravacoes(grupo)
            .into_iter()
            .map(|numero| {
                let som = som::ler_wav(&self.arquivo(grupo, numero))?;
                som::recortar(&som)
                    .map_err(|recusa| format!("Gravação {numero} de {grupo}: {recusa}").into())
            })
            .collect()
    }

    /// Quantas gravações cada comando tem.
    pub fn por_comando(&self, config: &Config) -> BTreeMap<String, Vec<u32>> {
        let gravacoes = |comando: &Comando| self.gravacoes(&Grupo::Comando(comando.id.clone()));
        config
            .comandos
            .iter()
            .map(|comando| (comando.id.clone(), gravacoes(comando)))
            .collect()
    }
}

fn ler_json<T: DeserializeOwned>(arquivo: &Path) -> Resultado<Option<T>> {
    match fs::read(arquivo) {
        Ok(dados) => serde_json::from_slice(&dados)
            .map(Some)
            .map_err(|erro| format!("{}: {erro}", arquivo.display()).into()),
        Err(erro) if erro.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(erro) => Err(erro.into()),
    }
}

/// Escreve em um arquivo à parte e troca no fim: uma queda no meio não estraga o que já existia.
fn salvar_json<T: Serialize>(arquivo: &Path, dados: &T) -> Resultado<()> {
    let novo = arquivo.with_extension("novo");
    fs::write(&novo, serde_json::to_vec(dados)?)?;
    Ok(fs::rename(novo, arquivo)?)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::apoio::PastaTemporaria;
    use crate::tv::Tecla;

    #[test]
    fn frases_viram_codigos_e_codigos_nao_escapam_da_pasta() {
        assert_eq!(codigo("Vai pro INÍCIO!"), "vai-pro-inicio");
        assert_eq!(
            "comandos/vai-pro-inicio".parse(),
            Ok(Grupo::Comando("vai-pro-inicio".into()))
        );
        for errado in [
            "",
            "comandos/",
            "comandos/../palavra",
            "comandos/a/b",
            "/etc",
            "comandos/A",
        ] {
            assert!(errado.parse::<Grupo>().is_err(), "{errado}");
        }
    }

    #[test]
    fn gravacoes_ganham_numeros_novos_e_podem_sair() {
        let temporaria = PastaTemporaria::nova();
        let pasta = Pasta::abrir(temporaria.0.clone()).unwrap();
        let grupo = Grupo::Palavra;
        assert_eq!(pasta.gravacoes(&grupo), [] as [u32; 0]);
        for esperado in 1..=3 {
            assert_eq!(pasta.salvar_gravacao(&grupo, &[0.0; 10]).unwrap(), esperado);
        }
        pasta.apagar_gravacao(&grupo, 2).unwrap();
        assert_eq!(pasta.gravacoes(&grupo), [1, 3]);
        assert_eq!(pasta.salvar_gravacao(&grupo, &[0.0; 10]).unwrap(), 4);
        pasta.apagar_grupo(&grupo).unwrap();
        pasta.apagar_grupo(&grupo).unwrap();
        assert_eq!(pasta.gravacoes(&grupo), [] as [u32; 0]);
    }

    #[test]
    fn configuracao_volta_igual() {
        let temporaria = PastaTemporaria::nova();
        let pasta = Pasta::abrir(temporaria.0.clone()).unwrap();
        assert_eq!(pasta.config().unwrap(), Config::default());
        let acao = Acao::Tecla {
            tecla: Tecla::VolumeUp,
            vezes: 3,
        };
        let config = Config {
            escuta: true,
            tv: Some(Ipv4Addr::new(192, 0, 2, 9)),
            comandos: vec![Comando {
                id: "aumenta".into(),
                frase: "Aumenta".into(),
                acao,
            }],
            ..Config::default()
        };
        pasta.salvar_config(&config).unwrap();
        assert_eq!(pasta.config().unwrap(), config);
    }
}
