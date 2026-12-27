//! Cuida do microfone: grava exemplos, aprende o som da sala e espera pela palavra de ativação.
//!
//! O microfone só fica aberto enquanto há algo para ouvir. Do que se ouve, só viram arquivo os exemplos que a
//! pessoa manda gravar. O som da sala é guardado como números, que não voltam a ser som.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::atributos::{BLOCO, Extrator, Modelos, Passo, TAXA};
use crate::base;
use crate::dados::{Grupo, Pasta};
use crate::detector::{Assistente, Detector, Percepcao};
use crate::fala::{self, Fala};
use crate::som;
use crate::treino::PASSOS_DO_ENGANO;

/// Dois blocos por vez: metade da conta de um por um, com 80 ms a mais de demora.
const LEITURA: usize = 2 * BLOCO;
const PASSOS_POR_MINUTO: usize = 60 * TAXA / BLOCO;
/// Ao abrir, o microfone leva um instante para acertar o volume.
const PREPARO: usize = TAXA * 8 / 10;
const DURACAO_DA_GRAVACAO: usize = 3 * TAXA;
/// Som de antes de acordar que vai no começo do pedido, em bytes: 0,5 s. Ela acorda no fim da palavra, e mais do que
/// isso só traria a conversa da TV.
const ANTES: usize = TAXA / 2 * size_of::<i16>();
/// Som sempre à mão. Na dúvida, a certeza só vem com o comando, uns 3 s depois da palavra.
const RECENTE: usize = 5 * TAXA * size_of::<i16>();
/// O Android não avisa quando bloqueia o microfone: só entrega silêncio absoluto.
const LEITURAS_ZERADAS: usize = 10;
const ENTRE_TENTATIVAS: Duration = Duration::from_secs(5);
const EVENTOS_GUARDADOS: usize = 20;

const BLOQUEADO: &str = "O Android bloqueou o microfone. O guardião vai abrir o Termux na tela para liberar: tente de \
                         novo em meio minuto. Se continuar, abra o Termux no celular você mesmo.";

pub enum Pedido {
    Gravar {
        grupo: Grupo,
        resposta: oneshot::Sender<Result<Gravacao, String>>,
    },
    /// Aprende o som da sala por alguns minutos. Zero interrompe.
    OuvirSala {
        minutos: usize,
    },
    Escutar(bool),
    /// Aceita pedidos ditos de qualquer jeito, além dos comandos gravados. Mesmo assim, estes comandos valem na hora,
    /// sem esperar para saber se são só um pedaço de uma frase maior.
    AceitarLivres(Option<HashSet<String>>),
    Rigor(f32),
    TrocarAtivacao(Option<Arc<Detector>>),
    TrocarComandos(Option<Arc<Detector>>),
    /// A ativação deste evento foi sem querer.
    Desmentir {
        evento: u64,
        resposta: oneshot::Sender<bool>,
    },
}

/// O que a escuta conta a quem atende os pedidos.
#[derive(Debug, PartialEq)]
pub enum Aviso {
    /// A pessoa chamou e vai falar.
    Acordou,
    /// Um comando gravado, pelo código dele.
    Comando { evento: u64, id: String },
    /// A pessoa terminou de falar. Falta entender o que ela disse.
    Pedido {
        evento: u64,
        /// Amostras de 16 bits, com a palavra no começo.
        som: Vec<u8>,
        /// O comando gravado que ela talvez tenha dito.
        palpite: Option<String>,
    },
    /// A conversa acabou sem um pedido.
    Nada,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gravacao {
    pub numero: u32,
    pub volume: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fazendo {
    #[default]
    Nada,
    Preparando,
    Gravando,
    Sala,
    Ouvindo,
    Comando,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fim {
    Esperando,
    Feito,
    NaoEntendi,
    Falhou,
}

#[derive(Clone, Debug, Serialize)]
pub struct Evento {
    pub id: u64,
    /// Milissegundos desde 1970.
    pub quando: u64,
    pub comando: Option<String>,
    /// O que a TV vai fazer, em palavras.
    pub pedido: Option<String>,
    pub fim: Fim,
    pub detalhe: Option<String>,
    pub desmentido: bool,
}

/// O que a página mostra sobre a escuta.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Painel {
    pub fazendo: Fazendo,
    pub volume: f32,
    pub problema: Option<String>,
    /// Minutos do som da sala que ainda faltam.
    pub sala: Option<f32>,
    pub eventos: VecDeque<Evento>,
}

impl Painel {
    fn evento(&mut self, id: u64) -> Option<&mut Evento> {
        self.eventos.iter_mut().find(|evento| evento.id == id)
    }

    pub fn descrever(&mut self, evento: u64, pedido: String) {
        if let Some(evento) = self.evento(evento) {
            evento.pedido = Some(pedido);
        }
    }

    pub fn concluir(&mut self, evento: u64, fim: Fim, detalhe: Option<String>) {
        if let Some(evento) = self.evento(evento) {
            evento.fim = fim;
            evento.detalhe = detalhe;
        }
    }
}

/// Se uma thread falhar com a tranca na mão, os dados continuam úteis para as outras.
pub fn trancar<T>(tranca: &Mutex<T>) -> MutexGuard<'_, T> {
    tranca.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O programa `microfone`, que escreve o som na saída. Fechar é encerrar o programa.
pub struct Microfone {
    programa: Child,
    som: ChildStdout,
}

impl Microfone {
    pub fn abrir(caminho: &str) -> io::Result<Self> {
        let mut programa = Command::new(caminho)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let som = programa.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Self { programa, som })
    }
}

impl Read for Microfone {
    fn read(&mut self, destino: &mut [u8]) -> io::Result<usize> {
        self.som.read(destino)
    }
}

impl Drop for Microfone {
    fn drop(&mut self) {
        let _ = self.programa.kill();
        let _ = self.programa.wait();
    }
}

/// O que acontece entre a palavra e o fim do pedido.
struct Conversa {
    evento: u64,
    fala: Fala,
    som: Vec<u8>,
    /// Um comando gravado que pode ser só um pedaço de uma frase maior.
    palpite: Option<String>,
    /// O palpite vale sem esperar pelo texto, se depois dele vier uma pausa.
    com_pressa: bool,
}

struct EmGravacao {
    grupo: Grupo,
    ignorar: usize,
    som: Vec<f32>,
    resposta: oneshot::Sender<Result<Gravacao, String>>,
}

pub struct Motor<A, M> {
    /// Abre o microfone. Os testes trocam por um som pronto.
    pub abrir: A,
    pub pedidos: Receiver<Pedido>,
    pub painel: Arc<Mutex<Painel>>,
    pub pasta: Pasta,
    pub modelos: Arc<Modelos>,
    pub avisos: UnboundedSender<Aviso>,
    /// Arquivo criado quando o Android bloqueia o microfone. O guardião do celular espera por ele.
    pub aviso_de_bloqueio: Option<PathBuf>,
    pub estado: Estado<M>,
}

pub struct Estado<M> {
    microfone: Option<M>,
    extrator: Option<Extrator>,
    gravacao: Option<EmGravacao>,
    /// Passos que faltam e passos ainda não guardados.
    sala: Option<(usize, Vec<Passo>)>,
    escutar: bool,
    livres: Option<HashSet<String>>,
    assistente: Assistente,
    ultimos: VecDeque<Passo>,
    /// Os últimos instantes de som. Nunca vão para o disco.
    recente: VecDeque<u8>,
    /// O que ela ouviu na última vez que acordou ou desconfiou.
    chamado: Vec<Passo>,
    /// Quanto som veio depois disso, em bytes.
    desde_o_chamado: usize,
    conversa: Option<Conversa>,
    /// O que ela ouviu em cada uma das últimas ativações.
    ativacoes: VecDeque<(u64, Vec<Passo>)>,
    zeradas: usize,
    /// Ainda não ouviu nada desde o último problema com o microfone.
    sem_som: bool,
    proximo_evento: u64,
}

impl<M> Default for Estado<M> {
    fn default() -> Self {
        Self {
            microfone: None,
            extrator: None,
            gravacao: None,
            sala: None,
            escutar: false,
            livres: None,
            assistente: Assistente::default(),
            ultimos: VecDeque::new(),
            recente: VecDeque::new(),
            chamado: Vec::new(),
            desde_o_chamado: 0,
            conversa: None,
            ativacoes: VecDeque::new(),
            zeradas: 0,
            sem_som: true,
            proximo_evento: 1,
        }
    }
}

impl<M> Estado<M> {
    /// Ela pode ter sido chamada agora.
    fn marcar_chamado(&mut self) {
        self.chamado = self.ultimos.iter().copied().collect();
        self.desde_o_chamado = 0;
    }
}

impl<A: FnMut() -> io::Result<M>, M: Read> Motor<A, M> {
    /// Trabalha até que ninguém mais possa fazer pedidos.
    pub fn rodar(mut self) {
        loop {
            if !self.precisa_ouvir() {
                self.fechar();
                match self.pedidos.recv() {
                    Ok(pedido) => self.atender(pedido),
                    Err(_) => return,
                }
                continue;
            }
            match self.pedidos.try_recv() {
                Ok(pedido) => {
                    self.atender(pedido);
                    continue;
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {}
            }
            if let Err(erro) = self.ouvir() {
                self.falhar(&format!("O microfone parou: {erro}."));
                self.fechar();
                match self.pedidos.recv_timeout(ENTRE_TENTATIVAS) {
                    Ok(pedido) => self.atender(pedido),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }

    fn precisa_ouvir(&self) -> bool {
        let estado = &self.estado;
        estado.gravacao.is_some()
            || estado.sala.is_some()
            || (estado.escutar && estado.assistente.pronta())
    }

    fn atender(&mut self, pedido: Pedido) {
        let estado = &mut self.estado;
        if matches!(
            pedido,
            Pedido::Gravar { .. } | Pedido::OuvirSala { .. } | Pedido::Escutar(true)
        ) {
            trancar(&self.painel).problema = None;
        }
        match pedido {
            Pedido::Gravar { resposta, .. } if estado.gravacao.is_some() => {
                let _ = resposta.send(Err("Já há uma gravação em andamento.".into()));
            }
            Pedido::Gravar { grupo, resposta } => {
                self.recomecar();
                self.estado.gravacao = Some(EmGravacao {
                    grupo,
                    ignorar: PREPARO,
                    som: Vec::new(),
                    resposta,
                });
            }
            Pedido::OuvirSala { minutos: 0 } => self.guardar_sala(true),
            Pedido::OuvirSala { minutos } => {
                estado.sala = Some((minutos * PASSOS_POR_MINUTO, Vec::new()));
            }
            Pedido::Escutar(sim) => estado.escutar = sim,
            Pedido::AceitarLivres(livres) => {
                // Cada jeito de ouvir encerra a conversa de uma forma. A que estava aberta não pode ficar sem fim.
                if livres.is_some() != estado.livres.is_some() {
                    estado.assistente.esquecer();
                    self.encerrar_conversa(None);
                }
                self.estado.livres = livres;
            }
            Pedido::Rigor(rigor) => estado.assistente.rigor = rigor,
            Pedido::TrocarAtivacao(detector) => estado.assistente.trocar_ativacao(detector),
            Pedido::TrocarComandos(detector) => {
                self.recomecar();
                self.estado.assistente.trocar_comandos(detector);
            }
            Pedido::Desmentir { evento, resposta } => {
                let _ = resposta.send(self.desmentir(evento));
            }
        }
        self.mostrar();
    }

    /// Ouve 160 ms e entrega para quem precisa.
    fn ouvir(&mut self) -> io::Result<()> {
        let microfone = match &mut self.estado.microfone {
            Some(microfone) => microfone,
            fechado => fechado.insert((self.abrir)()?),
        };
        let mut bytes = [0; 2 * LEITURA];
        microfone.read_exact(&mut bytes)?;
        let som = som::de_bytes(&bytes);
        self.conferir_bloqueio(&som);
        trancar(&self.painel).volume = som::decibeis(&som);

        if self.estado.gravacao.is_some() {
            self.gravar(&som);
            return Ok(());
        }
        self.acompanhar(&bytes, &som);
        let extrator = self
            .estado
            .extrator
            .get_or_insert_with(|| Extrator::novo(self.modelos.clone()));
        for passo in extrator.passos(&som) {
            if self.estado.sala.is_some() {
                self.aprender_sala(passo);
            } else {
                self.vigiar(&passo);
            }
        }
        Ok(())
    }

    fn conferir_bloqueio(&mut self, som: &[f32]) {
        let estado = &mut self.estado;
        if som.iter().any(|&amostra| amostra != 0.0) {
            estado.zeradas = 0;
            if std::mem::take(&mut estado.sem_som) {
                trancar(&self.painel).problema = None;
                let _ = self.aviso_de_bloqueio.as_ref().map(fs::remove_file);
            }
            return;
        }
        estado.zeradas += 1;
        if estado.zeradas == LEITURAS_ZERADAS {
            // Sem o aviso, a pessoa ainda pode abrir o Termux por conta própria.
            let _ = self
                .aviso_de_bloqueio
                .as_ref()
                .map(|aviso| fs::write(aviso, ""));
            self.falhar(BLOQUEADO);
        }
    }

    fn gravar(&mut self, som: &[f32]) {
        let Some(gravacao) = &mut self.estado.gravacao else {
            return;
        };
        if gravacao.ignorar > 0 {
            gravacao.ignorar = gravacao.ignorar.saturating_sub(som.len());
            self.mostrar();
            return;
        }
        gravacao.som.extend(som);
        if gravacao.som.len() < DURACAO_DA_GRAVACAO {
            return;
        }
        let Some(gravacao) = self.estado.gravacao.take() else {
            return;
        };
        let resultado = som::achar_fala(&gravacao.som)
            .map_err(|recusa| recusa.to_string())
            .and_then(|fala| {
                let volume = som::decibeis(&gravacao.som[fala]);
                let guardada = self.pasta.salvar_gravacao(&gravacao.grupo, &gravacao.som);
                guardada
                    .map(|numero| Gravacao { numero, volume })
                    .map_err(|erro| format!("Não consegui guardar a gravação: {erro}."))
            });
        let _ = gravacao.resposta.send(resultado);
        self.recomecar();
        self.mostrar();
    }

    fn aprender_sala(&mut self, passo: Passo) {
        let Some((faltam, passos)) = &mut self.estado.sala else {
            return;
        };
        passos.push(passo);
        *faltam -= 1;
        let acabou = *faltam == 0;
        if acabou || passos.len() == PASSOS_POR_MINUTO {
            self.guardar_sala(acabou);
        }
        // A cada segundo, mais ou menos, vale atualizar o tempo que falta.
        if self
            .estado
            .sala
            .as_ref()
            .is_some_and(|(faltam, _)| faltam % (TAXA / BLOCO) == 0)
        {
            self.mostrar();
        }
    }

    fn guardar_sala(&mut self, acabou: bool) {
        let Some((_, passos)) = &mut self.estado.sala else {
            return;
        };
        let guardados = base::acrescentar(&self.pasta.sala(), &std::mem::take(passos));
        if acabou {
            self.estado.sala = None;
            self.recomecar();
        }
        if let Err(erro) = guardados {
            trancar(&self.painel).problema =
                Some(format!("Não consegui guardar o som da sala: {erro}."));
        }
        self.mostrar();
    }

    /// Guarda o som do pedido e percebe quando a pessoa terminou.
    fn acompanhar(&mut self, bytes: &[u8], som: &[f32]) {
        let estado = &mut self.estado;
        let sobra = (estado.recente.len() + bytes.len()).saturating_sub(RECENTE);
        estado.recente.drain(..sobra);
        estado.recente.extend(bytes);
        estado.desde_o_chamado += bytes.len();
        let Some(conversa) = estado.conversa.as_mut().filter(|_| estado.livres.is_some()) else {
            return;
        };
        conversa.som.extend(bytes);
        let Some(fim) = som
            .chunks(BLOCO)
            .find_map(|bloco| conversa.fala.ouvir(bloco))
        else {
            self.obedecer_na_hora();
            return;
        };
        estado.assistente.esquecer();
        match fim {
            fala::Fim::NinguemFalou => self.encerrar_conversa(Some("ninguém falou em seguida")),
            fala::Fim::Terminou => {
                if let Some(conversa) = estado.conversa.take() {
                    self.avisar(Aviso::Pedido {
                        evento: conversa.evento,
                        som: conversa.som,
                        palpite: conversa.palpite,
                    });
                }
            }
        }
        self.mostrar();
    }

    fn vigiar(&mut self, passo: &Passo) {
        let estado = &mut self.estado;
        if estado.ultimos.len() == PASSOS_DO_ENGANO {
            estado.ultimos.pop_front();
        }
        estado.ultimos.push_back(*passo);
        let Some(percepcao) = estado.assistente.ouvir(passo) else {
            return;
        };
        let ouvindo_ate_o_fim = estado.livres.is_some() && estado.conversa.is_some();
        match percepcao {
            Percepcao::Comando { frase, claro } => {
                // "Abre o YouTube" também é como termina "pesquisa gatos no YouTube", e só o texto separa um do outro.
                let com_pressa = match &estado.livres {
                    Some(na_hora) => claro && na_hora.contains(&frase),
                    None => true,
                };
                if let Some(conversa) = &mut estado.conversa {
                    conversa.palpite = Some(frase);
                    conversa.com_pressa = com_pressa;
                } else if com_pressa {
                    // Ela só desconfiava. O comando confirmou que era com ela.
                    let evento = self.anotar(Some(frase.clone()));
                    self.avisar(Aviso::Comando { evento, id: frase });
                } else {
                    self.comecar_conversa(Some(frase));
                }
                self.obedecer_na_hora();
            }
            _ if ouvindo_ate_o_fim => return,
            Percepcao::Desconfiou => {
                estado.marcar_chamado();
                return;
            }
            Percepcao::Acordou => {
                estado.marcar_chamado();
                self.comecar_conversa(None);
            }
            Percepcao::Desistiu => {
                let sem_treino = !estado.assistente.sabe_comandos();
                self.encerrar_conversa(sem_treino.then_some("falta treinar os comandos"));
            }
        }
        self.mostrar();
    }

    /// Um comando curto e claro, seguido de uma pausa, dispensa o texto.
    fn obedecer_na_hora(&mut self) {
        let livres = self.estado.livres.is_some();
        let pronta =
            |conversa: &mut Conversa| conversa.com_pressa && (!livres || conversa.fala.foi_curta());
        if let Some(conversa) = self.estado.conversa.take_if(pronta)
            && let Some(id) = conversa.palpite
        {
            if let Some(evento) = trancar(&self.painel).evento(conversa.evento) {
                evento.comando = Some(id.clone());
            }
            self.avisar(Aviso::Comando {
                evento: conversa.evento,
                id,
            });
            self.mostrar();
        }
    }

    /// Com um palpite, o pedido começou antes de ela ter certeza de que era com ela.
    fn comecar_conversa(&mut self, palpite: Option<String>) {
        let evento = self.anotar(None);
        let recente: Vec<u8> = self.estado.recente.iter().copied().collect();
        let do_pedido = recente.len().min(ANTES + self.estado.desde_o_chamado);
        let ouvido = som::de_bytes(&recente);
        self.estado.conversa = Some(Conversa {
            evento,
            fala: if palpite.is_some() {
                Fala::em_andamento(&ouvido)
            } else {
                Fala::nova(&ouvido)
            },
            som: recente[recente.len() - do_pedido..].to_vec(),
            palpite,
            com_pressa: false,
        });
        self.avisar(Aviso::Acordou);
    }

    fn avisar(&self, aviso: Aviso) {
        // Quem atende vive tanto quanto a escuta.
        let _ = self.avisos.send(aviso);
    }

    fn encerrar_conversa(&mut self, motivo: Option<&str>) {
        if let Some(Conversa { evento, .. }) = self.estado.conversa.take() {
            trancar(&self.painel).concluir(evento, Fim::NaoEntendi, motivo.map(str::to_owned));
            self.avisar(Aviso::Nada);
        }
    }

    /// Cria o evento de uma ativação e devolve o número dele.
    fn anotar(&mut self, comando: Option<String>) -> u64 {
        let estado = &mut self.estado;
        let id = estado.proximo_evento;
        estado.proximo_evento += 1;
        if estado.ativacoes.len() == EVENTOS_GUARDADOS {
            estado.ativacoes.pop_front();
        }
        estado
            .ativacoes
            .push_back((id, std::mem::take(&mut estado.chamado)));
        let quando = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |tempo| tempo.as_millis() as u64);
        let evento = Evento {
            id,
            quando,
            comando,
            pedido: None,
            fim: Fim::Esperando,
            detalhe: None,
            desmentido: false,
        };
        let mut painel = trancar(&self.painel);
        painel.eventos.push_front(evento);
        painel.eventos.truncate(EVENTOS_GUARDADOS);
        id
    }

    fn desmentir(&mut self, evento: u64) -> bool {
        let Some(lugar) = self
            .estado
            .ativacoes
            .iter()
            .position(|(id, _)| *id == evento)
        else {
            return false;
        };
        let Some((_, passos)) = self.estado.ativacoes.remove(lugar) else {
            return false;
        };
        // O treino lê os enganos em grupos de tamanho fixo.
        let completos: Vec<Passo> = std::iter::repeat_n(passos[0], PASSOS_DO_ENGANO - passos.len())
            .chain(passos.iter().copied())
            .collect();
        if base::acrescentar(&self.pasta.enganos(), &completos).is_err() {
            return false;
        }
        if let Some(evento) = trancar(&self.painel).evento(evento) {
            evento.desmentido = true;
        }
        true
    }

    /// O som deixou de ser contínuo: o que foi ouvido antes não vale mais.
    fn recomecar(&mut self) {
        let estado = &mut self.estado;
        estado.extrator = None;
        estado.ultimos.clear();
        estado.recente.clear();
        estado.assistente.esquecer();
        self.encerrar_conversa(None);
    }

    fn fechar(&mut self) {
        self.estado.microfone = None;
        self.estado.zeradas = 0;
        self.recomecar();
        self.mostrar();
    }

    /// Mostra o problema do microfone e desiste da gravação que estava em andamento.
    fn falhar(&mut self, problema: &str) {
        eprintln!("{problema}");
        self.estado.sem_som = true;
        trancar(&self.painel).problema = Some(problema.to_owned());
        if let Some(gravacao) = self.estado.gravacao.take() {
            let _ = gravacao.resposta.send(Err(problema.to_owned()));
        }
        self.mostrar();
    }

    fn mostrar(&self) {
        let estado = &self.estado;
        let mut painel = trancar(&self.painel);
        painel.fazendo = match &estado.gravacao {
            Some(gravacao) if gravacao.ignorar > 0 => Fazendo::Preparando,
            Some(_) => Fazendo::Gravando,
            None if estado.sala.is_some() => Fazendo::Sala,
            None if estado.conversa.is_some() => Fazendo::Comando,
            None if self.precisa_ouvir() => Fazendo::Ouvindo,
            None => Fazendo::Nada,
        };
        painel.sala = estado
            .sala
            .as_ref()
            .map(|(faltam, _)| *faltam as f32 / PASSOS_POR_MINUTO as f32);
        if painel.fazendo == Fazendo::Nada {
            painel.volume = -96.0;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::mpsc;
    use std::thread;

    use fastrand::Rng;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::{sleep, timeout};

    use crate::apoio::{
        self, LIGA, PALAVRA, PastaTemporaria, Treinados, VOLTA, conversa, falar, gravacao,
    };
    use crate::detector::DUVIDA;

    /// Toca um som pronto. Depois dele, repete o último instante no ritmo de um microfone de verdade.
    struct Falso {
        som: Vec<f32>,
        lido: usize,
    }

    impl Read for Falso {
        fn read(&mut self, destino: &mut [u8]) -> io::Result<usize> {
            if self.lido >= self.som.len() {
                self.lido = self.som.len() - LEITURA;
                thread::sleep(Duration::from_millis(5));
            }
            let pares = self.som[self.lido..].iter().take(destino.len() / 2);
            let bytes = som::para_bytes(&pares.copied().collect::<Vec<_>>());
            destino[..bytes.len()].copy_from_slice(&bytes);
            self.lido += bytes.len() / 2;
            Ok(bytes.len())
        }
    }

    struct Bancada {
        pedir: mpsc::Sender<Pedido>,
        avisos: UnboundedReceiver<Aviso>,
        painel: Arc<Mutex<Painel>>,
        pasta: Pasta,
        aviso: PathBuf,
        _temporaria: PastaTemporaria,
    }

    /// Liga o motor. A cada vez que o microfone abre, ele toca a próxima cena.
    fn ligar(cenas: Vec<Vec<f32>>) -> Option<Bancada> {
        let modelos = apoio::modelos()?;
        let temporaria = PastaTemporaria::nova();
        let pasta = Pasta::abrir(temporaria.0.join("dados")).unwrap();
        let aviso = temporaria.0.join("bloqueado");
        let painel = Arc::new(Mutex::new(Painel::default()));
        let (pedir, pedidos) = mpsc::channel();
        let (avisar, avisos) = unbounded_channel();
        let mut cenas = cenas.into_iter();
        let motor = Motor {
            abrir: move || {
                cenas
                    .next()
                    .map(|som| Falso { som, lido: 0 })
                    .ok_or_else(|| io::Error::other("sem mais cenas"))
            },
            pedidos,
            painel: painel.clone(),
            pasta: pasta.clone(),
            modelos,
            avisos: avisar,
            aviso_de_bloqueio: Some(aviso.clone()),
            estado: Estado::default(),
        };
        thread::spawn(move || motor.rodar());
        Some(Bancada {
            pedir,
            avisos,
            painel,
            pasta,
            aviso,
            _temporaria: temporaria,
        })
    }

    impl Bancada {
        async fn gravar(&self) -> Result<Gravacao, String> {
            let (resposta, espera) = oneshot::channel();
            self.pedir
                .send(Pedido::Gravar {
                    grupo: Grupo::Palavra,
                    resposta,
                })
                .unwrap();
            timeout(Duration::from_secs(20), espera)
                .await
                .unwrap()
                .unwrap()
        }

        /// Liga a escuta com o que os testes treinaram. Com pedidos livres, só os comandos da lista valem na hora.
        fn escutar(&self, treinados: &Treinados, com_comandos: bool, livres: Option<&[&str]>) {
            let comandos = com_comandos.then(|| treinados.comandos.0.clone());
            let livres = livres.map(|na_hora| na_hora.iter().map(|&id| id.to_owned()).collect());
            for pedido in [
                Pedido::TrocarAtivacao(Some(treinados.palavra.0.clone())),
                Pedido::TrocarComandos(comandos),
                Pedido::AceitarLivres(livres),
                Pedido::Escutar(true),
            ] {
                self.pedir.send(pedido).unwrap();
            }
        }

        async fn aviso(&mut self) -> Aviso {
            timeout(Duration::from_secs(20), self.avisos.recv())
                .await
                .unwrap()
                .unwrap()
        }

        async fn esperar(&self, pronto: impl Fn(&Painel) -> bool) -> Painel {
            timeout(Duration::from_secs(20), async {
                loop {
                    let painel = trancar(&self.painel).clone();
                    if pronto(&painel) {
                        return painel;
                    }
                    sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap()
        }
    }

    #[tokio::test]
    async fn guarda_a_gravacao_so_quando_ha_fala() {
        let fala = falar(PALAVRA, &mut Rng::with_seed(20));
        let Some(bancada) = ligar(vec![gravacao(5, &[(1.6, fala)]), gravacao(5, &[])]) else {
            return;
        };

        let gravacao = bancada.gravar().await.unwrap();
        assert_eq!(gravacao.numero, 1);
        assert_eq!(bancada.pasta.falas(&Grupo::Palavra).unwrap().len(), 1);
        bancada
            .esperar(|painel| painel.fazendo == Fazendo::Nada)
            .await;

        assert_eq!(
            bancada.gravar().await,
            Err(som::Recusa::SemFala.to_string())
        );
        assert_eq!(bancada.pasta.gravacoes(&Grupo::Palavra), [1]);
    }

    #[tokio::test]
    async fn avisa_quando_o_android_bloqueia_o_microfone() {
        let fala = falar(PALAVRA, &mut Rng::with_seed(21));
        let Some(bancada) = ligar(vec![vec![0.0; 5 * TAXA], gravacao(5, &[(1.6, fala)])]) else {
            return;
        };

        assert_eq!(bancada.gravar().await, Err(BLOQUEADO.to_owned()));
        assert!(bancada.aviso.exists());

        bancada.gravar().await.unwrap();
        assert!(!bancada.aviso.exists());
        assert_eq!(trancar(&bancada.painel).problema, None);
    }

    #[tokio::test]
    async fn acorda_com_a_palavra_e_entrega_o_comando() {
        let Some(treinados) = apoio::treinados() else {
            return;
        };
        let sorte = &mut Rng::with_seed(22);
        let falas = [
            (2.0, falar(PALAVRA, sorte)),
            (3.0, falar(LIGA, sorte)),
            (6.0, falar(LIGA, sorte)),
            (8.0, falar(PALAVRA, sorte)),
        ];
        let Some(mut bancada) = ligar(vec![gravacao(15, &falas)]) else {
            return;
        };

        bancada.escutar(treinados, true, None);

        // O comando depois da palavra vale. O dito sozinho, não. E a palavra sem comando fica sem resposta.
        let liga = Aviso::Comando {
            evento: 1,
            id: "liga".into(),
        };
        for esperado in [Aviso::Acordou, liga, Aviso::Acordou, Aviso::Nada] {
            assert_eq!(bancada.aviso().await, esperado);
        }
        let painel = bancada
            .esperar(|painel| {
                painel
                    .eventos
                    .front()
                    .is_some_and(|evento| evento.fim == Fim::NaoEntendi)
            })
            .await;
        let historia: Vec<_> = painel
            .eventos
            .iter()
            .map(|evento| (evento.id, evento.comando.as_deref()))
            .collect();
        assert_eq!(historia, [(2, None), (1, Some("liga"))]);
        assert!(bancada.avisos.try_recv().is_err());

        for (evento, existe) in [(2, true), (2, false), (99, false)] {
            let (resposta, espera) = oneshot::channel();
            bancada
                .pedir
                .send(Pedido::Desmentir { evento, resposta })
                .unwrap();
            assert_eq!(espera.await, Ok(existe));
        }
        assert_eq!(
            base::ler(&bancada.pasta.enganos()).unwrap().len(),
            PASSOS_DO_ENGANO
        );
        assert!(trancar(&bancada.painel).eventos[0].desmentido);

        bancada.pedir.send(Pedido::Escutar(false)).unwrap();
        bancada
            .esperar(|painel| painel.fazendo == Fazendo::Nada)
            .await;
    }

    #[tokio::test]
    async fn com_pedidos_livres_so_um_comando_curto_dispensa_o_texto() {
        let Some(treinados) = apoio::treinados() else {
            return;
        };
        let sorte = &mut Rng::with_seed(24);
        let frase = [conversa(2, sorte), falar(LIGA, sorte)].concat();
        let falas = [
            (2.0, falar(PALAVRA, sorte)),
            (3.0, falar(LIGA, sorte)),
            (8.0, falar(PALAVRA, sorte)),
            (9.0, falar(VOLTA, sorte)),
            // Uma frase que termina igual ao primeiro comando.
            (14.0, falar(PALAVRA, sorte)),
            (15.0, frase.clone()),
            // A palavra e mais nada.
            (22.0, falar(PALAVRA, sorte)),
        ];
        let cena = gravacao(31, &falas);
        let Some(mut bancada) = ligar(vec![cena.clone()]) else {
            return;
        };
        bancada.escutar(treinados, true, Some(&["liga"]));

        let liga = Aviso::Comando {
            evento: 1,
            id: "liga".into(),
        };
        for esperado in [Aviso::Acordou, liga, Aviso::Acordou] {
            assert_eq!(bancada.aviso().await, esperado);
        }
        let Aviso::Pedido {
            evento: 2, palpite, ..
        } = bancada.aviso().await
        else {
            panic!("só o primeiro comando vale na hora");
        };
        assert_eq!(palpite.as_deref(), Some("volta"));

        assert_eq!(bancada.aviso().await, Aviso::Acordou);
        let Aviso::Pedido { evento: 3, som, .. } = bancada.aviso().await else {
            panic!("a frase deveria ir inteira");
        };
        let cena = som::para_bytes(&cena);
        let inicio = cena
            .windows(64)
            .position(|trecho| *trecho == som[..64])
            .unwrap();
        assert!(cena[inicio..].starts_with(&som));
        let segundos = |bytes: usize| bytes as f32 / (2 * TAXA) as f32;
        assert!(
            (14.0..15.0).contains(&segundos(inicio)),
            "deveria começar no fim da palavra"
        );
        let fim = 15.0 + frase.len() as f32 / TAXA as f32;
        assert!(segundos(inicio + som.len()) > fim, "cortou o fim da frase");

        for esperado in [Aviso::Acordou, Aviso::Nada] {
            assert_eq!(bancada.aviso().await, esperado);
        }
        let motivo = trancar(&bancada.painel).eventos[0].detalhe.clone();
        assert_eq!(motivo.as_deref(), Some("ninguém falou em seguida"));
    }

    #[test]
    fn mudar_o_jeito_de_ouvir_encerra_a_conversa_aberta() {
        let Some(modelos) = apoio::modelos() else {
            return;
        };
        let temporaria = PastaTemporaria::nova();
        let (avisos, mut recebidos) = unbounded_channel();
        let mut motor = Motor {
            abrir: || Ok(io::empty()),
            pedidos: mpsc::channel().1,
            painel: Arc::default(),
            pasta: Pasta::abrir(temporaria.0.join("dados")).unwrap(),
            modelos,
            avisos,
            aviso_de_bloqueio: None,
            estado: Estado::default(),
        };
        let livres = || Pedido::AceitarLivres(Some(HashSet::new()));
        motor.atender(livres());
        motor.comecar_conversa(None);
        assert_eq!(recebidos.try_recv(), Ok(Aviso::Acordou));
        // Repetir o mesmo ajuste não atrapalha quem está falando.
        motor.atender(livres());
        assert!(recebidos.try_recv().is_err());
        motor.atender(Pedido::AceitarLivres(None));
        assert_eq!(recebidos.try_recv(), Ok(Aviso::Nada));
    }

    #[tokio::test]
    async fn avisa_quando_os_comandos_nao_foram_treinados() {
        let Some(treinados) = apoio::treinados() else {
            return;
        };
        let sorte = &mut Rng::with_seed(22);
        let falas = [(2.0, falar(PALAVRA, sorte)), (3.0, falar(LIGA, sorte))];
        let Some(mut bancada) = ligar(vec![gravacao(10, &falas)]) else {
            return;
        };
        bancada.escutar(treinados, false, None);
        for esperado in [Aviso::Acordou, Aviso::Nada] {
            assert_eq!(bancada.aviso().await, esperado);
        }
        let motivo = trancar(&bancada.painel).eventos[0].detalhe.clone();
        assert_eq!(motivo.as_deref(), Some("falta treinar os comandos"));
    }

    #[tokio::test]
    async fn na_duvida_o_evento_so_aparece_com_o_comando() {
        let Some(treinados) = apoio::treinados() else {
            return;
        };
        let sorte = &mut Rng::with_seed(23);
        let palavra = falar(PALAVRA, sorte);
        // A primeira vez fica sem comando.
        let falas = [
            (2.0, palavra.clone()),
            (8.0, palavra),
            (9.0, falar(LIGA, sorte)),
        ];
        let som = gravacao(14, &falas);
        let ativacao = &treinados.palavra.0;
        let passos: Vec<Passo> = Extrator::novo(apoio::modelos().unwrap())
            .passos(&som)
            .iter()
            .map(|passo| ativacao.escala.aplicar(passo))
            .collect();
        let notas = ativacao.palpites(&passos).into_iter().map(|p| p.nota);
        let rigor = notas.fold(f32::MIN, f32::max) - ativacao.limiar + DUVIDA / 2.0;

        // Quando a certeza só vem com o comando, o pedido livre começa perto da palavra dita antes.
        let Some(mut bancada) = ligar(vec![som.clone()]) else {
            return;
        };
        bancada.pedir.send(Pedido::Rigor(rigor)).unwrap();
        bancada.escutar(treinados, true, Some(&[]));
        assert_eq!(bancada.aviso().await, Aviso::Acordou);
        let Aviso::Pedido {
            evento: 1,
            som: pedido,
            palpite: Some(palpite),
        } = bancada.aviso().await
        else {
            panic!("o pedido deveria esperar pelo texto");
        };
        assert_eq!(palpite, "liga");
        let bytes = som::para_bytes(&som);
        let tem = |segundo: usize| {
            let trecho = &bytes[segundo * 2 * TAXA..][..TAXA];
            pedido.windows(TAXA).any(|parte| parte == trecho)
        };
        assert!(tem(9) && !tem(7));

        let Some(mut bancada) = ligar(vec![som]) else {
            return;
        };
        bancada.pedir.send(Pedido::Rigor(rigor)).unwrap();
        bancada.escutar(treinados, true, None);
        let liga = Aviso::Comando {
            evento: 1,
            id: "liga".into(),
        };
        assert_eq!(bancada.aviso().await, liga);
        let eventos = trancar(&bancada.painel).eventos.clone();
        assert_eq!(eventos.len(), 1);
        assert_eq!(eventos[0].comando.as_deref(), Some("liga"));

        // O que ficou guardado para o próximo treino é a palavra, e não o comando.
        let (resposta, espera) = oneshot::channel();
        let evento = 1;
        bancada
            .pedir
            .send(Pedido::Desmentir { evento, resposta })
            .unwrap();
        assert_eq!(espera.await, Ok(true));
        let guardados: Vec<Passo> = base::ler(&bancada.pasta.enganos())
            .unwrap()
            .iter()
            .map(|passo| ativacao.escala.aplicar(passo))
            .collect();
        let notas = ativacao.palpites(&guardados).into_iter().map(|p| p.nota);
        let maior = notas.fold(f32::MIN, f32::max);
        assert!(maior >= ativacao.limiar + rigor - DUVIDA, "{maior}");
    }

    #[tokio::test]
    async fn aprende_o_som_da_sala_sem_guardar_audio() {
        let Some(bancada) = ligar(vec![gravacao(2, &[])]) else {
            return;
        };
        bancada
            .pedir
            .send(Pedido::OuvirSala { minutos: 1 })
            .unwrap();
        bancada
            .esperar(|painel| painel.sala.is_some_and(|faltam| faltam < 0.99))
            .await;
        bancada
            .pedir
            .send(Pedido::OuvirSala { minutos: 0 })
            .unwrap();
        bancada
            .esperar(|painel| painel.fazendo == Fazendo::Nada)
            .await;

        assert!(bancada.pasta.minutos_de_sala() > 0.0);
        let arquivos: Vec<_> = fs::read_dir(bancada.pasta.sala().parent().unwrap())
            .unwrap()
            .map(|item| item.unwrap().file_name())
            .collect();
        assert!(
            !arquivos
                .iter()
                .any(|nome| nome.to_string_lossy().ends_with(".wav")),
            "{arquivos:?}"
        );
    }
}
