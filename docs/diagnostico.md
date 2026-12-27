# Diagnóstico: por que o servidor caía

Registro da investigação feita em 27/12/2026, do sintoma à solução. Os trechos de log são reais; só os identificadores do aparelho foram removidos.

## 1. Sintoma

SSH e Web Shell paravam de responder minutos depois de a tela apagar. O celular continuava na rede e acessível por ADB. Quem morria era o Termux, não o aparelho.

## 2. Quem encerrava o app

O `logcat` registra o motivo de cada encerramento:

```text
05:54:21 am_kill : [0,16420,com.termux,500,Watermark Pressure,107756]
05:54:33 am_kill : [0,16744,com.termux,500,Watermark Pressure,106600]
05:55:00 am_kill : [0,16826,com.termux,500,MemAvailable,106876]
```

Três evidências ligam esses motivos ao `MemoryCleanFeature`, um componente da Unisoc:

- A thread que emitia os encerramentos se chama `MemoryCleanFeat` e vive dentro do `system_server`.
- Os textos `Watermark Pressure` e `MemAvailable` aparecem em `/system_ext/framework/unipnp-features.jar`, junto da classe `com.unipnp.feature.memory.MemoryCleanFeature`.
- No `logcat` analisado, 22 encerramentos tinham esses dois motivos: 21 do Termux e dos complementos, 1 do Shizuku.

## 3. Por que ele agia tanto

O arquivo `/product/etc/unipnp/UniFeature.xml` define um perfil por quantidade de RAM. O perfil em uso é o de 4 GB:

```xml
<item id="4096M">
    <emergencyMemory>400</emergencyMemory>
    <fsMemory>800 1000 1400 1700 2000</fsMemory>
    <bgPkgLimit>10</bgPkgLimit>
</item>
```

A leitura mais provável é que `fsMemory` liste faixas de memória disponível em MB. Com o servidor ocioso, o aparelho tem cerca de 1,4 GB disponíveis, ou seja, vive dentro dessas faixas. O componente tem uma lista de exceções (`no_kill_white_list`), mas ela não pode ser alterada sem root.

## 4. O que não resolveu

| Tentativa | Resultado |
| :--- | :--- |
| Afrouxar os limites do Android (Doze, bateria adaptativa, processos filhos, congelamento de apps) | Mantido, porque evita os encerramentos comuns. O limpador da Unisoc ignora esses ajustes. |
| Ter root | `fastboot oem get_unlock_data` responde `unknown commands`: o bootloader não implementa o desbloqueio. Contornar a trava com exploit ficou fora do escopo. |
| Desligar o limpador pelo `dumpsys` | `dumpsys unipnp -a MemoryCleanFeature disable` roda sem erro, mas o estado continua `enabled: true`. |
| Desligar o limpador por propriedade | `setprop ro.unipnp.switch 0` é negado. |
| Congelar o pacote do limpador | Não existe pacote separado: ele roda dentro do `system_server`. |
| Confiar só no Termux:Boot | O Termux foi encerrado ainda durante a inicialização, por `Watermark Pressure`. |
| Iniciar o Shizuku no boot | Na versão testada, a opção de iniciar com o sistema exigia root. A alternativa depende da depuração sem fio, que volta desligada após o reinício. |
| Ligar o ADB por Wi-Fi de dentro do celular | `setprop service.adb.tcp.port` e `ctl.restart adbd` são negados, mesmo como `shell`. |

## 5. A solução: sair do cgroup do app

Se não dá para impedir o limpador de encerrar o Termux, o servidor não pode depender do Termux.

Quando o Android encerra um app, ele mata os processos do cgroup daquele app. O guardião roda como `shell`, fora do Termux, e usa `run-as com.termux` para iniciar os serviços. Eles continuam com o usuário e os arquivos do Termux, mas nascem no cgroup do `adbd`:

```text
start-guard.sh (iniciado pelo app)   0::/uid_<app>/pid_4147
server-watchdog.sh                   0::/uid_0/pid_8692
sshd, ttyd, cloudflared              0::/uid_0/pid_8692
```

Um detalhe do boot: o watchdog iniciado pelo Termux:Boot nasce no cgroup do app e morreria com ele. Por isso o `guard-start.sh` confere o cgroup do watchdog e, se for o do app, troca por um externo:

```text
06:58:48 servidor: watchdog do app substituido
```

## 6. Validação

**Tela apagada por 15 minutos.** Uma checagem por minuto em SSH e Web Shell, sem nenhuma falha em 15. No mesmo período, o guardião registrou 7 encerramentos do Termux:

```text
05:48:40 Termux morto; recriando servico/wake-lock
05:52:35 Termux morto; recriando servico/wake-lock
05:52:53 Termux morto; recriando servico/wake-lock
05:54:27 Termux morto; recriando servico/wake-lock
05:54:44 Termux morto; recriando servico/wake-lock
05:55:00 Termux morto; recriando servico/wake-lock
05:56:36 Termux morto; recriando servico/wake-lock
```

**Encerramento forçado.** Nem `kill -9` com o Termux restrito nem `am force-stop com.termux` derrubaram os serviços.

**Log completo.** Entre 05:40 e 07:19, o guardião registrou o Termux morto 27 vezes. Os serviços só reiniciaram quando o próprio guardião foi iniciado ou trocou um watchdog antigo, nunca por causa de um encerramento do Termux.

**Reinício do `adbd`.** Ao ativar o ADB por Wi-Fi com `adb tcpip 5555`, o guardião e os serviços caíram. O `start-guard.sh` os religou pelo ADB local cerca de 1 min e meio depois.

## 7. O que continua em aberto

- **Reinício do celular.** O retorno sem intervenção depende do cabo USB e da tarefa agendada no PC. Essa tarefa foi testada com `adb` simulado; ela ainda não enfrentou uma queda real.
- **Dependência do `adbd`.** O isolamento que protege os serviços do limpador também os prende ao ciclo de vida do `adbd`.
- **Longo prazo.** Os testes cobrem minutos. Falta medir semanas de operação.
