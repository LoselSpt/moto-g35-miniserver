# Abre o Ubuntu do mini server por SSH. Prefere o cabo USB (tunel do adb) e cai para o Wi-Fi.
param(
    [string]$HostIp = "",
    [int]$Port = 0,
    [switch]$TermuxShell
)

$ErrorActionPreference = "Stop"

$cfg = & "$PSScriptRoot\config.ps1"
$adb = $cfg.Adb
if (-not $Port) { $Port = $cfg.SshPort }

if (-not (Test-Path -LiteralPath $cfg.SshKey)) {
    throw "Chave SSH nao encontrada em: $($cfg.SshKey)"
}

if ([string]::IsNullOrWhiteSpace($HostIp)) {
    $usbSerial = $null
    if (Get-Command $adb -ErrorAction SilentlyContinue) {
        # Sem redirecionar o stderr: com ErrorActionPreference Stop, o aviso de
        # "daemon not running" do adb viraria um erro fatal no PowerShell 5.1.
        foreach ($line in (& $adb devices)) {
            if ($line -match '^([^\s:]+)\s+device$') {
                $usbSerial = $Matches[1]
                break
            }
        }
    }

    if ($usbSerial) {
        Write-Host "Moto G35 detectado via USB-C ($usbSerial). Criando tunel 127.0.0.1:$Port -> device:$Port..."
        & $adb -s $usbSerial forward "tcp:$Port" "tcp:$Port" | Out-Null
        if ($LASTEXITCODE -eq 0) {
            $targetHost = "127.0.0.1"
        } else {
            Write-Host "Falha no adb forward; usando fallback Wi-Fi ($($cfg.Ip))..."
            $targetHost = $cfg.Ip
        }
    } else {
        Write-Host "Nenhum cabo USB-C ADB ativo; conectando direto pelo Wi-Fi ($($cfg.Ip))..."
        $targetHost = $cfg.Ip
    }
} else {
    $targetHost = $HostIp
}

$sshArgs = @(
    "-t",
    "-p", "$Port",
    "-i", $cfg.SshKey,
    "-o", "StrictHostKeyChecking=accept-new",
    $targetHost
)

if (-not $TermuxShell) {
    $sshArgs += "proot-distro login ubuntu --user $($cfg.User) -- tmux new-session -A -s main"
}

Write-Host "Conectando em ${targetHost}:${Port}..."
& $cfg.Ssh @sshArgs
