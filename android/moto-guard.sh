#!/system/bin/sh
# Guardiao (usuario shell do adb): mantem o servidor vivo mesmo se o Android matar o Termux.
T=/data/local/tmp; LOG=$T/moto-guard.log
old=$(cat $T/moto-guard.pid 2>/dev/null)
if [ -n "$old" ] && [ "$old" != "$$" ] && grep -q moto-guard /proc/$old/cmdline 2>/dev/null; then echo "ja ativo: $old"; exit 0; fi
echo $$ > $T/moto-guard.pid
log() { echo "$(date '+%F %T') $*" >> $LOG; [ "$(wc -l < $LOG)" -gt 500 ] && tail -n 200 $LOG > $LOG.t && mv $LOG.t $LOG; }
S=/data/data/com.termux/files/home/guard-start.sh
B=/data/data/com.termux/files/usr/bin/bash
# O Android so entrega som ao Termux depois que ele aparece na tela. Mostra o app por alguns segundos e devolve a tela.
liberar_microfone() {
  tela=$(dumpsys power 2>/dev/null | grep -m1 mWakefulness=)
  input keyevent KEYCODE_WAKEUP; sleep 1
  am start -n com.termux/.app.TermuxActivity >/dev/null 2>&1; sleep 3
  input keyevent KEYCODE_HOME
  case "$tela" in *Awake*) ;; *) sleep 1; input keyevent KEYCODE_SLEEP ;; esac
}
log "guardiao iniciado pid $$"
while true; do
  case "$(cmd appops get com.termux RUN_ANY_IN_BACKGROUND 2>/dev/null)" in
    *ignore*|*deny*) cmd appops set com.termux RUN_ANY_IN_BACKGROUND allow; log "restricao removida"; run-as com.termux $B $S wakelock >/dev/null 2>&1 ;;
  esac
  r=$(run-as com.termux $B $S 2>&1 </dev/null); [ -n "$r" ] && log "servidor: $r"
  if [ -z "$(pidof com.termux)" ]; then
    log "Termux morto; recriando servico/wake-lock"
    log "wakelock: $(run-as com.termux $B $S wakelock 2>&1 </dev/null | tail -1)"
  fi
  # A assistente de voz cria este arquivo quando o microfone so entrega silencio absoluto. Uma tentativa por bloqueio:
  # se nao resolver, o motivo e outro, como o botao de privacidade do microfone.
  if run-as com.termux ls files/home/.microfone-bloqueado >/dev/null 2>&1; then
    [ -n "$tentou" ] || { tentou=1; log "microfone bloqueado; mostrando o Termux na tela"; liberar_microfone; }
  else
    tentou=
  fi
  sleep 15
done
