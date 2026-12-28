# API de saúde

Uma API pequena em Rust que roda dentro do próprio celular e informa bateria, temperatura e memória. É a primeira aplicação publicada no mini server e serve de modelo para as próximas: o caminho do código até o aparelho já está pronto.

## Contrato

`GET /saude`, na porta definida em `MINISERVER_API_PORT`:

```json
{
  "medidoEm": "2026-12-27T12:12:59Z",
  "bateria": {
    "percentual": 100,
    "temperaturaCelsius": 31.9,
    "estado": "FULL",
    "naTomada": true
  },
  "memoria": {
    "totalMb": 3383,
    "disponivelMb": 1393
  }
}
```

| Campo | Significado |
| :--- | :--- |
| `medidoEm` | Hora da leitura, em UTC. A mesma leitura é devolvida por até 30 s. |
| `bateria.estado` | Valor do Android: `CHARGING`, `DISCHARGING`, `FULL`, `NOT_CHARGING` ou `UNKNOWN`. |
| `memoria.disponivelMb` | O que ainda pode ser usado sem recorrer ao swap (`MemAvailable`). |

Se uma das medidas não puder ser lida, ela vem como `null` e a outra continua na resposta. O motivo fica em `~/api.log`, no Termux.

## De Java para Rust

A primeira versão era em Java 17 com Spring Boot 3 e está no [PR nº 1](https://github.com/LoselSpt/moto-g35-miniserver/pull/1). Refiz em Rust para sobrar mais memória para os próximos serviços. O endereço e o JSON são os mesmos, então nada muda para quem consulta.

| Medido no aparelho | Java e Spring Boot | Rust |
| :--- | :--- | :--- |
| Memória da API | 87 a 118 MB | 1,2 MB |
| Memória do proot que a hospeda | 3 MB | 4 MB |
| Tempo para subir | cerca de 5 s | 0,6 s |
| Espaço em disco | 223 MB, contando o Java | 1,2 MB |

## Como funciona

| Arquivo | Papel |
| :--- | :--- |
| `main.rs` | Abre a porta que o watchdog passa em `PORT`. |
| `saude.rs` | Atende o `GET /saude`, junta as leituras e reaproveita a última por 30 s. |
| `bateria.rs` | Executa o `termux-battery-status` e converte o JSON dele. |
| `memoria.rs` | Lê `/proc/meminfo`. |

O `server-watchdog.sh` mantém a API no ar: confere a cada 30 s e sobe de novo se ela cair.

## Decisões

| Decisão | Motivo |
| :--- | :--- |
| Um arquivo só, com a biblioteca C (musl) embutida | Não há nada para instalar no Ubuntu, e o Windows compila para o celular sem o NDK do Android. |
| Rodar no Ubuntu, e não direto no Termux | O Termux abre os programas pelo carregador do Android, que recusa esse tipo de arquivo com `unexpected e_type: 2`. O proot tem o próprio carregador. |
| Uma thread só | Basta para consultas esporádicas e poupa memória. |
| Ler a bateria pelo Termux:API | Sem root, o Android não libera `/sys/class/power_supply` para os apps. |
| Reaproveitar a leitura por 30 s | Cada leitura leva de 2 a 3 s e abre um processo. Com a leitura pronta, a resposta sai em poucos milissegundos. |
| Terminar a leitura mesmo se o cliente desistir | Um monitor com limite de 1 ou 2 s desiste antes do fim. Como a leitura fica guardada, a consulta seguinte é respondida na hora. |
| Limite de 10 s, encerrando também os processos filhos | O comando é um script que abre outro processo. Sem isso, uma leitura travada ficaria presa no celular. |
| Não informar carga nem tempo ligado | O proot-distro troca `/proc/loadavg`, `/proc/uptime` e `/proc/stat` por cópias fixas. Os números pareceriam reais, mas nunca mudam. |
| Sem senha | Os dados não são sensíveis, a API só lê, e ela não passa pelo túnel público. Quem está na rede local ou no Tailscale consegue consultar. |

## Publicar

1. Instale o [Rust](https://rustup.rs) no PC. No Windows, aceite também o compilador da Microsoft que o instalador oferece, porque os testes rodam no PC.

2. Preencha `MINISERVER_API` e `MINISERVER_API_PORT` em `config\miniserver.env` e reenvie a configuração, como no passo 6 da [instalação](instalacao.md#6-copiar-os-scripts-e-a-configuração). Depois, reinicie o watchdog para ele ler o valor novo:

   ```powershell
   ssh moto-host 'kill $(cat ~/.watchdog.pid)'   # o guardião sobe outro em até 15 s
   ```

3. Teste, compile e publique:

   ```powershell
   .\pc\publicar-api.ps1
   ```

O script termina mostrando a resposta da API. Para as próximas versões, basta repetir o passo 3. Se os testes falharem, nada é enviado e a versão em uso continua no ar.

## Testar no PC

```powershell
cd api
cargo test
```

Os testes não precisam do celular: comandos do sistema imitam o Termux:API, inclusive quando ele trava ou não responde. Um deles, que confere se os processos filhos foram encerrados, só roda em Linux.

Para abrir a API no PC, defina uma porta livre com `$env:PORT` e use `cargo run`. No Windows, as duas medidas vêm como `null`, porque dependem do celular.

## Etapas

- [x] `GET /saude` com bateria, temperatura e memória
- [x] API mantida no ar pelo watchdog
- [x] Publicação com um comando
- [x] Troca de Java por Rust, para gastar menos memória
- [ ] Guardar o histórico das leituras em um banco
- [ ] Receber leituras de NFC pela mesma API
