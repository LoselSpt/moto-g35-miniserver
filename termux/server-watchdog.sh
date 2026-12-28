#!/data/data/com.termux/files/usr/bin/bash
# Mantem sshd, Web Shell (ttyd), API de saude, assistente de voz e tunel no ar: confere a cada 30 s e sobe o que tiver caido.
export PREFIX="/data/data/com.termux/files/usr"
export HOME="/data/data/com.termux/files/home"
export PATH="$PREFIX/bin:$PATH"

# Sem este arquivo, o sshd sobe na porta padrao dele: o acesso ao servidor nao depende da configuracao.
[ -f "$HOME/miniserver.env" ] && . "$HOME/miniserver.env"

echo $$ > "$HOME/.watchdog.pid"
termux-wake-lock 2>/dev/null || true

# Sobe um programa do Ubuntu, se o caminho e a porta dele estiverem na configuracao e ele nao estiver rodando.
no_ubuntu() {
  [ -n "${MINISERVER_USER:-}" ] && [ -n "$1" ] && [ -n "$2" ] || return
  pgrep -f "^[^ ]*/${1##*/}\$" >/dev/null 2>&1 && return
  nohup "$PREFIX/bin/proot-distro" login ubuntu --user "$MINISERVER_USER" --env "PORT=$2" -- "$1" \
    > "$HOME/$3.log" 2>&1 </dev/null &
}

while true; do
  if ! pgrep -x sshd >/dev/null 2>&1; then
    sshd ${MINISERVER_SSH_PORT:+-p "$MINISERVER_SSH_PORT"}
  fi

  if [ -n "${MINISERVER_USER:-}" ] && [ -n "${MINISERVER_SHELL_PORT:-}" ] && [ -s "$HOME/.ttyd_pass" ] &&
    ! pgrep -x ttyd >/dev/null 2>&1; then
    PASS="$(cat "$HOME/.ttyd_pass")"
    nohup ttyd -W -p "$MINISERVER_SHELL_PORT" -t fontSize=15 -t 'titleFixed=Moto G35 - Ubuntu' \
      -c "${MINISERVER_USER}:${PASS}" \
      "$PREFIX/bin/proot-distro" login ubuntu --user "$MINISERVER_USER" -- tmux new-session -A -s main \
      > "$HOME/ttyd.log" 2>&1 </dev/null &
    unset PASS
  fi

  no_ubuntu "${MINISERVER_API:-}" "${MINISERVER_API_PORT:-}" api
  no_ubuntu "${MINISERVER_VOZ:-}" "${MINISERVER_VOZ_PORT:-}" voz

  if [ "${MINISERVER_TUNNEL:-0}" = 1 ] && [ -n "${MINISERVER_SHELL_PORT:-}" ] &&
    ! pgrep -x cloudflared >/dev/null 2>&1; then
    rm -f "$HOME/cloudflared.log"
    nohup cloudflared tunnel --no-autoupdate --url "http://127.0.0.1:$MINISERVER_SHELL_PORT" \
      > "$HOME/cloudflared.log" 2>&1 </dev/null &
  fi

  sleep 30
done
