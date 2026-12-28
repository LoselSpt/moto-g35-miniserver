# Testa e compila a assistente de voz, envia tudo ao celular e troca a versao em uso.
# Na primeira vez, baixa os modelos (110 MB) e uma base de fala em portugues (250 MB) e monta o que o treino usa.
# Quem sobe a versao nova e o server-watchdog.sh, em ate 30 s.
$ErrorActionPreference = "Stop"
$cfg = & "$PSScriptRoot\config.ps1"
$scp = Join-Path (Split-Path $cfg.Ssh) 'scp.exe'
$alvo = 'aarch64-unknown-linux-musl'
if (-not $cfg.VozPort) { throw 'Preencha MINISERVER_VOZ_PORT em config\miniserver.env.' }
$pagina = "http://$($cfg.Ip):$($cfg.VozPort)"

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
    New-Item -ItemType Directory -Force modelos, target\fala, target\fleurs | Out-Null
    $openWakeWord = 'https://github.com/dscripka/openWakeWord/releases/download/v0.5.1'
    Get-Arquivo "$openWakeWord/melspectrogram.onnx" modelos\melspectrogram.onnx 'ba2b0e0f8b7b875369a2c89cb13360ff53bac436f2895cced9f479fa65eb176f'
    Get-Arquivo "$openWakeWord/embedding_model.onnx" modelos\embedding_model.onnx '70d164290c1d095d1d4ee149bc5e00543250a7316b59f31d056cff7bd3075c1f'
    if (-not (Test-Path modelos\fala)) {
        $modelo = 'sherpa-onnx-nemo-transducer-stt_pt_fastconformer_hybrid_large_pc-int8'
        Get-Arquivo "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/$modelo.tar.bz2" target\fala\modelo.tar.bz2 '870714949ac14c5a81a14e9f87f3e5e1bc81b127e23daff40c935de690a91bd2'
        tar.exe -xjf target\fala\modelo.tar.bz2 -C target\fala
        if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel abrir o modelo de fala." }
        New-Item -ItemType Directory target\fala\pronto -Force | Out-Null
        foreach ($arquivo in 'encoder.int8.onnx', 'decoder.int8.onnx', 'joiner.int8.onnx', 'tokens.txt') {
            Copy-Item "target\fala\$modelo\$arquivo" target\fala\pronto
        }
        Move-Item target\fala\pronto modelos\fala
    }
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
    $modelos = @(Get-ChildItem modelos -File | ForEach-Object { "modelos\$($_.Name)" })
    # O modelo de fala tem 135 MB e nao muda: so vai se ainda nao estiver la.
    & $cfg.Ssh moto-host 'mkdir -p ~/miniserver-voz.novo/modelos; . ~/miniserver.env; proot-distro login ubuntu --user $MINISERVER_USER -- test -d ${MINISERVER_VOZ%/*}/modelos/fala'
    if ($LASTEXITCODE -ne 0) { $modelos += 'modelos\fala' }
    & $scp -q -r @modelos moto-host:miniserver-voz.novo/modelos/
    if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel enviar os modelos por SSH." }
    & $scp -q "target\$alvo\release\miniserver-voz" ..\termux\microfone.c moto-host:miniserver-voz.novo/
    if ($LASTEXITCODE -ne 0) { throw "Nao foi possivel enviar a assistente por SSH." }
} finally {
    Pop-Location
}

# Trocar o programa no meio de um treino ou de uma gravacao perderia o que esta sendo feito.
try { $estado = Invoke-RestMethod "$pagina/estado" -TimeoutSec 5 } catch { $estado = $null }
if ($estado -and ($estado.treino.rodando -or $estado.painel.fazendo -in 'gravando', 'sala')) {
    throw "A assistente esta treinando ou gravando. Espere terminar e rode de novo."
}

# O microfone so existe no Termux, e o resto fica dentro do Ubuntu. As gravacoes e os treinos ficam em "dados", ao lado
# do programa, e nao sao tocados.
& $cfg.Ssh moto-host 'set -e; . ~/miniserver.env; cd ~/miniserver-voz.novo; clang --target=aarch64-linux-android30 -O2 -s -o microfone microfone.c -laaudio; install -D -m 700 microfone ~/bin/microfone; ubuntu() { proot-distro login ubuntu --user $MINISERVER_USER -- $@; }; modelos=${MINISERVER_VOZ%/*}/modelos; ubuntu install -D -m 644 -t $modelos $PWD/modelos/*.*; if [ -d modelos/fala ]; then ubuntu install -D -m 644 -t $modelos/fala.novo $PWD/modelos/fala/*; ubuntu mv $modelos/fala.novo $modelos/fala; fi; ubuntu rm -f $modelos/base.bin; ubuntu install -m 755 $PWD/miniserver-voz $MINISERVER_VOZ; rm -r ~/miniserver-voz.novo; pkill -f ''^[^ ]*/miniserver-voz$'' || true'
if ($LASTEXITCODE -ne 0) { throw "O celular nao aceitou a assistente. Confira MINISERVER_VOZ em ~/miniserver.env e se o clang esta instalado no Termux." }

Write-Host "Esperando a assistente responder (ate 90 s)..."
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
