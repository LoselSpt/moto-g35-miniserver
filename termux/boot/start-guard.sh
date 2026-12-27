#!/data/data/com.termux/files/usr/bin/bash
# Inicia o guardiao no boot e por tarefa agendada: primeiro pelo Shizuku (rish), depois pelo ADB do proprio celular.
# Uso: sem argumento = laco do Termux:Boot; --once = uma tentativa; --job = uma tentativa, so se o guardiao estiver parado.
export PREFIX=/data/data/com.termux/files/usr HOME=/data/data/com.termux/files/home
export PATH="$PREFIX/bin:$PATH" TMPDIR="$PREFIX/tmp"
LOG="$HOME/start-guard.log"
log() { echo "$(date '+%F %T') $*" | tee -a "$LOG"; tail -n 200 "$LOG" > "$LOG.t" && mv "$LOG.t" "$LOG"; }
alive() { local m; m=$(stat -c %Y "$HOME/.guard-heartbeat" 2>/dev/null || echo 0); [ $(( $(date +%s) - m )) -lt 60 ]; }
ports() { python - <<'P'
import socket
for p in range(32768,61000):
    s=socket.socket(); s.settimeout(.2)
    if s.connect_ex(("127.0.0.1",p))==0: print(p)
    s.close()
P
}
GUARD='(setsid nohup sh /data/local/tmp/moto-guard.sh >/dev/null 2>&1 </dev/null &); id -un; sleep 1'
via_rish() {
  [ -f "$HOME/rish" ] || return 1
  [ "$(env -u LD_PRELOAD RISH_APPLICATION_ID=com.termux timeout "${RISH_WAIT:-15}" /system/bin/sh "$HOME/rish" -c "$GUARD" 2>>"$LOG" </dev/null | tail -1)" = shell ] && log "guardiao acionado pelo Shizuku"
}
launch() {
  local p t rc=1
  via_rish && return 0
  for p in $(ports); do
    t="127.0.0.1:$p"
    timeout 6 adb connect "$t" >/dev/null 2>&1
    if [ "$(timeout 5 adb -s "$t" get-state 2>/dev/null)" = device ]; then
      timeout 10 adb -s "$t" shell "$GUARD" && { log "guardiao acionado pela porta $p"; rc=0; }
      break
    fi
    timeout 3 adb disconnect "$t" >/dev/null 2>&1
  done
  adb kill-server >/dev/null 2>&1
  return $rc
}
if [ "${1:-}" = --once ]; then launch; exit $?; fi
if [ "${1:-}" = --job ]; then alive || launch; exit 0; fi
exec >/dev/null 2>&1
termux-wake-lock || true
n=0
while true; do
  if alive; then n=0; sleep 60; continue; fi
  if launch; then n=0; sleep 45; else n=$((n+1)); log "sem ADB local (tentativa $n)"; [ $n -lt 10 ] && sleep 30 || sleep 300; fi
done
