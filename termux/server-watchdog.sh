#!/data/data/com.termux/files/usr/bin/bash
# Mantem sshd, Web Shell (ttyd), API de saude, assistente de voz e tunel no ar: confere a cada 30 s e sobe o que tiver caido.
export PREFIX="/data/data/com.termux/files/usr"
export HOME="/data/data/com.termux/files/home"
export PATH="$PREFIX/bin:$PATH"

# Sem este arquivo, o sshd sobe do mesmo jeito: o acesso ao servidor nao depende dele.
[ -f "$HOME/miniserver.env" ] && . "$HOME/miniserver.env"

echo $$ > "$HOME/.watchdog.pid"
termux-wake-lock 2>/dev/null || true

# Sobe um programa do Ubuntu, se o caminho dele estiver na configuracao e ele nao estiver rodando.
no_ubuntu() {
  [ -n "${MINISERVER_USER:-}" ] && [ -n "$1" ] || return
  pgrep -f "^[^ ]*/${1##*/}\$" >/dev/null 2>&1 && return
  nohup "$PREFIX/bin/proot-distro" login ubuntu --user "$MINISERVER_USER" -- "$1" > "$HOME/$2.log" 2>&1 </dev/null &
}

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

  no_ubuntu "${MINISERVER_API:-}" api
  no_ubuntu "${MINISERVER_VOZ:-}" voz

  if [ "${MINISERVER_TUNNEL:-0}" = 1 ] && ! pgrep -x cloudflared >/dev/null 2>&1; then
    rm -f "$HOME/cloudflared.log"
    nohup cloudflared tunnel --no-autoupdate --url http://127.0.0.1:7681 \
      > "$HOME/cloudflared.log" 2>&1 </dev/null &
  fi

  sleep 30
done
