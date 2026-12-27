#!/data/data/com.termux/files/usr/bin/bash
# Roda como o usuario do Termux (via run-as), mas fora do processo do app.
export PREFIX=/data/data/com.termux/files/usr HOME=/data/data/com.termux/files/home
export PATH="$PREFIX/bin:/system/bin" TMPDIR="$PREFIX/tmp" LANG=en_US.UTF-8 TERM=xterm-256color
[ -f "$PREFIX/lib/libtermux-exec.so" ] && export LD_PRELOAD="$PREFIX/lib/libtermux-exec.so"
cd "$HOME" || exit 1
if [ "${1:-}" = wakelock ]; then exec termux-wake-lock; fi
touch "$HOME/.guard-heartbeat"
pid="$(cat "$HOME/.watchdog.pid" 2>/dev/null)"
if [ -n "$pid" ] && [ -r "/proc/$pid/cmdline" ] && tr '\0' ' ' < "/proc/$pid/cmdline" | grep -q server-watchdog; then
  # Watchdog iniciado pelo app (boot) morre junto com ele: troca por um externo.
  grep -q "uid_$(id -u)/" "/proc/$pid/cgroup" 2>/dev/null || exit 0
  kill "$pid"; pkill -x 'sshd|ttyd|cloudflared'; pkill -f '^[^ ]*/miniserver-(api|voz)$'; sleep 1; echo "watchdog do app substituido"
fi
setsid nohup "$HOME/server-watchdog.sh" > "$HOME/watchdog.log" 2>&1 < /dev/null &
echo started
