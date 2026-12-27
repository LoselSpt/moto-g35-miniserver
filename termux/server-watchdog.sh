#!/data/data/com.termux/files/usr/bin/bash
# Mantem sshd, Web Shell (ttyd), API de saude e tunel no ar: confere a cada 30 s e sobe o que tiver caido.
export PREFIX="/data/data/com.termux/files/usr"
export HOME="/data/data/com.termux/files/home"
export PATH="$PREFIX/bin:$PATH"

# Sem este arquivo, o sshd sobe do mesmo jeito: o acesso ao servidor nao depende dele.
[ -f "$HOME/miniserver.env" ] && . "$HOME/miniserver.env"

echo $$ > "$HOME/.watchdog.pid"
termux-wake-lock 2>/dev/null || true

while true; do
  if ! pgrep -x sshd >/dev/null 2>&1; then
    sshd
  fi

  if [ -n "${MINISERVER_USER:-}" ] && [ -s "$HOME/.ttyd_pass" ] && ! pgrep -x ttyd >/dev/null 2>&1; then
    PASS="$(cat "$HOME/.ttyd_pass")"
    nohup ttyd -W -p 7681 -t fontSize=15 -t 'titleFixed=Moto G35 - Ubuntu' \
      -c "${MINISERVER_USER}:${PASS}" \
      "$PREFIX/bin/proot-distro" login ubuntu --user "$MINISERVER_USER" -- tmux new-session -A -s main \
      > "$HOME/ttyd.log" 2>&1 </dev/null &
    unset PASS
  fi

  if [ -n "${MINISERVER_USER:-}" ] && [ -n "${MINISERVER_API_JAR:-}" ] && ! pgrep -f '^java .*miniserver-api\.jar' >/dev/null 2>&1; then
    nohup "$PREFIX/bin/proot-distro" login ubuntu --user "$MINISERVER_USER" -- \
      java -Xmx96m -XX:+UseSerialGC -XX:TieredStopAtLevel=1 -jar "$MINISERVER_API_JAR" \
      > "$HOME/api.log" 2>&1 </dev/null &
  fi

  if [ "${MINISERVER_TUNNEL:-0}" = 1 ] && ! pgrep -x cloudflared >/dev/null 2>&1; then
    rm -f "$HOME/cloudflared.log"
    nohup cloudflared tunnel --no-autoupdate --url http://127.0.0.1:7681 \
      > "$HOME/cloudflared.log" 2>&1 </dev/null &
  fi

  sleep 30
done
