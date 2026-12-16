#!/bin/sh
# Display00 post-install (deb postinst "configure" / rpm %post). Best-effort, never fails.
# deb: $1=configure, $2=old version on upgrade. rpm: $1=1 install, $1=2 upgrade.
UNIT=display00d.service
upgrade=0
case "$1" in
  configure) [ -n "$2" ] && upgrade=1 ;;
  2) upgrade=1 ;;
esac

have() { command -v "$1" >/dev/null 2>&1; }
have systemctl || exit 0

# Enable for every user at login.
systemctl --global enable "$UNIT" >/dev/null 2>&1 || true

# System updater timer (only when systemd is actually running as PID 1).
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload >/dev/null 2>&1 || true
  # Una sola vez: si el administrador lo desactiva, una actualización no lo reactiva.
  if [ ! -e /var/lib/display00/timer-enabled ] \
     && systemctl enable --now display00-update.timer >/dev/null 2>&1; then
    mkdir -p /var/lib/display00 && : > /var/lib/display00/timer-enabled
  fi

  action=start
  [ "$upgrade" = 1 ] && action=try-restart
  have loginctl || exit 0
  loginctl list-users --no-legend 2>/dev/null | while read -r uid user _; do
    [ -n "$uid" ] && [ -n "$user" ] || continue
    [ "$uid" -ge 1000 ] 2>/dev/null || continue
    systemctl --user -M "$user@" "$action" "$UNIT" >/dev/null 2>&1 \
      || runuser -u "$user" -- env XDG_RUNTIME_DIR="/run/user/$uid" \
        systemctl --user "$action" "$UNIT" >/dev/null 2>&1 \
      || true
  done
fi
exit 0
