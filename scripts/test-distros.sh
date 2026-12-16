#!/usr/bin/env bash
# Pruebas de instalación/arranque/desinstalación de una release en contenedores docker.
#   scripts/test-distros.sh ASSETS_DIR [distro...]      (ASSETS_DIR: gh release download v X)
# Distros: debian12 debian13 ubuntu2204 ubuntu2404 fedora41 fedora42 tumbleweed arch void alpine
# Nada se ejecuta en el host: todo dentro de contenedores desechables (sin systemd).
# Salida completa de cada distro en $OUT (por defecto ./distro-logs).
# Si el bridge de docker no tiene salida a internet: DOCKER_NET=host scripts/test-distros.sh ...
set -uo pipefail

if [[ ${1:-} == --inner ]]; then
  # ---------------------------- dentro del contenedor ----------------------------
  KIND=$2   # deb | rpm-dnf | rpm-zypper | tar-pacman | tar-xbps | tar-apk
  A=/assets
  sec() { printf '\n##### %s\n' "$*"; }
  run() { printf '$ %s\n' "$*"; "$@"; local rc=$?; ((rc)) && echo "[rc=$rc]"; return 0; }
  case $KIND in
    deb) apt-get update -qq >/dev/null; apt-get install -y -qq ca-certificates curl binutils file sudo >/dev/null 2>&1 ;;
    rpm-dnf) dnf install -y -q ca-certificates curl binutils file sudo findutils tar gzip util-linux shadow-utils >/dev/null 2>&1 ;;
    rpm-zypper) zypper -q --non-interactive install ca-certificates curl binutils file sudo findutils tar gzip util-linux shadow >/dev/null 2>&1 ;;
    tar-pacman) pacman -Sy --noconfirm --needed ca-certificates curl binutils file sudo webkit2gtk-4.1 gtk3 >/dev/null 2>&1; echo "runtime deps (manual, install.sh no los instala): webkit2gtk-4.1 gtk3" ;;
    tar-xbps) xbps-install -Sy xbps >/dev/null 2>&1; xbps-install -Sy ca-certificates curl binutils file sudo bash shadow util-linux tar gzip findutils >/dev/null 2>&1; xbps-install -y libwebkit2gtk41 gtk+3 findutils >/dev/null 2>&1; echo "runtime deps (manual): libwebkit2gtk41 gtk+3" ;;
    tar-apk) apk add -q ca-certificates curl binutils file sudo bash gcompat >/dev/null 2>&1 ;;
  esac
  id tester >/dev/null 2>&1 || useradd -m -u 1500 tester 2>/dev/null || adduser -D -u 1500 tester
  sec "OS"; . /etc/os-release; echo "$PRETTY_NAME"; echo "PID1: $(cat /proc/1/comm)  /run/systemd/system: $([ -d /run/systemd/system ] && echo yes || echo no)"
  sec "glibc de la distro"; (ldd --version 2>&1 | head -1)
  find / -xdev \( -path /proc -o -path /sys -o -path /assets -o -path /tmp -o -path /var/cache -o -path /var/lib/apt -o -path /var/lib/dpkg -o -path /var/lib/rpm -o -path /var/lib/dnf -o -path /var/lib/pacman -o -path /var/log -o -path /var/lib/zypp -o -path /usr/lib/sysimage -o -path /var/db -o -path /var/lib/rpm -o -path /etc/ld.so.cache -o -path /run \) -prune -o -print 2>/dev/null | sort > /tmp/before.txt

  checkbins() {  # $1=display00 path  $2=display00d path
    for b in "$1" "$2"; do
      sec "ldd $b"; ldd "$b" 2>&1 | grep -E 'not found|not a dynamic|Error' || echo "(sin librerias faltantes)"
      echo "max GLIBC: $(objdump -T "$b" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
    done
    sec "display00d --version"; run "$2" --version
    sec "display00 --version"; run timeout 20 "$1" --version
    sec "display00d --check-update (como tester)"; run su tester -c "timeout 60 $2 --check-update"
  }
  listfiles() {
    sec "ficheros instalados"; for p in "$@"; do find $p -mindepth 0 \( -type f -o -type l \) 2>/dev/null; done | sort
  }

  appimage_test() {
    sec "APPIMAGE ($1)"
    cp "$A"/*.AppImage /home/tester/a.AppImage; chown tester /home/tester/a.AppImage; chmod +x /home/tester/a.AppImage
    run su tester -c "cd /home/tester && timeout 90 ./a.AppImage --appimage-extract-and-run --version"
    run su tester -c "cd /home/tester && APPIMAGE_EXTRACT_AND_RUN=1 timeout 90 ./a.AppImage --version"
    rm -rf /home/tester/squashfs-root 2>/dev/null
  }
  appimage_test "distro limpia, sin display00 ni deps"
  case $KIND in
  deb)
    sec "INSTALL deb"; run apt-get install -y $A/Display00_*_amd64.deb 2>&1 | tail -15
    ;;
  rpm-dnf)
    sec "INSTALL rpm (dnf)"; run dnf install -y $A/Display00-*-1.x86_64.rpm 2>&1 | tail -15
    ;;
  rpm-zypper)
    sec "INSTALL rpm (zypper)"; run zypper --non-interactive --no-gpg-checks install -y $A/Display00-*-1.x86_64.rpm 2>&1 | tail -15
    sec "que provee openSUSE para webkit2gtk 4.1"; zypper -q search --provides -x webkit2gtk4.1 2>&1 | tail -3; zypper -q search libwebkit2gtk 2>&1 | head -6
    rpm -q display00 >/dev/null 2>&1 && echo "OK: instalado sin --nodeps" || echo "FALLO: display00 no se instaló en openSUSE"
    ;;
  esac
  case $KIND in
  deb|rpm-*)
    checkbins /usr/bin/display00 /usr/bin/display00d
    sec "ficheros del paquete"; if [[ $KIND == deb ]]; then dpkg -L display00; else rpm -ql display00 2>/dev/null || rpm -qlp "$A"/*.rpm; fi
    sec "install-kind marker"; ls /usr/share/display00/install-kind /usr/local/share/display00/install-kind 2>&1
    sec "check-update installKind"; su tester -c "/usr/bin/display00d --check-update" 2>&1 | grep -o '"kind":"[^"]*"'
    appimage_test "con el paquete instalado"
    sec "scripts de mantenimiento con /run/systemd/system simulado (sin bus ni PID1 systemd)"
    mkdir -p /run/systemd/system
    if [[ $KIND == deb ]]; then run apt-get install -y --reinstall $A/Display00_*_amd64.deb 2>&1 | grep -iE 'display00|error|fail|warn' | head
    else run rpm -Uvh --force $A/Display00-*-1.x86_64.rpm 2>&1 | tail -5; fi
    sec "system-update (root)"; run env HOME=/root XDG_STATE_HOME=/var/lib XDG_CACHE_HOME=/var/cache timeout 60 /usr/bin/display00d --system-update; ls -A /var/lib/display00 2>&1
    sec "DESINSTALAR (con /run/systemd/system simulado)"
    if [[ $KIND == deb ]]; then run apt-get purge -y display00 2>&1 | grep -vE '^\(Reading|debconf' | tail -8
    elif [[ $KIND == rpm-dnf ]]; then run dnf remove -y display00 2>&1 | tail -8
    else run zypper --non-interactive remove display00 2>&1 | tail -8; fi
    rmdir /run/systemd/system 2>/dev/null
    ;;
  tar-*)
    mkdir -p /home/tester/t && tar -xzf "$A"/display00-*-linux-x86_64.tar.gz -C /home/tester/t && chown -R tester /home/tester/t
    D=$(echo /home/tester/t/display00-*-linux-x86_64)
    sec "bins del tarball"; checkbins $D/display00 $D/display00d
    sec "INSTALL tarball (usuario, install.sh --yes --no-deps)"
    run su tester -c "cd $D && ./install.sh --yes --no-deps" 2>&1 | tail -15
    listfiles /home/tester/.local /home/tester/.config
    sec "marker"; cat /home/tester/.local/share/display00/install-kind 2>&1 /home/tester/.local/share/display00/appimage-path 2>&1
    sec "check-update installKind (instalado)"; su tester -c "/home/tester/.local/bin/display00d --check-update" 2>&1 | grep -o '"kind":"[^"]*"'
    sec "UNINSTALL usuario"; run su tester -c "cd $D && ./install.sh --uninstall" 2>&1 | tail -5
    sec "restos en home"; find /home/tester -path /home/tester/t -prune -o -mindepth 1 -print
    sec "INSTALL AppImage via install.sh --appimage (usuario)"
    run su tester -c "cd $D && ./install.sh --yes --appimage /home/tester/a.AppImage" 2>&1 | tail -5
    cat /home/tester/.local/share/display00/appimage-path /home/tester/.local/share/display00/install-kind 2>&1
    run su tester -c "/home/tester/.local/bin/display00 --version"
    run su tester -c "cd $D && ./install.sh --uninstall" 2>&1 | tail -2
    sec "INSTALL tarball --system (root)"; run bash -c "cd $D && ./install.sh --yes --no-deps --system" 2>&1 | tail -15
    listfiles /usr/local /etc/systemd /etc/xdg
    sec "marker"; cat /usr/local/share/display00/install-kind
    sec "check-update installKind (system)"; su tester -c "/usr/local/bin/display00d --check-update" 2>&1 | grep -o '"kind":"[^"]*"'
    sec "UNINSTALL --system"; run bash -c "cd $D && ./install.sh --uninstall --system" 2>&1 | tail -5
    ;;
  esac
  sec "RESTOS tras desinstalar (diff de ficheros)"
  find / -xdev \( -path /proc -o -path /sys -o -path /assets -o -path /tmp -o -path /var/cache -o -path /var/lib/apt -o -path /var/lib/dpkg -o -path /var/lib/rpm -o -path /var/lib/dnf -o -path /var/lib/pacman -o -path /var/log -o -path /var/lib/zypp -o -path /usr/lib/sysimage -o -path /var/db -o -path /etc/ld.so.cache -o -path /run -o -path /home/tester/t -o -path /home/tester/a.AppImage \) -prune -o -print 2>/dev/null | sort > /tmp/after.txt
  comm -13 /tmp/before.txt /tmp/after.txt | grep -iE 'display00|appimage' || echo "(sin restos display00)"
  echo "-- ficheros nuevos no-display00 (ruido de deps/caches):"; comm -13 /tmp/before.txt /tmp/after.txt | grep -viE 'display00|appimage' | wc -l
  exit 0
fi

# ---------------------------------- host ----------------------------------
ASSETS=$(cd "${1:?uso: $0 ASSETS_DIR [distro...]}" && pwd); shift
OUT=${OUT:-./distro-logs}; mkdir -p "$OUT"
SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
declare -A IMG=([debian12]=debian:12 [debian13]=debian:13 [ubuntu2204]=ubuntu:22.04 [ubuntu2404]=ubuntu:24.04
  [fedora41]=fedora:41 [fedora42]=fedora:42 [tumbleweed]=opensuse/tumbleweed [arch]=archlinux:latest
  [void]=ghcr.io/void-linux/void-glibc:latest [alpine]=alpine:latest)
declare -A KIND=([debian12]=deb [debian13]=deb [ubuntu2204]=deb [ubuntu2404]=deb [fedora41]=rpm-dnf [fedora42]=rpm-dnf
  [tumbleweed]=rpm-zypper [arch]=tar-pacman [void]=tar-xbps [alpine]=tar-apk)
DISTROS=("$@"); ((${#DISTROS[@]})) || DISTROS=(debian12 debian13 ubuntu2204 ubuntu2404 fedora41 fedora42 tumbleweed arch void alpine)
for d in "${DISTROS[@]}"; do
  echo "=== $d (${IMG[$d]})"
  docker run --rm ${DOCKER_NET:+--network "$DOCKER_NET"} -v "$ASSETS":/assets:ro -v "$SELF":/test.sh:ro "${IMG[$d]}" \
    sh -c 'command -v bash >/dev/null || { command -v apk >/dev/null && apk add -q bash; command -v xbps-install >/dev/null && xbps-install -Sy bash >/dev/null 2>&1; }; exec bash /test.sh --inner '"${KIND[$d]}" \
    > "$OUT/$d.log" 2>&1
  echo "log: $OUT/$d.log"
done
