#!/bin/sh
# Display00 post-remove: refresh systemd after the unit files are gone.
# Desinstalado del todo (deb: remove/purge; rpm: 0): fuera el estado y la caché del
# actualizador de root (XDG_STATE_HOME=/var/lib, XDG_CACHE_HOME=/var/cache en su unidad);
# la próxima instalación vuelve a activar el temporizador de actualización.
case "$1" in
  remove|purge|0) rm -rf /var/lib/display00 /var/cache/display00 ;;
esac
command -v systemctl >/dev/null 2>&1 || exit 0
[ -d /run/systemd/system ] && systemctl daemon-reload >/dev/null 2>&1
exit 0
