# Mostra o estado dos servicos do mini server e administra o Web Shell.
param(
    [switch]$VerSenha,
    [switch]$NovaSenha,
    [switch]$Reiniciar
)

$ErrorActionPreference = "Stop"
$ssh = (& "$PSScriptRoot\config.ps1").Ssh

if ($VerSenha) {
    & $ssh moto-host '~/status-remote.sh --pass'
    exit $LASTEXITCODE
}

if ($NovaSenha) {
    # Pedida no prompt para nao ficar no historico do PowerShell.
    $digitada = Read-Host 'Nova senha do Web Shell' -AsSecureString
    $senha = (New-Object Net.NetworkCredential('', $digitada)).Password
    if ($senha -notmatch '^[^:\s'']+$') {
        throw "A senha nao pode ser vazia nem ter dois-pontos, espacos ou aspas simples."
    }
    $b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($senha))
    & $ssh moto-host "printf %s $b64 | base64 -d > ~/.ttyd_pass && chmod 600 ~/.ttyd_pass && { pkill -x ttyd; sleep 1; ~/start-remote-shells.sh; echo SENHA_ATUALIZADA; }"
    exit $LASTEXITCODE
}

if ($Reiniciar) {
    # Quem sobe os dois de volta e o server-watchdog.sh, que confere a cada 30 s.
    Write-Host "Reiniciando ttyd e cloudflared no Moto G35 5G (ate 35 s)..."
    & $ssh moto-host 'pkill -x ttyd; pkill -x cloudflared; sleep 1; rm -f ~/cloudflared.log; ~/start-remote-shells.sh; sleep 33'
}

Write-Host "=== STATUS DO SHELL REMOTO (MOTO G35 5G) ==="
& $ssh moto-host '~/status-remote.sh'
