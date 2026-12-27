#!/data/data/com.termux/files/usr/bin/sh
export PREFIX="/data/data/com.termux/files/usr"
export HOME="/data/data/com.termux/files/home"
export PATH="$PREFIX/bin:$PATH"
termux-wake-lock 2>/dev/null || true
exec "$HOME/server-watchdog.sh"