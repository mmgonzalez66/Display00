#!/bin/sh
# Display00 post-remove: refresh systemd after the unit files are gone.
# Desinstalado del todo (deb: remove/purge; rpm: 0): la próxima instalación vuelve a
# activar el temporizador de actualización.
case "$1" in
  remove|purge|0) rm -f /var/lib/display00/timer-enabled; rmdir /var/lib/display00 2>/dev/null ;;
esac
command -v systemctl >/dev/null 2>&1 || exit 0
[ -d /run/systemd/system ] && systemctl daemon-reload >/dev/null 2>&1
exit 0
