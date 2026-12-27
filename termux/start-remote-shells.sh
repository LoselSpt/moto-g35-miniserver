#!/data/data/com.termux/files/usr/bin/bash
export PREFIX="/data/data/com.termux/files/usr"
export HOME="/data/data/com.termux/files/home"
export PATH="$PREFIX/bin:$PATH"
termux-wake-lock 2>/dev/null || true
if [ -f "$HOME/.watchdog.pid" ] && kill -0 "$(cat "$HOME/.watchdog.pid")" 2>/dev/null; then
  exit 0
fi
nohup "$HOME/server-watchdog.sh" > "$HOME/watchdog.log" 2>&1 </dev/null &