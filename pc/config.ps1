# Le config\miniserver.env e devolve os valores usados pelos scripts do PC.
# Uso: $cfg = & "$PSScriptRoot\config.ps1"
$envFile = Join-Path $PSScriptRoot '..\config\miniserver.env'
if (-not (Test-Path -LiteralPath $envFile)) {
    throw 'Falta config\miniserver.env. Copie config\miniserver.env.example e preencha com os seus valores.'
}

$v = @{}
foreach ($line in Get-Content -LiteralPath $envFile -Encoding UTF8) {
    if ($line -match '^\s*(MINISERVER_\w+)\s*=\s*(.*?)\s*$') { $v[$Matches[1]] = $Matches[2] }
}
foreach ($key in 'MINISERVER_IP', 'MINISERVER_USER', 'MINISERVER_SSH_PORT') {
    if (-not $v[$key]) { throw "Preencha $key em config\miniserver.env." }
}

[pscustomobject]@{
    Ip      = $v['MINISERVER_IP']
    User    = $v['MINISERVER_USER']
    SshPort = [int]$v['MINISERVER_SSH_PORT']
    ApiPort = [int]$v['MINISERVER_API_PORT']
    VozPort = [int]$v['MINISERVER_VOZ_PORT']
    AdbPort = [int]$v['MINISERVER_ADB_PORT']
    SshKey  = $v['MINISERVER_SSH_KEY'] -replace '^~', $env:USERPROFILE
    Adb     = if ($v['MINISERVER_ADB']) { $v['MINISERVER_ADB'] } else { 'adb' }
    Ssh     = Join-Path $env:WINDIR 'System32\OpenSSH\ssh.exe'
}
