# Instalação

Do Moto G35 5G com Android 15 até o servidor com o guardião ativo. Os comandos em PowerShell rodam no PC, a partir da raiz do repositório. Os comandos em Bash rodam no Termux.

Troque `usuario`, `PORTA_SSH` e o IP de exemplo `192.0.2.10` pelos seus valores.

> **Use os builds debug do GitHub.** O guardião depende do `run-as`, que só funciona com apps depuráveis. A versão do F-Droid não serve, e as duas não podem ser misturadas, porque as assinaturas são diferentes.

## 1. Preparar o PC

Requisitos: Windows com PowerShell 5.1, cliente OpenSSH e [platform-tools](https://developer.android.com/tools/releases/platform-tools) (`adb`).

```powershell
git clone https://github.com/LoselSpt/moto-g35-miniserver.git
cd moto-g35-miniserver
ssh-keygen -t ed25519 -f "$env:USERPROFILE\.ssh\id_ed25519_miniserver"
Copy-Item config\miniserver.env.example config\miniserver.env
notepad config\miniserver.env
```

No `miniserver.env`, escolha uma porta livre para cada serviço. `PORTA_SSH`, neste guia, é o valor de `MINISERVER_SSH_PORT`.

Depois, copie os blocos de `config/ssh_config.example` para `~/.ssh/config`, com o seu IP, usuário e chave.

## 2. Instalar os apps no celular

Ative a **Depuração USB** nas opções do desenvolvedor, conecte o cabo e instale:

- [Termux 0.118.3](https://github.com/termux/termux-app/releases/tag/v0.118.3)
- [Termux:API 0.54.1](https://github.com/termux/termux-api/releases/tag/v0.54.1)
- [Termux:Boot 0.8.1](https://github.com/termux/termux-boot/releases/tag/v0.8.1)

```powershell
adb install termux-app_v0.118.3+github-debug_arm64-v8a.apk
adb install termux-api-app_v0.54.1+github.debug.apk
adb install termux-boot-app_v0.8.1+github.debug.apk
```

Abra o Termux e o Termux:Boot uma vez, para que o Android libere a execução no boot.

Como o celular vai ficar sempre na tomada, limite a carga a 80%. Neste aparelho a opção não aparece no menu de bateria, mas a tela abre por este comando:

```powershell
adb shell am start -a android.settings.ADAPTIVE_BATTERY_OPTIMISED_CHARGING_ENABLED
```

Ligue **Usar a Proteção contra sobrecarga**. Uma vez por semana, o Android ainda carrega até 100% para calibrar a bateria.

## 3. Afrouxar os limites do Android

```powershell
# Não encerrar nem congelar processos em segundo plano
adb shell device_config set_sync_disabled_for_tests persistent
adb shell device_config put activity_manager max_phantom_processes 2147483647
adb shell settings put global settings_enable_monitor_phantom_procs false
adb shell settings put global cached_apps_freezer disabled
adb shell settings put global adaptive_battery_management_enabled 0

# Tirar o Termux e os complementos da economia de bateria
foreach ($p in 'com.termux', 'com.termux.api', 'com.termux.boot') {
    adb shell dumpsys deviceidle whitelist +$p
    adb shell cmd appops set $p RUN_ANY_IN_BACKGROUND allow
    adb shell am set-standby-bucket $p active
}
```

## 4. Preparar o Termux e o SSH

No celular, dentro do Termux:

```bash
pkg update && pkg upgrade
pkg install openssh proot-distro ttyd cloudflared android-tools termux-api python
mkdir -p ~/.termux/boot
passwd   # senha provisória, só para enviar a chave
sshd -p PORTA_SSH
```

No PC, envie a chave pública e teste:

```powershell
Get-Content "$env:USERPROFILE\.ssh\id_ed25519_miniserver.pub" |
    ssh -p PORTA_SSH 192.0.2.10 "mkdir -p ~/.ssh && tr -d '\r' >> ~/.ssh/authorized_keys"
ssh moto-host 'echo conectado'
```

## 5. Instalar o Ubuntu

No Termux (`ssh moto-host`). O usuário criado aqui deve ser o mesmo de `MINISERVER_USER`:

```bash
proot-distro install ubuntu
proot-distro login ubuntu -- bash -c 'apt-get update && apt-get install -y ca-certificates curl git htop tmux procps iproute2 sudo'
proot-distro login ubuntu -- useradd -m -s /bin/bash -G sudo usuario
proot-distro login ubuntu -- passwd usuario
```

Crie a árvore de pastas do servidor:

```bash
proot-distro login ubuntu --user usuario -- bash -c \
  'mkdir -p ~/AILaboratorio/{Programas/{apis,bots,sites},Jogos/minecraft,Hardware,Otimizacoes,Relatorios/{logs,saude},Backups,Documentos/runbooks}'
```

> O `PATH` do Ubuntu inclui o `bin` do Termux no fim. Sem o `python3-pip` instalado no Ubuntu, por exemplo, `pip3` chama o do Termux.

## 6. Copiar os scripts e a configuração

```powershell
scp termux/*.sh moto-host:
scp termux/boot/*.sh moto-host:.termux/boot/
Select-String config\miniserver.env -Pattern '^MINISERVER_(IP|USER|TUNNEL|API|VOZ|(SSH|SHELL|API|VOZ)_PORT)=' | ForEach-Object Line |
    ssh moto-host "tr -d '\r' > ~/miniserver.env"
ssh moto-host 'chmod 600 ~/miniserver.env; chmod 700 ~/*.sh ~/.termux/boot/*.sh'
```

O celular só precisa dessas linhas da configuração. A chave, o caminho do `adb` e a porta dele ficam no PC.

Se a execução de scripts estiver bloqueada no PowerShell, libere só na janela atual e defina a senha do Web Shell:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\pc\gerenciar-shell-remoto.ps1 -NovaSenha
```

## 7. Iniciar o guardião

Com o cabo USB conectado:

```powershell
.\pc\religar-moto-server.ps1
```

A última linha deve ser `OK: servidor no ar em 192.0.2.10:PORTA_SSH`.

## 8. Recuperação pelo próprio celular

**ADB local.** Ligue a **Depuração sem fio** e pareie o celular com ele mesmo, uma única vez:

```powershell
.\pc\parear-guardiao.ps1
```

**Shizuku (opcional).** Instale o [Shizuku](https://github.com/RikkaApps/Shizuku/releases), inicie-o e autorize **somente o Termux**. Pela opção de uso em apps de terminal, exporte `rish` e `rish_shizuku.dex` para a pasta inicial do Termux e ajuste as permissões:

```bash
chmod 700 ~/rish && chmod 400 ~/rish_shizuku.dex
```

**Job periódico.** Agende a checagem a cada 15 minutos, no Termux:

```bash
termux-job-scheduler --job-id 4242 --script ~/guard-job.sh --period-ms 900000 \
  --persisted true --battery-not-low false --network any
```

## 9. Recuperação pelo PC

Registre a tarefa que confere o servidor a cada hora, sem abrir janela. O PowerShell precisa estar como administrador:

```powershell
$script = (Resolve-Path .\pc\autoreligar.ps1).Path
$acao = New-ScheduledTaskAction -Execute "$PSHOME\powershell.exe" `
    -Argument "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$script`""
$gatilho = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(2) `
    -RepetitionInterval (New-TimeSpan -Hours 1) -RepetitionDuration (New-TimeSpan -Days 3650)
$conta = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType S4U -RunLevel Limited
$opcoes = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -StartWhenAvailable -MultipleInstances IgnoreNew -ExecutionTimeLimit (New-TimeSpan -Minutes 10)
Register-ScheduledTask -TaskName 'MotoG35-AutoReligar' -Action $acao -Trigger $gatilho -Principal $conta -Settings $opcoes
```

O resultado de cada execução fica em `pc\autoreligar.log`.

## 10. Fechar o SSH só com chave

Depois de confirmar que `ssh moto-host` entra sem pedir senha, desative o login por senha, no Termux:

```bash
printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\n' > $PREFIX/etc/ssh/sshd_config.d/10-somente-chave.conf
sshd -T | grep -i passwordauthentication   # deve mostrar "no"
pkill -x sshd                              # o watchdog sobe de novo em até 30 s
```

## 11. Acesso de fora de casa

Com o [Tailscale](https://tailscale.com/download), o celular e o PC ficam em uma rede privada. Nenhuma porta é aberta no roteador, e o Web Shell não fica exposto na internet.

1. Instale o Tailscale no celular e no PC.
2. No celular, abra o app e toque em **Log in**. Se o aparelho não tiver navegador, a página de login não abre. Pegue o link no log e abra no PC:

   ```powershell
   adb logcat -d | Select-String 'AuthURL is (https://\S+)' | Select-Object -Last 1 | ForEach-Object { $_.Matches[0].Groups[1].Value }
   ```

3. No PC, rode `tailscale login` e entre com a mesma conta.
4. Tire o Tailscale da economia de bateria, como os outros apps:

   ```powershell
   adb shell dumpsys deviceidle whitelist +com.tailscale.ipn
   adb shell cmd appops set com.tailscale.ipn RUN_ANY_IN_BACKGROUND allow
   adb shell am set-standby-bucket com.tailscale.ipn active
   ```

De qualquer lugar, troque só o endereço pelo nome do celular no Tailscale:

```powershell
ssh -o HostName=moto-g35-5g moto
```

### Túnel público (opcional)

Para abrir o Web Shell em um aparelho sem Tailscale, ligue o túnel da Cloudflare, no Termux:

```bash
sed -i 's/^MINISERVER_TUNNEL=.*/MINISERVER_TUNNEL=1/' ~/miniserver.env
kill "$(cat ~/.watchdog.pid)"   # o guardião sobe o watchdog de novo, já com o valor novo
```

O `status-remote.sh` mostra o endereço. Para desligar, volte o valor para `0`, repita o `kill` e rode `pkill -x cloudflared`.

## 12. API de saúde (opcional)

Uma API em Rust informa bateria, temperatura e memória do celular. Para publicar, siga [`api-saude.md`](api-saude.md#publicar).

## 13. Assistente de voz (opcional)

Uma assistente treinada com a sua voz controla uma TV Roku. Para instalar, siga [`assistente-de-voz.md`](assistente-de-voz.md#instalar).

## 14. Conferir

```powershell
.\pc\gerenciar-shell-remoto.ps1
```

`sshd`, `ttyd` e `server-watchdog.sh` devem aparecer como `OK`. O `cloudflared` só aparece ligado com `MINISERVER_TUNNEL=1`. A API aparece depois do passo 12, e a assistente, depois do 13.
