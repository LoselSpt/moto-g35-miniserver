# Verifica o mini server do Moto G35 e, se estiver fora do ar, religa em silencio.
# Pensado para rodar por Tarefa Agendada em segundo plano (sem janela).
# Log: autoreligar.log (na mesma pasta).
$log = Join-Path $PSScriptRoot 'autoreligar.log'

function Write-Log($m) { "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') $m" | Out-File -Append -Encoding utf8 $log }

# Sem janela, um erro de configuracao so aparece se for para o log.
try { $cfg = & "$PSScriptRoot\config.ps1" } catch { Write-Log "configuracao invalida: $_"; exit 1 }
$adb = $cfg.Adb
$ip  = $cfg.Ip
$ErrorActionPreference = 'SilentlyContinue'

# Mantem o log enxuto (ultimas 400 linhas quando passar de ~200 KB).
if ((Test-Path $log) -and ((Get-Item $log).Length -gt 200000)) {
    $tail = Get-Content $log -Tail 400
    Set-Content -Path $log -Value $tail -Encoding utf8
}

# 1) Ja esta no ar? (checa a porta do SSH via Wi-Fi)
$up = $false
try {
    $c = New-Object Net.Sockets.TcpClient
    $up = $c.ConnectAsync($ip, $cfg.SshPort).Wait(2500)
    $c.Close()
} catch { $up = $false }

if ($up) { Write-Log 'ok: servidor no ar, nada a fazer'; exit 0 }

# 2) Fora do ar: religa usando o script oficial (USB ou Wi-Fi), tudo no log.
Write-Log 'servidor fora do ar; religando...'

# 2a) Se houver cabo USB (apos um reinicio), reativa o ADB por Wi-Fi na porta da configuracao,
#     para o controle por scrcpy/ADB voltar sem cabo. So roda no caminho de falha,
#     porque reiniciar o adbd derruba o guardiao e os servicos.
try {
    # O @() garante um array: com um so aparelho, $usb[0] seria a primeira letra do serial.
    $usb = @((& $adb devices -l) | Where-Object { $_ -match '^(\S+)\s+device\s' -and $_ -notmatch ':\d+\s' -and $_ -match 'device:manila' })
    if ($usb -and $cfg.AdbPort) {
        $usbSerial = ($usb[0] -split '\s+')[0]
        & $adb -s $usbSerial tcpip $cfg.AdbPort 2>&1 | ForEach-Object { Write-Log "tcpip: $_" }
        Start-Sleep -Seconds 3
        & $adb connect "${ip}:$($cfg.AdbPort)" 2>&1 | ForEach-Object { Write-Log "connect: $_" }
    }
} catch { Write-Log "tcpip/connect falhou: $_" }

# 2b) Reinstala e inicia o guardiao.
try {
    & "$PSHOME\powershell.exe" -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden `
        -File (Join-Path $PSScriptRoot 'religar-moto-server.ps1') 2>&1 | ForEach-Object { Write-Log "religar: $_" }
    Write-Log "religar concluido (exit=$LASTEXITCODE)"
} catch {
    Write-Log "erro ao religar: $_"
}
