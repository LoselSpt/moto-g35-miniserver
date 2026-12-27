# API de saúde

Uma API pequena em Java 17 e Spring Boot 3 que roda dentro do próprio celular e informa bateria, temperatura e memória. É a primeira aplicação publicada no mini server e serve de modelo para as próximas: o caminho do código até o aparelho já está pronto.

## Contrato

`GET /saude`, na porta 8080:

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

## Como funciona

| Classe | Papel |
| :--- | :--- |
| `SaudeController` | Atende o `GET /saude`. |
| `SaudeService` | Junta as leituras e reaproveita a última por 30 s. |
| `LeitorBateria` | Executa o `termux-battery-status` e converte o JSON dele. |
| `LeitorMemoria` | Lê `/proc/meminfo`. |

O `server-watchdog.sh` mantém a API no ar: confere a cada 30 s e sobe de novo se ela cair.

## Decisões

| Decisão | Motivo |
| :--- | :--- |
| Ler a bateria pelo Termux:API | Sem root, o Android não libera `/sys/class/power_supply` para os apps. |
| Reaproveitar a leitura por 30 s | Cada leitura leva de 2 a 3 s e abre um processo. Com a leitura pronta, a resposta sai em cerca de 15 ms. |
| Limite de 10 s, encerrando também os processos filhos | O comando é um script que abre outro processo. Sem isso, uma leitura travada ficaria presa no celular. |
| Não informar carga nem tempo ligado | O proot-distro troca `/proc/loadavg`, `/proc/uptime` e `/proc/stat` por cópias fixas. Os números pareceriam reais, mas nunca mudam. |
| `-Xmx96m`, `SerialGC` e só o compilador C1 | A API passou de 158 para menos de 120 MB no aparelho e sobe em cerca de 5 s. |
| Spring Boot 3.5, com Tomcat, Jackson e Log4j atualizados à parte | É a linha que uso hoje, mas o suporte gratuito dela terminou em junho de 2026. Essas três bibliotecas têm correções de segurança que ela não recebeu. |
| Sem senha | Os dados não são sensíveis, a API só lê, e ela não passa pelo túnel público. Quem está na rede local ou no Tailscale consegue consultar. |

## Publicar

1. Instale o Java no Ubuntu do celular, a partir do Termux:

   ```bash
   proot-distro login ubuntu -- apt install -y --no-install-recommends openjdk-17-jre-headless
   ```

2. Preencha `MINISERVER_API_JAR` em `config\miniserver.env` e reenvie a configuração, como no passo 6 da [instalação](instalacao.md#6-copiar-os-scripts-e-a-configuração). Depois, reinicie o watchdog para ele ler o valor novo:

   ```powershell
   ssh moto-host 'kill $(cat ~/.watchdog.pid)'   # o guardião sobe outro em até 15 s
   ```

3. Com o JDK 17 no PC, compile, teste e publique:

   ```powershell
   .\pc\publicar-api.ps1
   ```

O script termina mostrando a resposta da API. Para as próximas versões, basta repetir o passo 3. Se os testes falharem, nada é enviado e a versão em uso continua no ar.

## Testar no PC

```powershell
cd api
.\mvnw.cmd verify
```

Os testes não precisam do celular: um programa de apoio imita o Termux:API, inclusive quando ele trava ou não responde.

## Etapas

- [x] `GET /saude` com bateria, temperatura e memória
- [x] API mantida no ar pelo watchdog
- [x] Publicação com um comando
- [ ] Guardar o histórico das leituras em um banco
- [ ] Receber leituras de NFC pela mesma API
- [ ] Migrar para o Spring Boot 4, que recebe correções gratuitas. As falhas conhecidas que restam na linha 3.5 estão em recursos que esta API não usa
