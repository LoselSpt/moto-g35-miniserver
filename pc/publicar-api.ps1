# Compila e testa a API de saude, envia o .jar ao celular e troca a versao em uso.
# Quem sobe a versao nova e o server-watchdog.sh, em ate 30 s.
$ErrorActionPreference = "Stop"
$cfg = & "$PSScriptRoot\config.ps1"
$scp = Join-Path (Split-Path $cfg.Ssh) 'scp.exe'
$api = (Resolve-Path "$PSScriptRoot\..\api").Path

Write-Host "Compilando e testando..."
& "$api\mvnw.cmd" -q -f "$api\pom.xml" verify
if ($LASTEXITCODE -ne 0) { throw "A compilacao ou os testes falharam. Nada foi enviado ao celular." }

Write-Host "Enviando ao celular..."
& $scp -q "$api\target\miniserver-api.jar" moto-host:miniserver-api.jar.novo
if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel enviar o .jar por SSH." }

# O .jar fica dentro do Ubuntu, por isso a copia final passa pelo proot-distro.
& $cfg.Ssh moto-host 'set -e; . ~/miniserver.env; proot-distro login ubuntu --user $MINISERVER_USER -- install -D -m 644 ~/miniserver-api.jar.novo $MINISERVER_API_JAR; rm ~/miniserver-api.jar.novo; pkill -f ''^java .*miniserver-api\.jar'' || true'
if ($LASTEXITCODE -ne 0) { throw "O celular nao aceitou o .jar. Confira MINISERVER_API_JAR em ~/miniserver.env." }

Write-Host "Esperando a API responder (ate 90 s)..."
$limite = (Get-Date).AddSeconds(90)
while ((Get-Date) -lt $limite) {
    try {
        Invoke-RestMethod "http://$($cfg.Ip):8080/saude" -TimeoutSec 15 | ConvertTo-Json
        exit 0
    } catch {
        Start-Sleep -Seconds 3
    }
}
throw "A API nao respondeu. Veja o motivo em ~/api.log, no Termux."
