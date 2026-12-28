# Testa e compila a API de saude, envia o programa ao celular e troca a versao em uso.
# Quem sobe a versao nova e o server-watchdog.sh, em ate 30 s.
$ErrorActionPreference = "Stop"
$cfg = & "$PSScriptRoot\config.ps1"
$scp = Join-Path (Split-Path $cfg.Ssh) 'scp.exe'
$alvo = 'aarch64-unknown-linux-musl'
if (-not $cfg.ApiPort) { throw 'Preencha MINISERVER_API_PORT em config\miniserver.env.' }

# O cargo le a configuracao do projeto a partir da pasta atual.
Push-Location "$PSScriptRoot\..\api"
try {
    Write-Host "Testando e compilando..."
    cargo test --quiet
    if ($LASTEXITCODE -ne 0) { throw "Os testes falharam. Nada foi enviado ao celular." }
    cargo build --quiet --release --target $alvo
    if ($LASTEXITCODE -ne 0) { throw "A compilacao falhou. Nada foi enviado ao celular." }

    Write-Host "Enviando ao celular..."
    & $scp -q "target\$alvo\release\miniserver-api" moto-host:miniserver-api.novo
    if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel enviar a API por SSH." }
} finally {
    Pop-Location
}

# A API fica dentro do Ubuntu, por isso a copia final passa pelo proot-distro.
& $cfg.Ssh moto-host 'set -e; . ~/miniserver.env; proot-distro login ubuntu --user $MINISERVER_USER -- install -D -m 755 ~/miniserver-api.novo $MINISERVER_API; rm ~/miniserver-api.novo; pkill -f ''^[^ ]*/miniserver-api$'' || true'
if ($LASTEXITCODE -ne 0) { throw "O celular nao aceitou a API. Confira MINISERVER_API em ~/miniserver.env." }

Write-Host "Esperando a API responder (ate 90 s)..."
$limite = (Get-Date).AddSeconds(90)
while ((Get-Date) -lt $limite) {
    try {
        Invoke-RestMethod "http://$($cfg.Ip):$($cfg.ApiPort)/saude" -TimeoutSec 15 | ConvertTo-Json
        exit 0
    } catch {
        Start-Sleep -Seconds 3
    }
}
throw "A API nao respondeu. Veja o motivo em ~/api.log, no Termux."
