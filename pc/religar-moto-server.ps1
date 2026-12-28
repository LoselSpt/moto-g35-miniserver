# Religa o mini server do Moto G35 e reinstala o guardiao (usar apos reiniciar o celular).
# Requer depuracao USB (cabo) ou depuracao sem fio ativa no celular.
$cfg = & "$PSScriptRoot\config.ps1"
$adb = $cfg.Adb
$ip  = $cfg.Ip
$guardStart = Join-Path $PSScriptRoot '..\termux\guard-start.sh'
$motoGuard  = Join-Path $PSScriptRoot '..\android\moto-guard.sh'

function Get-MotoSerial {
    foreach ($line in (& $adb devices -l)) {
        if ($line -match '^(\S+)\s+device\s.*device:manila') { return $Matches[1] }
    }
}

$serial = Get-MotoSerial
if (-not $serial) {
    foreach ($line in (& $adb mdns services)) {
        if ($line -match "_adb-tls-connect\S*\s+($([regex]::Escape($ip)):\d+)") { & $adb connect $Matches[1] | Out-Null }
    }
    Start-Sleep -Seconds 2
    $serial = Get-MotoSerial
}
if (-not $serial) {
    Write-Host 'Moto G35 nao encontrado. Conecte o cabo USB ou ative a Depuracao sem fio e rode de novo.'
    exit 1
}

Write-Host "Moto G35: $serial"
& $adb -s $serial push $guardStart $motoGuard /data/local/tmp/ | Out-Null
if ($LASTEXITCODE -ne 0) { Write-Host 'Falha ao copiar os scripts.'; exit 1 }
& $adb -s $serial shell 'cat /data/local/tmp/guard-start.sh | run-as com.termux sh -c ''cat > files/home/guard-start.sh && chmod 700 files/home/guard-start.sh'''
# Troca o guardiao que estiver rodando. Ele so sai quando termina a pausa em que esta, em ate 15 s. Os servicos nao param.
& $adb -s $serial shell 'G=$(cat /data/local/tmp/moto-guard.pid 2>/dev/null); if grep -qs moto-guard /proc/$G/cmdline; then kill $G; i=0; while [ -d /proc/$G ] && [ $i -lt 20 ]; do sleep 1; i=$((i+1)); done; fi'
& $adb -s $serial shell '(setsid nohup sh /data/local/tmp/moto-guard.sh >/dev/null 2>&1 </dev/null &)'

$ok = $false
foreach ($i in 1..15) {
    Start-Sleep -Seconds 2
    $c = New-Object Net.Sockets.TcpClient
    try { $ok = $c.ConnectAsync($ip, $cfg.SshPort).Wait(1500) } catch { $ok = $false } finally { $c.Close() }
    if ($ok) { break }
}
& $adb -s $serial shell 'tail -n 5 /data/local/tmp/moto-guard.log'
if ($ok) { Write-Host "OK: servidor no ar em ${ip}:$($cfg.SshPort)" } else { Write-Host 'FALHA: SSH nao respondeu.'; exit 1 }
