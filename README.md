# Moto G35 Mini Server

> **Servidor Linux caseiro em um celular sem root** · Ubuntu ARM64 sobre Termux, acesso por SSH e Web Shell, e um guardião que mantém os serviços no ar mesmo quando o Android encerra o app.

![Android 15](https://img.shields.io/badge/Android-15-3DDC84?logo=android&logoColor=white)
![Ubuntu 26.04 LTS](https://img.shields.io/badge/Ubuntu-26.04_LTS_ARM64-E95420?logo=ubuntu&logoColor=white)
![Bash](https://img.shields.io/badge/Bash-Termux-4EAA25?logo=gnubash&logoColor=white)
![PowerShell](https://img.shields.io/badge/PowerShell-5.1-5391FE)
![Rust](https://img.shields.io/badge/Rust-API_e_assistente_de_voz-000000?logo=rust&logoColor=white)
![Tailscale](https://img.shields.io/badge/Tailscale-acesso_externo-242424?logo=tailscale&logoColor=white)
![Sem root](https://img.shields.io/badge/root-não_precisa-10474C)
[![Licença MIT](https://img.shields.io/badge/licença-MIT-green)](LICENSE)

---

## Visão geral

Um Moto G35 5G transformado em mini servidor, feito para hospedar APIs, bots, sites leves e servidores de jogos sem custo de nuvem.

Instalar o Linux foi a parte fácil. O difícil foi mantê-lo no ar: o bootloader é bloqueado, não há como ter root, e a plataforma Unisoc do aparelho traz um limpador de memória que encerra o Termux em segundo plano. Com a tela apagada, o servidor caía em minutos.

A saída foi separar o servidor do app que o hospeda. Os serviços rodam fora do processo do Termux, e um guardião com o usuário `shell` do Android confere tudo a cada 15 segundos. Em um teste de 15 minutos com a tela apagada, o Android encerrou o Termux 7 vezes, e SSH e Web Shell responderam a todas as 15 checagens.

Na prática, o projeto exercita diagnóstico por logs, processos e cgroups do Linux, automação em Bash e PowerShell, redes e segurança.

| Componente | Estado |
| :--- | :--- |
| Ubuntu 26.04 LTS ARM64, SSH e Web Shell | Em operação |
| Watchdog, guardião e religamento pelo PC | Em operação |
| API de saúde em Rust | Em operação |
| Assistente de voz em Rust, para comandar a TV | Em operação |
| Acesso de fora de casa pelo Tailscale | Conectado, falta testar de outra rede |
| Túnel público da Cloudflare | Opcional, desligado por padrão |
| Bots, sites e jogos | Pastas prontas, nenhum serviço publicado ainda |

> **Nota de privacidade:** esta é a versão pública do projeto. IPs, usuários, caminhos pessoais, nomes de chaves, endereço do túnel e identificadores do aparelho foram removidos. Os scripts leem esses valores de `config/miniserver.env`, que fica fora do Git.

---

## Arquitetura

**Acesso.** A caixa é o celular. SSH e Web Shell levam ao mesmo Ubuntu onde rodam a API e a assistente de voz, de casa ou de fora pelo Tailscale. O túnel público é opcional:

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 260}}}%%
flowchart TB
    NET["Qualquer navegador"]
    LAN["PC em casa<br/>ou pelo Tailscale"]

    subgraph CEL[" "]
        CF["cloudflared<br/>túnel opcional"]
        TTYD["ttyd, o Web Shell<br/>porta 7681"]
        SSHD["sshd<br/>porta 8022"]
        API["API de saúde<br/>porta 8080"]
        VOZ["Assistente de voz<br/>porta 8081, comanda a TV"]
        UBU["Ubuntu 26.04 em proot<br/>tmux e aplicações"]
    end

    NET -.->|HTTPS| CF
    CF -.-> TTYD
    LAN --> TTYD
    LAN --> SSHD
    LAN --> API
    LAN --> VOZ
    TTYD --> UBU
    SSHD --> UBU
    API --> UBU
    VOZ --> UBU
```

**Vigilância.** Cada script vigia o seguinte e o religa quando ele cai:

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 260}}}%%
flowchart TB
    TASK["autoreligar.ps1<br/>PC, a cada 1 h"]
    START["start-guard.sh<br/>celular, no boot e a cada 15 min"]
    GUARD["moto-guard.sh<br/>usuário shell, a cada 15 s"]
    WD["server-watchdog.sh<br/>usuário do Termux, a cada 30 s"]
    SRV["sshd, ttyd, cloudflared,<br/>API e assistente de voz"]

    TASK -->|ADB| GUARD
    START -->|Shizuku ou ADB local| GUARD
    GUARD -->|run-as| WD
    WD -->|sobe o que caiu| SRV

    classDef vigia fill:#10474C,stroke:#63B3ED,color:#ffffff
    class TASK,START,GUARD,WD vigia
```

Cada camada roda com uma identidade diferente, e é isso que define quem consegue derrubar ou religar quem:

| Camada | Usuário | Papel |
| :--- | :--- | :--- |
| **Android 15** | `shell` (uid 2000) | Roda o guardião. Pode desfazer restrições do sistema e iniciar processos como Termux por `run-as`. |
| **Termux** | usuário do app | Roda o watchdog, `sshd`, `ttyd`, `cloudflared` e o programa que lê o microfone. |
| **Ubuntu (proot)** | usuário comum | Onde ficam as aplicações: a API e a assistente de voz, mantidas pelo watchdog, e o que for aberto na sessão `tmux`, que sobrevive a quedas de conexão. |
| **PC com Windows** | usuário local | Acessa o servidor e o religa por ADB quando ele não volta sozinho. |

### Por que os serviços sobrevivem

Quando o Android encerra um app, ele mata os processos do cgroup daquele app. Os serviços nascem em outro cgroup, o do `adbd`, porque é o guardião quem os inicia:

```text
App Termux            0::/uid_<app>/pid_4147    alvo do limpador
sshd, ttyd, watchdog  0::/uid_0/pid_8692        cgroup do adbd
```

### Formas de acesso

| Acesso | Porta | Uso |
| :--- | :--- | :--- |
| **SSH** | 8022 | Terminal e arquivos (`scp`, `sftp`). É o caminho principal. |
| **Web Shell** | 7681 | Terminal pelo navegador, com usuário e senha. |
| **API de saúde** | 8080 | `GET /saude` devolve bateria, temperatura e memória em JSON. Veja [`docs/api-saude.md`](docs/api-saude.md). |
| **Assistente de voz** | 8081 | Página para ensinar a palavra e os comandos, ligar a escuta e pedir por escrito. Veja [`docs/assistente-de-voz.md`](docs/assistente-de-voz.md). |
| **Tailscale** | 8022, 7681, 8080 e 8081 | Os mesmos acessos fora de casa, por rede privada. Atravessa NAT duplo e CGNAT sem abrir porta no roteador. |
| **Túnel Cloudflare** | nenhuma no roteador | Web Shell em qualquer navegador, por HTTPS. Alternativa ao Tailscale, desligada por padrão. |
| **scrcpy** | 5555 | Tela, teclado e mouse do celular no PC. Veja [`docs/controle-total-lan.md`](docs/controle-total-lan.md). |

### Hardware

| Item | Especificação |
| :--- | :--- |
| **Chip** | Unisoc T760, `aarch64`: 4 núcleos Cortex-A76 e 4 Cortex-A55 |
| **Memória** | 4 GB de RAM (3,3 GiB visíveis ao Linux) e 2,5 GiB de swap |
| **Armazenamento** | 128 GB UFS, com cerca de 96 GB livres |
| **Kernel** | Linux 5.15 do Android, compartilhado com o Ubuntu |
| **Energia** | Bateria de 5.000 mAh, que faz o papel de nobreak, com a proteção de carga em 80% ligada |

---

## Auto-recuperação

São quatro níveis, e cada um cobre a falha do anterior:

1. **Watchdog, a cada 30 s:** sobe de novo o `sshd`, o `ttyd`, a API, a assistente de voz ou o `cloudflared` quando um deles cai.
2. **Guardião, a cada 15 s:** religa o watchdog, desfaz a restrição de segundo plano, recria o serviço do Termux e libera o microfone quando o Android o silencia.
3. **O próprio celular, no boot e a cada 15 min:** o `start-guard.sh` religa o guardião pelo Shizuku ou, se ele não estiver ativo, pelo ADB local.
4. **PC, a cada 1 h:** a tarefa agendada testa a porta 8022 e, se ela não responder, reinstala e inicia o guardião por ADB.

```mermaid
%%{init: {"sequence": {"mirrorActors": false}}}%%
sequenceDiagram
    participant L as Limpador<br/>da Unisoc
    participant T as App Termux
    participant G as Guardião
    participant S as Serviços
    G->>S: watchdog vivo?
    S-->>G: sim
    L->>T: encerra o app
    Note over S: seguem no ar,<br/>em outro cgroup
    G->>T: app vivo?
    Note over T: morto
    G->>T: recria o serviço e o wake lock
```

| Falha | Efeito | Quem recupera |
| :--- | :--- | :--- |
| Um serviço cai | Só ele fica fora, por até 30 s | Watchdog |
| O Android encerra o Termux | Nenhum: os serviços continuam | Guardião recria o app em até 15 s |
| O watchdog morre | Os serviços seguem, sem vigia | Guardião, em até 15 s |
| O Android silencia o microfone | A assistente deixa de ouvir | Guardião, que mostra o Termux na tela por alguns segundos |
| O `adbd` reinicia | Guardião e serviços caem juntos | `start-guard.sh`; levou cerca de 1 min e meio no teste |
| O celular reinicia | Tudo cai | PC pelo cabo USB, em até 1 h, ou na hora com `religar-moto-server.ps1` |

O reinício é o ponto fraco. Sem root, a depuração sem fio volta desligada e o Shizuku não inicia sozinho neste aparelho, então o caminho confiável é deixar o celular no cabo USB do PC.

### Testes realizados

| Cenário | Resultado |
| :--- | :--- |
| 15 min com a tela apagada, 7 encerramentos do Termux pelo Android | 15 de 15 checagens OK em SSH e Web Shell |
| Restringir o Termux e matar o app com `kill -9` | Sem queda |
| `am force-stop com.termux` | Sem queda |
| Derrubar guardião e serviços, depois rodar `religar-moto-server.ps1` | Servidor de volta |
| Reiniciar o celular sem cabo | Não voltou em 7 min; foi religado manualmente |
| 9 min com a tela apagada, lendo a API pelo Tailscale | 18 de 18 leituras completas, mesmo com o Termux:API encerrado uma vez |
| Testes automatizados da API, no próprio celular | 15 de 15 |
| Matar a API com `kill -9` | De volta em 28 s; o watchdog confere a cada 30 s |
| Matar a assistente de voz com `kill -9` | De volta em 24 s, com a configuração mantida |
| Palavra e comando em voz sintética, no aparelho, com microfone e TV de mentira | 24 de 24 entendidos, e a TV recebeu exatamente os pedidos esperados |
| Pedidos de todo tipo em voz sintética, no aparelho, com uma TV de mentira falando ao fundo | 21 de 25 atendidos na primeira tentativa |
| Pesquisa no YouTube por voz, em uma TV de verdade | O texto apareceu na pesquisa |
| Links do Spotify pelo botão da página, em uma TV de verdade | A playlist e o artista abriram e começaram a tocar sozinhos |
| Testes automatizados da assistente, no PC | 65 de 65 |
| Aviso de microfone silenciado, simulado, com a tela apagada e com ela acesa | O guardião mostrou o Termux uma vez e deixou a tela como estava |
| Sensor de bateria travado, simulado no aparelho | A API respondeu em 10 s com `bateria: null` e encerrou o comando |
| Scripts do PC com `adb` e `ssh` simulados | Queda, retorno, configuração ausente e aparelho ausente OK |

Os scripts do celular publicados aqui são os mesmos que rodam no aparelho. O watchdog passou a ler a configuração de um arquivo depois dos testes de queda, e a troca foi feita com os serviços no ar, sem interrupção. Os scripts do PC foram conferidos com comandos simulados, menos o `publicar-api.ps1` e o `publicar-voz.ps1`, que foram usados de verdade.

---

## Diagnóstico

Quem encerrava o Termux era o `MemoryCleanFeature`, um componente da Unisoc que roda dentro do `system_server`. O `logcat` mostra o motivo de cada encerramento:

```text
05:54:33 am_kill : [0,16744,com.termux,500,Watermark Pressure,106600]
05:55:00 am_kill : [0,16826,com.termux,500,MemAvailable,106876]
```

Antes de chegar ao desenho atual, estas saídas foram testadas e descartadas:

| Tentativa | Por que não serviu |
| :--- | :--- |
| Ter root | O bootloader não implementa o desbloqueio: `fastboot oem get_unlock_data` responde `unknown commands`. |
| Desligar o limpador | A configuração fica em partição somente leitura, e o sistema nega a troca da propriedade. |
| Confiar só no Termux:Boot | O Termux foi encerrado ainda durante a inicialização do Android. |
| Iniciar o Shizuku no boot | Na versão testada, a opção exigia root. |
| Ligar o ADB por Wi-Fi de dentro do celular | Negado mesmo para o usuário `shell`. |

A investigação completa, com evidências, está em [`docs/diagnostico.md`](docs/diagnostico.md).

---

## Estrutura do repositório

As pastas seguem o lugar onde cada script roda:

```text
moto-g35-miniserver/
├── android/
│   └── moto-guard.sh               # Guardião, em /data/local/tmp
├── api/                            # API de saúde, em Rust
├── voz/                            # Assistente de voz, em Rust
├── termux/                         # Vai para ~/ no Termux
│   ├── boot/                       # Vai para ~/.termux/boot/
│   │   ├── start-guard.sh          # Religa o guardião por Shizuku ou ADB local
│   │   └── start-server.sh         # Sobe o watchdog no boot
│   ├── guard-job.sh                # Chamado pelo agendador do Android
│   ├── guard-start.sh              # Inicia o watchdog fora do app
│   ├── microfone.c                 # Lê o microfone; é compilado no próprio celular
│   ├── server-watchdog.sh          # Mantém os serviços no ar
│   ├── start-remote-shells.sh      # Inicia o watchdog, se estiver parado
│   ├── status-remote.sh            # Mostra o estado dos serviços
│   └── ubuntu.sh                   # Atalho para entrar no Ubuntu
├── pc/                             # Windows, PowerShell 5.1
│   ├── autoreligar.ps1             # Tarefa agendada: confere e religa em silêncio
│   ├── religar-moto-server.ps1     # Reinstala e inicia o guardião por ADB
│   ├── parear-guardiao.ps1         # Pareia o celular com ele mesmo
│   ├── conectar-moto-server.ps1    # SSH pelo cabo USB ou pelo Wi-Fi
│   ├── gerenciar-shell-remoto.ps1  # Estado, reinício e senha do Web Shell
│   ├── publicar-api.ps1            # Testa, compila e publica a API no celular
│   ├── publicar-voz.ps1            # O mesmo para a assistente de voz
│   └── config.ps1                  # Lê config/miniserver.env
├── config/
│   ├── miniserver.env.example      # Única fonte de configuração
│   └── ssh_config.example          # Atalhos "moto" e "moto-host"
└── docs/
    ├── instalacao.md
    ├── api-saude.md
    ├── assistente-de-voz.md
    ├── diagnostico.md
    └── controle-total-lan.md
```

> Os scripts do celular usam caminhos absolutos do Termux e chamam uns aos outros. Mover um deles no aparelho quebra o boot, o job e o guardião.

No Ubuntu, as aplicações ficam em uma árvore que espelha a do meu laboratório local, reduzida ao que faz sentido em um servidor:

```text
~/AILaboratorio/
├── Programas/     apis, bots, sites, voz
├── Jogos/         minecraft
├── Hardware/      cópia de consulta dos scripts do guardião
├── Otimizacoes/   ajustes de JVM, swap e limites
├── Relatorios/    logs, saude
├── Backups/       mundos e configurações
└── Documentos/    runbooks
```

---

## Como reproduzir

O passo a passo completo, com os ajustes do Android, está em [`docs/instalacao.md`](docs/instalacao.md). Em resumo:

1. Instale no celular os builds **debug do GitHub** de Termux, Termux:API e Termux:Boot. O guardião depende do `run-as`, que não funciona com a versão do F-Droid.
2. Afrouxe os limites de segundo plano do Android por ADB.
3. Prepare o Termux, o Ubuntu e o acesso SSH por chave.
4. Crie a sua configuração e copie os scripts:

```powershell
git clone https://github.com/LoselSpt/moto-g35-miniserver.git
cd moto-g35-miniserver
Copy-Item config\miniserver.env.example config\miniserver.env   # preencha com os seus valores

scp termux/*.sh moto-host:
scp termux/boot/*.sh moto-host:.termux/boot/
Select-String config\miniserver.env -Pattern '^MINISERVER_(IP|USER|TUNNEL|API|VOZ)=' | ForEach-Object Line |
    ssh moto-host "tr -d '\r' > ~/miniserver.env"
```

5. Com o cabo USB conectado, instale e inicie o guardião:

```powershell
powershell -ExecutionPolicy Bypass -File pc\religar-moto-server.ps1
```

---

## Operação no dia a dia

| Tarefa | Comando no PC |
| :--- | :--- |
| Entrar no Ubuntu | `ssh moto` |
| Entrar no Termux | `ssh moto-host` |
| Ver o estado dos serviços | `pc\gerenciar-shell-remoto.ps1` |
| Ver bateria, temperatura e memória | `curl.exe http://192.0.2.10:8080/saude`, com o IP do celular |
| Ensinar e ligar a assistente de voz | `http://192.0.2.10:8081` no navegador, com o IP do celular |
| Publicar uma versão nova da API ou da assistente | `pc\publicar-api.ps1` ou `pc\publicar-voz.ps1` |
| Reiniciar Web Shell e túnel | `pc\gerenciar-shell-remoto.ps1 -Reiniciar` |
| Trocar a senha do Web Shell | `pc\gerenciar-shell-remoto.ps1 -NovaSenha` |
| Religar tudo após um reinício | `pc\religar-moto-server.ps1` |
| Ler o log do guardião | `adb shell tail -n 20 /data/local/tmp/moto-guard.log` |

O comando de estado mostra, por exemplo:

```text
--- Servicos ativos ---
OK: sshd (PID 8894)
OK: ttyd (PID 8897)
OFF: cloudflared
OK: miniserver-api (PID 23407)
OK: miniserver-voz (PID 31326)
OK: server-watchdog.sh (PID 23071)
```

---

## Decisões técnicas

| Decisão | Motivo | Custo |
| :--- | :--- | :--- |
| Iniciar os serviços por `run-as`, fora do app | Eles sobrevivem quando o Android encerra o Termux | Exige builds depuráveis e deixa os serviços dependentes do `adbd` |
| `proot-distro` em vez de Docker ou `chroot` | Funciona sem root | Chamadas de sistema mais lentas e nenhum isolamento real |
| Watchdog em laço de shell | Não há `systemd` dentro do proot | Supervisão simples, sem ordem de partida nem dependências |
| API de saúde em Rust, no lugar de Java | A memória caiu de cerca de 90 para 5 MB, contando o proot | Sai do Java, minha linguagem principal |
| Modelo que transcreve a fala em um processo à parte, aberto só durante o pedido | Entende frases que ninguém gravou, sem nuvem, e a escuta continua com 11 MB de memória | Até 183 MB por alguns segundos e uns 2 s de espera |
| Heartbeat e PID em arquivo | Os scripts podem rodar várias vezes sem duplicar o guardião | A parada do guardião é notada em até 2 min pelo laço do app, ou em até 15 min pelo job |
| Um único `.env` para PC e celular | Nenhum dado real no Git e nenhum valor repetido no código | É preciso reenviar os valores ao celular quando eles mudam |
| `sshd` independente da configuração | Um erro no `.env` não tranca o acesso ao servidor | Nenhum relevante |

---

## Segurança

- **SSH por chave.** O guia de instalação desativa o login por senha depois que a chave é validada.
- **Senha do Web Shell só no celular.** Ela fica em `~/.ttyd_pass`, com modo 600. Na rede local o Web Shell usa HTTP sem TLS, então prefira o SSH.
- **Acesso externo por rede privada.** Pelo Tailscale, só os aparelhos da minha conta chegam ao servidor.
- **API sem senha, só de leitura.** Quem está na rede local ou no Tailscale consegue ver a bateria e a memória. Ela não passa pelo túnel público.
- **Assistente de voz sem senha.** Quem está na rede local ou no Tailscale consegue ver os últimos pedidos, ligar a escuta e comandar a TV. O som não sai do celular, e a página não devolve as gravações.
- **Túnel público desligado por padrão.** Com `MINISERVER_TUNNEL=1`, um terminal fica exposto à internet, protegido apenas por essa senha.
- **ADB por Wi-Fi só em rede confiável.** A porta 5555 exige uma chave autorizada no aparelho, mas fica visível para a rede.
- **Termux depurável.** Quem tiver acesso ADB ao aparelho consegue agir como o Termux. É o preço do `run-as`.
- **Credencial na linha de comando do `ttyd`.** Outros processos do Termux e o usuário `shell` conseguem lê-la. Use uma senha exclusiva.

---

## Limitações conhecidas

- Depois de um reinício, o retorno automático depende do cabo USB e do PC ligado.
- Ainda não testei se o Tailscale volta sozinho depois de um reinício. Se não voltar, a opção de VPN sempre ativa do Android é o próximo passo.
- Reiniciar o `adbd`, por exemplo com `adb tcpip 5555`, derruba os serviços por alguns instantes.
- Com a API e a assistente no ar e o servidor ocioso, sobra cerca de 1,2 GiB de RAM. Cargas pesadas, como Java com banco de dados, disputam memória com o Android.
- A assistente de voz falha mais com a TV alta: com voz e TV no mesmo volume, acorda em 4 a 5 de cada 10 tentativas.
- Não há Docker, `systemd` nem portas abaixo de 1024.
- No Ubuntu, `uptime`, `top` e a carga do sistema mostram valores fixos criados pelo proot. A memória é real.
- Os testes cobrem minutos, não semanas. A estabilidade de longo prazo ainda não foi medida.

É um servidor para estudo, testes e serviços pessoais. Para produção, um mini PC ou uma VPS resolvem sem esta engenharia toda.

---

## Próximos passos

- [ ] Testar o Tailscale de outra rede e depois de um reinício do celular
- [ ] Conferir na TV um link do Spotify pedido por voz
- [ ] Guardar o histórico da API de saúde em um banco
- [ ] Medir a estabilidade por semanas

---

## Licença

Distribuído sob a licença [MIT](LICENSE).

---

## Autor

**João Vitor Santos de Souza**  
Desenvolvedor back-end · Java 17, Spring Boot 3, Python, SQL e Docker

[LinkedIn](https://www.linkedin.com/in/joaovitorss19/) · [Portfólio](https://www.portifoliolosel.dev/) · [GitHub](https://github.com/LoselSpt)
