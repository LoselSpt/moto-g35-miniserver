# Testa e compila a assistente de voz, envia tudo ao celular e troca a versao em uso.
# Na primeira vez, baixa os modelos e uma base de fala em portugues (250 MB) e monta o que o treino usa.
# Quem sobe a versao nova e o server-watchdog.sh, em ate 30 s.
$ErrorActionPreference = "Stop"
$cfg = & "$PSScriptRoot\config.ps1"
$scp = Join-Path (Split-Path $cfg.Ssh) 'scp.exe'
$alvo = 'aarch64-unknown-linux-musl'

function Get-Arquivo($Endereco, $Destino, $Soma) {
    if (-not (Test-Path -LiteralPath $Destino)) {
        Write-Host "Baixando $(Split-Path $Destino -Leaf)..."
        curl.exe -fL --progress-bar -o "$Destino.parte" $Endereco
        if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel baixar $Endereco." }
        Move-Item -LiteralPath "$Destino.parte" $Destino
    }
    if ((Get-FileHash -LiteralPath $Destino -Algorithm SHA256).Hash -ne $Soma) {
        throw "$Destino nao e o arquivo esperado. Apague-o e rode de novo."
    }
}

# O cargo le a configuracao do projeto a partir da pasta atual.
Push-Location "$PSScriptRoot\..\voz"
try {
    New-Item -ItemType Directory -Force modelos, target\fleurs | Out-Null
    $openWakeWord = 'https://github.com/dscripka/openWakeWord/releases/download/v0.5.1'
    Get-Arquivo "$openWakeWord/melspectrogram.onnx" modelos\melspectrogram.onnx 'ba2b0e0f8b7b875369a2c89cb13360ff53bac436f2895cced9f479fa65eb176f'
    Get-Arquivo "$openWakeWord/embedding_model.onnx" modelos\embedding_model.onnx '70d164290c1d095d1d4ee149bc5e00543250a7316b59f31d056cff7bd3075c1f'
    if (-not (Test-Path modelos\base-2.bin)) {
        Get-Arquivo 'https://huggingface.co/datasets/google/fleurs/resolve/main/data/pt_br/audio/dev.tar.gz' target\fleurs\dev.tar.gz '15f2a075859c3b6448e81c867f9c2a77694b3deab6b24ebc632de09bbf401838'
        Write-Host "Montando a base de fala..."
        tar.exe -xzf target\fleurs\dev.tar.gz -C target\fleurs
        if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel abrir a base de fala." }
        $env:VOZ_PASTA = '.'
        cargo run --quiet --release -- base target\fleurs\dev
        if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel montar a base de fala." }
    }
    # A base antiga nao serve mais. No celular, ela sai junto com a troca do programa.
    if (Test-Path modelos\base.bin) { Remove-Item modelos\base.bin }

    Write-Host "Testando e compilando..."
    cargo test --quiet
    if ($LASTEXITCODE -ne 0) { throw "Os testes falharam. Nada foi enviado ao celular." }
    cargo build --quiet --release --target $alvo
    if ($LASTEXITCODE -ne 0) { throw "A compilacao falhou. Nada foi enviado ao celular." }

    Write-Host "Enviando ao celular..."
    & $cfg.Ssh moto-host 'mkdir -p ~/miniserver-voz.novo'
    & $scp -q -r modelos "target\$alvo\release\miniserver-voz" ..\termux\microfone.c moto-host:miniserver-voz.novo/
    if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel enviar a assistente por SSH." }
} finally {
    Pop-Location
}

# O microfone so existe no Termux, e o resto fica dentro do Ubuntu. As gravacoes e os treinos ficam em "dados", ao lado
# do programa, e nao sao tocados.
& $cfg.Ssh moto-host 'set -e; . ~/miniserver.env; cd ~/miniserver-voz.novo; clang --target=aarch64-linux-android30 -O2 -s -o microfone microfone.c -laaudio; install -D -m 700 microfone ~/bin/microfone; ubuntu() { proot-distro login ubuntu --user $MINISERVER_USER -- $@; }; ubuntu install -D -m 644 -t ${MINISERVER_VOZ%/*}/modelos $PWD/modelos/*; ubuntu rm -f ${MINISERVER_VOZ%/*}/modelos/base.bin; ubuntu install -m 755 $PWD/miniserver-voz $MINISERVER_VOZ; rm -r ~/miniserver-voz.novo; pkill -f ''^[^ ]*/miniserver-voz$'' || true'
if ($LASTEXITCODE -ne 0) { throw "O celular nao aceitou a assistente. Confira MINISERVER_VOZ em ~/miniserver.env e se o clang esta instalado no Termux." }

Write-Host "Esperando a assistente responder (ate 90 s)..."
$pagina = "http://$($cfg.Ip):8081"
$limite = (Get-Date).AddSeconds(90)
while ((Get-Date) -lt $limite) {
    try {
        Invoke-RestMethod "$pagina/estado" -TimeoutSec 5 | Out-Null
        Write-Host "Assistente no ar. Abra $pagina para ensinar a palavra e os comandos."
        exit 0
    } catch {
        Start-Sleep -Seconds 3
    }
}
throw "A assistente nao respondeu. Veja o motivo em ~/voz.log, no Termux."
