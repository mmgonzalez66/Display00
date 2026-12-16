#!/usr/bin/env bash
# Instalador de Display00 (desde el código o desde el tar.gz de la release).
#   ./scripts/install.sh [--system] [--yes] [--no-deps] [--uninstall] [--appimage RUTA]
# Prefijo por defecto: ~/.local (sin sudo). --system: /usr/local (usa sudo o doas).
# --appimage RUTA instala ese AppImage como el comando 'display00' (+ .desktop e icono).
# Dentro del tar.gz (binarios display00/display00d junto al script) no se compila nada.
# Al terminar se habilita e inicia el servicio de usuario (systemd) o se escribe un
# autoarranque XDG (sin systemd). Un marcador install-kind ('local'; 'appimage' con
# --appimage) indica al daemon cómo actualizarse. Con --appimage la propia app prepara el
# servicio en su primer arranque. El .desktop se instala con Exec= absoluto ($PREFIX/bin).
set -euo pipefail

YES=0 SYSTEM=0 UNINSTALL=0 DEPS=1 APPIMAGE_SRC=""
while (($#)); do
  a="$1"; shift
  case "$a" in
    --appimage)
      (($#)) || { echo "--appimage necesita una RUTA" >&2; exit 2; }
      APPIMAGE_SRC="$1"; shift ;;
    -y|--yes) YES=1 ;;
    --system) SYSTEM=1 ;;
    --uninstall) UNINSTALL=1 ;;
    --no-deps) DEPS=0 ;;
    -h|--help) sed -n '2,4p' "$0"; exit 0 ;;
    *) echo "Opción desconocida: $a" >&2; exit 2 ;;
  esac
done

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREBUILT=0
if [[ -x $HERE/display00 && -x $HERE/display00d ]]; then
  PREBUILT=1
  ROOT="$HERE"
  BIN_DIR="$HERE"
  UNIT_SRC="$HERE/display00d.service"
  UPDATE_UNIT_DIR="$HERE"
  DESKTOP_SRC="$HERE/display00.desktop"
  SVG_SRC="$HERE/icons/display00.svg"
  ICON_DIR="$HERE/icons"
else
  ROOT="$(cd "$HERE/.." && pwd)"
  BIN_DIR="$ROOT/target/release"
  UNIT_SRC="$ROOT/packaging/systemd/display00d.service"
  UPDATE_UNIT_DIR="$ROOT/packaging/systemd"
  DESKTOP_SRC="$ROOT/packaging/display00.desktop"
  SVG_SRC="$ROOT/assets/logo.svg"
  ICON_DIR="$ROOT/src-tauri/icons"
fi
# `sudo ./install.sh` sin --system instalaría en el ~/.local de root (o dejaría ficheros de
# root en el tuyo si sudo conserva HOME) y `systemctl --user` fallaría.
if ((EUID == 0 && !SYSTEM)) && [[ -n ${SUDO_USER:-}${DOAS_USER:-} ]]; then
  echo "No uses sudo/doas: ejecútalo como tu usuario (o con --system para /usr/local)." >&2
  exit 1
fi
# Privilegios solo con --system y sin ser root (la instalación en $HOME nunca usa sudo).
SUDO=
if ((SYSTEM)); then
  PREFIX=/usr/local
  if ((EUID != 0)); then
    if command -v sudo >/dev/null 2>&1; then SUDO=sudo
    elif command -v doas >/dev/null 2>&1; then SUDO=doas
    else echo "--system necesita ser root, sudo o doas." >&2; exit 1; fi
  fi
else
  PREFIX="$HOME/.local"
fi
if ((SYSTEM)); then UNITDIR=/etc/systemd/user; else UNITDIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"; fi

MARKER_DIR="$PREFIX/share/display00"
USER_AUTOSTART="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/display00d.desktop"
# --system: autoarranque para todos los usuarios (aunque se ejecute como root).
if ((SYSTEM)); then AUTOSTART=/etc/xdg/autostart/display00d.desktop; else AUTOSTART="$USER_AUTOSTART"; fi

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }
have() { command -v "$1" >/dev/null 2>&1; }
confirm() {
  ((YES)) && return 0
  local r; read -r -p "$1 [y/N] " r || return 1
  [[ $r =~ ^[Yy] ]]
}
# Atomic install of a binary: copy next to the target, then rename over it (a kill or a
# full disk never leaves a truncated executable; running processes keep the old inode).
install_bin() {
  $SUDO install -Dm755 "$1" "$2.new.$$"
  $SUDO mv -f "$2.new.$$" "$2"
}
as_root() { if ((EUID == 0)); then "$@"; elif command -v sudo >/dev/null 2>&1; then sudo "$@"; else doas "$@"; fi; }

ICON_SIZES=(32 64 128)

# --system: actualizador de root (como los paquetes deb/rpm/pacman), así se actualiza
# aunque nadie abra la app. systemd: temporizador; sin systemd: tarea de cron.
SYS_UNIT_DIR=/etc/systemd/system
CRON_FILE=/etc/cron.d/display00
install_updater() {
  local exe="$PREFIX/bin/display00d"
  if have systemctl && [[ -f $UPDATE_UNIT_DIR/display00-update.service ]]; then
    # Al actualizar se respeta si el administrador desactivó el temporizador.
    local fresh=1
    [[ -f $SYS_UNIT_DIR/display00-update.timer ]] && fresh=0
    sed "s|/usr/bin/display00d|$exe|g" "$UPDATE_UNIT_DIR/display00-update.service" \
      | $SUDO tee "$SYS_UNIT_DIR/display00-update.service" >/dev/null
    $SUDO install -m644 "$UPDATE_UNIT_DIR/display00-update.timer" "$SYS_UNIT_DIR/display00-update.timer"
    if [[ -d /run/systemd/system ]]; then
      as_root systemctl daemon-reload || true
      if ((fresh)); then as_root systemctl enable --now display00-update.timer || true; fi
    fi
  elif [[ -d /etc/cron.d ]]; then
    printf '%s\n' "# Display00: instala las versiones nuevas (install.sh --system)" \
      "37 */6 * * * root XDG_STATE_HOME=/var/lib XDG_CACHE_HOME=/var/cache $exe --system-update >/dev/null 2>&1" \
      | $SUDO tee "$CRON_FILE" >/dev/null
    $SUDO chmod 644 "$CRON_FILE"
  else
    say "AVISO: sin systemd ni cron no hay actualización automática de sistema. Actualiza desde la app o instala sin --system."
  fi
}
uninstall_updater() {
  # Solo el temporizador propio (/etc): el de un paquete deb/rpm/pacman se llama igual.
  if have systemctl && [[ -f $SYS_UNIT_DIR/display00-update.timer ]]; then
    as_root systemctl disable --now display00-update.timer 2>/dev/null || true
  fi
  $SUDO rm -f "$SYS_UNIT_DIR/display00-update.service" "$SYS_UNIT_DIR/display00-update.timer" "$CRON_FILE"
  # Estado y caché del actualizador de root (XDG_STATE_HOME=/var/lib, XDG_CACHE_HOME=/var/cache).
  $SUDO rm -rf /var/lib/display00 /var/cache/display00
  if have systemctl && [[ -d /run/systemd/system ]]; then as_root systemctl daemon-reload 2>/dev/null || true; fi
}

uninstall() {
  say "Desinstalando Display00 de $PREFIX"
  if have systemctl; then
    systemctl --user disable --now display00d.service 2>/dev/null || true
    ((SYSTEM)) && as_root systemctl --global disable display00d.service 2>/dev/null || true
  fi
  rm -f "$USER_AUTOSTART"
  ((SYSTEM)) && $SUDO rm -f "$AUTOSTART"
  ((SYSTEM)) && uninstall_updater
  # Daemon arrancado sin systemd (fichero de pid) o copiado por la app.
  local pidf pid
  if [[ -n ${XDG_RUNTIME_DIR:-} ]]; then pidf="$XDG_RUNTIME_DIR/display00d.pid"
  else pidf="${XDG_STATE_HOME:-$HOME/.local/state}/display00/run/display00d.pid"; fi
  if [[ -r $pidf ]] && pid=$(<"$pidf") && [[ $pid =~ ^[0-9]+$ ]] \
     && [[ $(cat "/proc/$pid/comm" 2>/dev/null) == display00d ]]; then
    kill "$pid" 2>/dev/null || true
  fi
  rm -f "$pidf"
  # Bloque de arranque que la app añade al fichero de monitores en sistemas sin systemd
  # (config::autostart_block): sin el daemon, Hyprland intentaría ejecutar un binario borrado.
  local hypr_dir="${XDG_CONFIG_HOME:-$HOME/.config}/hypr" f
  for f in "$hypr_dir/monitors.conf" "$hypr_dir/monitors.lua"; do
    # Solo con las dos marcas: sin la de cierre, sed borraría hasta el final del fichero.
    [[ -f $f ]] && grep -q '>>> display00d: arranque con Hyprland' "$f" && grep -q '<<< display00d' "$f" || continue
    f=$(readlink -f "$f")
    # Solo se borra un bloque abierto y luego cerrado; si el cierre falta tras la apertura
    # (bloque editado a mano), esas líneas se conservan en vez de borrar hasta el final.
    awk '
      /<<< display00d/ && open { open = 0; buf = ""; next }
      />>> display00d: arranque con Hyprland/ { if (open) printf "%s", buf; open = 1; buf = $0 "\n"; next }
      open { buf = buf $0 "\n"; next }
      { print }
      END { if (open) printf "%s", buf }
    ' "$f" >"$f.display00-tmp" && chmod --reference="$f" "$f.display00-tmp" \
      && mv -f "$f.display00-tmp" "$f"
    rm -f "$f.display00-tmp"
  done
  rm -f "$HOME/.local/share/display00/hyprland-autostart"
  rm -f "$HOME/.local/share/display00/display00d" "$HOME/.local/share/display00/display00d.new" \
    "$HOME/.config/systemd/user/display00d.service"
  rmdir "$HOME/.local/share/display00" 2>/dev/null || true
  rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/display00" "${XDG_STATE_HOME:-$HOME/.local/state}/display00"
  $SUDO rm -f "$PREFIX/bin/display00" "$PREFIX/bin/display00d" \
    "$PREFIX/share/applications/display00.desktop" \
    "$PREFIX/share/icons/hicolor/scalable/apps/display00.svg" \
    "$UNITDIR/display00d.service"
  for s in "${ICON_SIZES[@]}" 512; do
    $SUDO rm -f "$PREFIX/share/icons/hicolor/${s}x${s}/apps/display00.png"
  done
  $SUDO rm -f "$MARKER_DIR/install-kind"
  # Unidad global de --system (si quedó el directorio vacío, se retira).
  ((SYSTEM)) && $SUDO rmdir "$UNITDIR" 2>/dev/null || true
  rm -f "$HOME/.local/share/display00/appimage-path"
  $SUDO rm -rf "$PREFIX/share/display00"
  if have systemctl; then systemctl --user daemon-reload 2>/dev/null || true; fi
  say "Hecho. Tus ajustes (~/.config/display00) se conservan; bórralos a mano si quieres."
}

if ((UNINSTALL)); then uninstall; exit 0; fi

install_deps() {
  local -a pm=() pkgs=()
  if have apt-get; then
    pm=(apt-get install -y)
    pkgs=(build-essential curl wget file pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev git)
  elif have dnf; then
    # 'pkgconfig(...)' resuelve el nombre real del paquete en Fedora/Nobara/RHEL.
    pm=(dnf install -y)
    pkgs=(gcc gcc-c++ make curl wget file pkgconf-pkg-config 'pkgconfig(webkit2gtk-4.1)' gtk3-devel openssl-devel librsvg2-devel libxdo-devel nodejs npm git)
  elif have zypper; then
    # openSUSE: el paquete -devel de WebKitGTK 4.1 cambia de nombre; se pide por pkgconfig.
    pm=(zypper --non-interactive install)
    pkgs=(gcc gcc-c++ make curl wget file pkg-config 'pkgconfig(webkit2gtk-4.1)' gtk3-devel libopenssl-devel librsvg-devel xdotool-devel nodejs npm git)
  elif have pacman; then
    pm=(pacman -S --needed --noconfirm)
    pkgs=(base-devel curl wget file pkgconf webkit2gtk-4.1 gtk3 openssl librsvg xdotool nodejs npm git)
  elif have xbps-install; then
    pm=(xbps-install -Sy)
    pkgs=(base-devel curl wget file pkg-config libwebkit2gtk41-devel gtk+3-devel openssl-devel librsvg-devel xdotool-devel nodejs git)
  elif have emerge; then
    pm=(emerge --noreplace)
    pkgs=(net-libs/webkit-gtk:4.1 x11-libs/gtk+:3 dev-libs/openssl gnome-base/librsvg x11-misc/xdotool net-libs/nodejs dev-vcs/git)
  elif have apk; then
    # Alpine (musl): experimental; los binarios publicados son para glibc.
    pm=(apk add)
    pkgs=(build-base curl wget file pkgconf webkit2gtk-4.1-dev gtk+3.0-dev openssl-dev librsvg-dev xdotool-dev nodejs npm git)
  elif [[ -e /etc/NIXOS ]] || have nix-shell || have nix; then
    say "Nix detectado: usa 'nix run .#default' o 'nix develop' (ver flake.nix) en lugar de este script."
    exit 1
  else
    say "Distro desconocida: instala a mano Rust>=1.88, Node>=20, pnpm y los paquetes de desarrollo de webkit2gtk-4.1 y gtk3."
    return 0
  fi
  say "Dependencias de compilación: ${pkgs[*]}"
  if confirm "¿Instalarlas con '${pm[*]}' (requiere permisos de administrador)?"; then
    as_root "${pm[@]}" "${pkgs[@]}"
  else
    say "Se omiten las dependencias del sistema."
  fi
}

# Gestor de paquetes -> paquetes de ejecución (libs de WebKitGTK 4.1 y GTK 3).
runtime_pkgs() {
  if have apt-get; then echo "apt-get install -y|libwebkit2gtk-4.1-0 libgtk-3-0"
  elif have dnf; then echo "dnf install -y|webkit2gtk4.1 gtk3"
  elif have zypper; then echo "zypper --non-interactive install|libwebkit2gtk-4_1-0 gtk3"
  elif have pacman; then echo "pacman -S --needed --noconfirm|webkit2gtk-4.1 gtk3"
  elif have xbps-install; then echo "xbps-install -Sy|libwebkit2gtk41 gtk+3"
  elif have emerge; then echo "emerge --noreplace|net-libs/webkit-gtk:4.1 x11-libs/gtk+:3"
  elif have apk; then echo "apk add|webkit2gtk-4.1 gtk+3.0"
  fi
}

# Comprueba con ldd que los binarios instalados encuentran sus librerías (el tar.gz no
# lleva dependencias) y, si faltan, las instala (salvo --no-deps) o indica el comando.
check_runtime_deps() {
  have ldd || return 0
  local missing b
  missing=$(for b in "$PREFIX/bin/display00" "$PREFIX/bin/display00d"; do ldd "$b" 2>/dev/null; done | grep 'not found' | sort -u) || true
  [[ -n $missing ]] || return 0
  say "Faltan librerías de ejecución:"
  echo "$missing"
  local spec cmd pkgs
  spec=$(runtime_pkgs)
  if [[ -z $spec ]]; then
    say "Instala WebKitGTK 4.1 y GTK 3 con el gestor de tu distro."
    return 0
  fi
  cmd=${spec%%|*}; pkgs=${spec#*|}
  if ((DEPS)) && confirm "¿Instalar '$pkgs' con '$cmd' (requiere permisos de administrador)?"; then
    # shellcheck disable=SC2086
    as_root $cmd $pkgs || say "No se pudieron instalar. Hazlo a mano:  sudo $cmd $pkgs"
  else
    say "Instálalas con:  sudo $cmd $pkgs"
  fi
}

ver_ge() { [[ $(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n1) == "$2" ]]; }

ensure_rust() {
  local v=""
  if have rustc; then v=$(rustc --version | awk '{print $2}'); fi
  if [[ -n $v ]] && ver_ge "$v" 1.88.0; then return 0; fi
  say "Se necesita Rust >= 1.88 (encontrado: ${v:-ninguno})."
  if have rustup; then
    rustup update stable
  elif confirm "¿Instalar rustup (https://rustup.rs) en ~/.cargo?"; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  else
    echo "Rust es necesario." >&2; exit 1
  fi
  # shellcheck disable=SC1091
  [[ -f "$HOME/.cargo/env" ]] && . "$HOME/.cargo/env"
}

ensure_node() {
  local major=0
  if have node; then major=$(node -p 'process.versions.node.split(".")[0]'); fi
  if ((major < 20)); then
    echo "Se necesita Node.js >= 20 (encontrado: ${major}). Instálalo desde tu distro, nvm o https://nodejs.org" >&2
    exit 1
  fi
  if ! have pnpm; then
    say "Activando pnpm con corepack"
    mkdir -p "$HOME/.local/bin"
    if have corepack; then
      corepack enable --install-directory "$HOME/.local/bin"
    else
      npm install -g --prefix "$HOME/.local" pnpm
    fi
  fi
  have pnpm || { echo "No se pudo instalar pnpm." >&2; exit 1; }
}

if ((!PREBUILT)) && [[ -z $APPIMAGE_SRC ]]; then
  ((DEPS)) && install_deps
  export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
  ensure_rust
  ensure_node

  cd "$ROOT"
  say "Compilando (release)"
  pnpm install --frozen-lockfile
  pnpm tauri build --no-bundle
  cargo build --release -p display00d
fi

# >>> desktop_exec
# Ruta escapada para 'Exec=' de un .desktop (igual que desktop_exec_arg en service.rs):
# '%' se duplica; con caracteres reservados va entre comillas dobles y dentro '\' se
# escribe 4 veces y '"', '`', '$' con dos barras delante.
desktop_exec() {
  local e="${1//\%/%%}" reserved=$' \t\n"\'\\><~|&;$*?#()`' out="" c="" i=0 quote=0
  for ((i = 0; i < ${#e}; i++)); do
    c="${e:i:1}"
    if [[ $reserved == *"$c"* ]]; then quote=1; fi
    case $c in
      '\') out+='\\\\' ;;
      '"' | '`' | '$') out+="\\\\$c" ;;
      *) out+="$c" ;;
    esac
  done
  if ((quote)); then printf '"%s"\n' "$out"; else printf '%s\n' "$e"; fi
}
# <<< desktop_exec

# .desktop de la app con 'Exec=' absoluto: los lanzadores gráficos (Ambxst, etc.) no
# tienen ~/.local/bin en su PATH y no encontrarían 'display00' a secas.
install_app_desktop() {
  $SUDO mkdir -p "$PREFIX/share/applications"
  local line
  while IFS= read -r line || [[ -n $line ]]; do
    # Solo cambia el programa; los argumentos (p. ej. ' %U') se conservan.
    if [[ $line == Exec=display00 || $line == "Exec=display00 "* ]]; then
      line="Exec=$(desktop_exec "$PREFIX/bin/display00")${line#Exec=display00}"
    fi
    printf '%s\n' "$line"
  done < "$DESKTOP_SRC" | $SUDO tee "$PREFIX/share/applications/display00.desktop" >/dev/null
  $SUDO chmod 644 "$PREFIX/share/applications/display00.desktop"
}

warn_path() {
  case ":$PATH:" in *":$PREFIX/bin:"*) return 0 ;; esac
  say "AVISO: $PREFIX/bin no está en tu PATH y 'display00' no se encontrará. Añádelo:"
  echo "  bash/zsh (~/.bashrc, ~/.zshrc):  export PATH=\"$PREFIX/bin:\$PATH\""
  echo "  fish:                            fish_add_path $PREFIX/bin"
}

if [[ -n $APPIMAGE_SRC ]]; then
  [[ -f $APPIMAGE_SRC ]] || { echo "No existe el AppImage: $APPIMAGE_SRC" >&2; exit 1; }
  say "Instalando el AppImage en $PREFIX"
  install_bin "$APPIMAGE_SRC" "$PREFIX/bin/display00"
  install_app_desktop
  $SUDO install -Dm644 "$SVG_SRC" "$PREFIX/share/icons/hicolor/scalable/apps/display00.svg"
  $SUDO install -Dm644 "$ICON_DIR/icon.png" "$PREFIX/share/icons/hicolor/512x512/apps/display00.png"
  have gtk-update-icon-cache && $SUDO gtk-update-icon-cache -qtf "$PREFIX/share/icons/hicolor" 2>/dev/null || true
  have update-desktop-database && $SUDO update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true
  $SUDO mkdir -p "$MARKER_DIR"
  # "appimage" (no "local"): el actualizador debe reemplazar el AppImage, nunca usar el tar.gz.
  echo appimage | $SUDO tee "$MARKER_DIR/install-kind" >/dev/null
  # La copia del daemon vive en $HOME y no hereda $APPIMAGE: se le indica de qué AppImage
  # es (la app reescribe este fichero en cada arranque).
  mkdir -p "$HOME/.local/share/display00"
  printf '%s\n' "$PREFIX/bin/display00" > "$HOME/.local/share/display00/appimage-path"
  say "Instalado. Abre 'display00' (prepara e inicia el servicio en segundo plano la primera vez)."
  # (sin tubería: con pipefail, 'grep -q' cierra antes y ldconfig daría error de SIGPIPE)
  if ! { have fusermount || have fusermount3; } || ! { have ldconfig && grep -q 'libfuse\.so\.2' <<<"$(ldconfig -p 2>/dev/null)"; }; then
    say "AVISO: los AppImage necesitan FUSE 2 (libfuse2 / fuse2 / fuse). Sin él: display00 --appimage-extract-and-run"
  fi
  warn_path
  exit 0
fi

say "Instalando en $PREFIX"
install_bin "$BIN_DIR/display00" "$PREFIX/bin/display00"
install_bin "$BIN_DIR/display00d" "$PREFIX/bin/display00d"
install_app_desktop
$SUDO install -Dm644 "$SVG_SRC" "$PREFIX/share/icons/hicolor/scalable/apps/display00.svg"
for s in "${ICON_SIZES[@]}"; do
  $SUDO install -Dm644 "$ICON_DIR/${s}x${s}.png" "$PREFIX/share/icons/hicolor/${s}x${s}/apps/display00.png"
done
$SUDO install -Dm644 "$ICON_DIR/icon.png" "$PREFIX/share/icons/hicolor/512x512/apps/display00.png"
$SUDO install -Dm644 "$UNIT_SRC" "$PREFIX/share/display00/display00d.service"
# Unidad con el ExecStart de este prefijo; la app solo la activa/desactiva. Solo si hay
# systemd instalado (sin él, el autoarranque XDG hace su papel).
write_unit() {
$SUDO mkdir -p "$UNITDIR"
while IFS= read -r line || [[ -n $line ]]; do
  if [[ $line == ExecStart=* ]]; then
    # Mismo texto que service::unit_file() (un test de Rust lo comprueba): systemd expande
    # % y $, separa por espacios e interpreta \ y comillas.
    exe="$PREFIX/bin/display00d"
    exe="${exe//\%/%%}"
    exe="${exe//\$/\$\$}"
    if [[ $exe == *[[:space:]\"\'\\]* ]]; then
      exe="${exe//\\/\\\\}"
      exe="${exe//\"/\\\"}"
      exe="\"$exe\""
    fi
    line="ExecStart=$exe"
  fi
  printf '%s\n' "$line"
done < "$UNIT_SRC" | $SUDO tee "$UNITDIR/display00d.service" >/dev/null
}
if have systemctl; then write_unit; fi

have gtk-update-icon-cache && $SUDO gtk-update-icon-cache -qtf "$PREFIX/share/icons/hicolor" 2>/dev/null || true
have update-desktop-database && $SUDO update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true
echo local | $SUDO tee "$MARKER_DIR/install-kind" >/dev/null
((SYSTEM)) && install_updater
check_runtime_deps

enable_service() {
  if have systemctl && [[ -d /run/systemd/system ]]; then
    if ((SYSTEM)); then as_root systemctl --global enable display00d.service || true; fi
    if ! systemctl --user show-environment >/dev/null 2>&1; then
      # SSH sin sesión de systemd, contenedor...: no hay bus de usuario al que hablar.
      say "No hay sesión de systemd de usuario ahora; el servicio se activará en el próximo inicio de sesión (o al abrir 'display00')."
      return 0
    fi
    systemctl --user daemon-reload 2>/dev/null || true
    if ((SYSTEM)); then
      systemctl --user restart --no-block display00d.service 2>/dev/null || true
    else
      systemctl --user enable display00d.service 2>/dev/null || true
      # --no-block: cuando el daemon se actualiza a sí mismo esto corre dentro de su cgroup
      # y el reinicio mataría a nuestro padre mientras esperamos el trabajo.
      systemctl --user restart --no-block display00d.service 2>/dev/null \
        || say "No se pudo iniciar el servicio ahora; arrancará en el próximo inicio de sesión."
    fi
    return 0
  fi
  say "Sin systemd: se escribe un autoarranque XDG"
  $SUDO mkdir -p "$(dirname "$AUTOSTART")"
  $SUDO tee "$AUTOSTART" >/dev/null <<EOF2
[Desktop Entry]
Type=Application
Name=Display00 (daemon)
Exec=$(desktop_exec "$PREFIX/bin/display00d")
X-GNOME-Autostart-enabled=true
NoDisplay=true
EOF2
  # Hyprland no ejecuta el autoarranque XDG: el fichero de monitores de Display00 lleva
  # la orden de arrancar el daemon (lo mantiene la app, ver config::autostart_block).
  if ((SYSTEM)); then
    say "Cada usuario: al abrir 'display00' por primera vez queda configurado el arranque con Hyprland."
    return 0
  fi
  hypr_autostart "$PREFIX/bin/display00d"
}

# >>> hypr_autostart
# Marca del modo sin systemd y bloque de arranque en el fichero de monitores (mismo
# texto que config::autostart_block; un test de Rust lo comprueba).
hypr_autostart() {
  local bin=$1 dir="${XDG_CONFIG_HOME:-$HOME/.config}/hypr" f q block
  mkdir -p "$HOME/.local/share/display00"
  printf '%s' "$bin" > "$HOME/.local/share/display00/hyprland-autostart"
  q=${bin//\'/\'\\\'\'}
  q="'$q'"
  if [[ -f $dir/hyprland.lua ]]; then
    f=$dir/monitors.lua
    q=${q//\\/\\\\}
    q=${q//\"/\\\"}
    block=$'\n-- >>> display00d: arranque con Hyprland (sistema sin systemd)\nhl.on("hyprland.start", function()\n    hl.exec_cmd("'"$q"$'")\nend)\n-- <<< display00d\n'
  else
    f=$dir/monitors.conf
    block=$'\n# >>> display00d: arranque con Hyprland (sistema sin systemd)\nexec-once = '"${q//#/##}"$'\n# <<< display00d\n'
  fi
  if [[ -f $f ]] && ! grep -q '>>> display00d: arranque con Hyprland' "$f"; then
    f=$(readlink -f "$f")
    printf '%s' "$block" >> "$f"
  fi
  say "Sin systemd: Display00 arrancará con Hyprland desde $(basename "$f") (la config principal debe incluirlo: la app lo ofrece)."
}
# <<< hypr_autostart
enable_service

say "Instalado. Abre 'display00'."
warn_path
