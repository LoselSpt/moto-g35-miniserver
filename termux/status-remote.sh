#!/data/data/com.termux/files/usr/bin/bash
# Mostra o estado dos servicos. Com --pass, mostra o login do Web Shell.
[ -f "$HOME/miniserver.env" ] && . "$HOME/miniserver.env"

if [ "${1:-}" = "--pass" ]; then
  echo "Usuario: ${MINISERVER_USER:-(defina MINISERVER_USER em ~/miniserver.env)}"
  echo -n "Senha:   "
  cat "$HOME/.ttyd_pass"
  echo ""
  exit 0
fi

echo "--- Servicos ativos ---"
for p in sshd ttyd cloudflared; do
  if pgrep -x "$p" >/dev/null 2>&1; then
    pids="$(pgrep -x "$p" | tr '\n' ' ')"
    echo "OK: $p (PID ${pids% })"
  else
    echo "OFF: $p"
  fi
done
for p in miniserver-api miniserver-voz; do
  if pid="$(pgrep -f "^[^ ]*/$p\$")"; then
    echo "OK: $p (PID $pid)"
  else
    echo "OFF: $p"
  fi
done
if [ -f "$HOME/.watchdog.pid" ] && kill -0 "$(cat "$HOME/.watchdog.pid")" 2>/dev/null; then
  echo "OK: server-watchdog.sh (PID $(cat "$HOME/.watchdog.pid"))"
else
  echo "OFF: server-watchdog.sh"
fi

echo "--- Web Shell local ---"
echo "http://${MINISERVER_IP:-IP_DO_CELULAR}:${MINISERVER_SHELL_PORT:-PORTA}"

echo "--- API de saude ---"
# A primeira leitura da bateria leva de 2 a 3 s.
if curl -sf -m 15 "http://127.0.0.1:${MINISERVER_API_PORT:-}/saude"; then echo; else echo "Sem resposta"; fi

echo "--- Assistente de voz ---"
echo "http://${MINISERVER_IP:-IP_DO_CELULAR}:${MINISERVER_VOZ_PORT:-PORTA}"

echo "--- Tunel Cloudflare ---"
if pgrep -x cloudflared >/dev/null 2>&1; then
  grep -m1 -oE 'https://[a-z0-9-]+\.trycloudflare\.com' "$HOME/cloudflared.log" 2>/dev/null || echo "Aguardando URL..."
else
  echo "Desligado"
fi

echo "--- Tailscale ---"
# O Android nega netlink ao Termux, entao "ip addr" sempre falha aqui. O ioctl SIOCGIFADDR funciona.
# O numero da interface muda a cada reconexao da VPN (tun0, tun1...).
python - <<'P' || echo "Nao conectado"
import fcntl, socket, struct, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
for n in range(10):
    try:
        r = fcntl.ioctl(s.fileno(), 0x8915, struct.pack("256s", b"tun%d" % n))
    except OSError:
        continue
    print(socket.inet_ntoa(r[20:24]))
    sys.exit(0)
sys.exit(1)
P
