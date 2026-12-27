# Pareia o Termux com a Depuracao sem fio do proprio celular (uma unica vez).
$cfg = & "$PSScriptRoot\config.ps1"
$adb = $cfg.Adb
$ssh = $cfg.Ssh
Write-Host 'No celular: Configuracoes > Sistema > Opcoes do desenvolvedor > Depuracao sem fio'
Write-Host '  > Parear o dispositivo com um codigo. Deixe a janela do codigo aberta.'
Read-Host 'Com o codigo na tela, aperte Enter' | Out-Null
$port = $null
foreach ($line in (& $adb mdns services)) { if ($line -match "_adb-tls-pairing\S*\s+$([regex]::Escape($cfg.Ip)):(\d+)") { $port = $Matches[1] } }
if (-not $port) { $port = Read-Host 'Porta mostrada na janela do codigo (numero depois dos dois-pontos)' }
$code = Read-Host 'Codigo de 6 digitos'
if ($port -notmatch '^\d{4,5}$' -or $code -notmatch '^\d{6}$') { Write-Host 'Porta ou codigo invalido.'; exit 1 }
& $ssh moto-host "adb pair 127.0.0.1:$port $code"
if ($LASTEXITCODE -ne 0) { Write-Host 'O pareamento falhou. Gere outro codigo e tente de novo.'; exit 1 }
Write-Host 'Testando a partida do guardiao (ate 1 minuto)...'
& $ssh moto-host '~/.termux/boot/start-guard.sh --once'
if ($LASTEXITCODE -eq 0) { Write-Host 'OK: o celular ja consegue iniciar o guardiao sozinho.' } else { Write-Host 'Pareou, mas o teste falhou. Veja ~/start-guard.log no celular.' }
