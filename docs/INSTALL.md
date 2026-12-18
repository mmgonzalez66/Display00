# Instalación

Todos los paquetes se publican en la página de [Releases](https://github.com/mmgonzalez66/Display00/releases/latest). Los nombres de archivo de la versión 0.6.2 son:

| Archivo | Para |
|---|---|
| `Display00_0.6.2_amd64.deb` | Debian, Ubuntu y derivadas |
| `Display00-0.6.2-1.x86_64.rpm` | Fedora, openSUSE |
| `Display00_0.6.2_amd64.AppImage` | cualquier distro x86_64 |
| `display00-0.6.2-linux-x86_64.tar.gz` | binarios + unidad systemd + `.desktop` + iconos |
| `SHA256SUMS` | sumas de verificación de todo lo anterior |
| `SHA256SUMS.minisig` | firma minisign de `SHA256SUMS` |

> En versiones posteriores el número cambia en el nombre del archivo. Los comandos usan `releases/latest/download/<archivo>`; sustituye `0.6.2` por la versión actual.

Requisitos comunes: Hyprland (Lua 0.55+ o `hyprland.conf` clásico), `webkit2gtk-4.1` y GTK 3. Los paquetes `.deb` y `.rpm` ya los declaran como dependencias.

### Compatibilidad de los binarios publicados

Los binarios de la release (`.deb`, `.rpm`, AppImage y tar.gz) se compilan en Ubuntu 22.04 y necesitan **glibc 2.35 o superior** y arquitectura **x86_64**. La release lo comprueba al publicar.

| Sistema | ¿Binarios publicados? |
|---|---|
| Debian 12+, Ubuntu 22.04+, Pop!_OS, Mint 21+ | sí |
| Fedora, Nobara | sí (`.rpm`) |
| openSUSE Tumbleweed / Leap 15.6+ | sí (`.rpm`; antes de 0.4.8 fallaba por el nombre de la dependencia: usa AppImage / tar.gz) |
| Arch, Manjaro, EndeavourOS, CachyOS, Artix | AUR / `makepkg` (también AppImage y tar.gz) |
| NixOS / Nix | flake (x86_64 y aarch64) |
| Void (glibc), Gentoo | AppImage / tar.gz / `install.sh` |
| Debian 11, RHEL/Alma/Rocky 9 y anteriores (glibc < 2.35) | no: compila desde el código |
| Void-musl, Alpine (musl) | no: solo compilando desde el código (`install.sh`); sin actualización automática |
| aarch64 (ARM) | no hay binarios: compila desde el código, AUR o Nix; sin actualización automática |

### Dependencias de ejecución (tar.gz y AppImage)

Los `.deb` y `.rpm` declaran sus dependencias. El **tar.gz** y el **AppImage** **no son autocontenidos**: usan WebKitGTK 4.1, GTK 3 y fontconfig del sistema. Con el tar.gz, `install.sh` comprueba con `ldd` las librerías que faltan y las instala (pide confirmación; `--no-deps` solo indica el comando). A mano:

| Distro | Paquetes |
|---|---|
| Arch y derivadas | `webkit2gtk-4.1 gtk3` |
| Debian, Ubuntu y derivadas | `libwebkit2gtk-4.1-0 libgtk-3-0` |
| Fedora | `webkit2gtk4.1 gtk3` |
| openSUSE | `libwebkit2gtk-4_1-0 gtk3` |
| Void | `libwebkit2gtk41 gtk+3` |

Si falta `libwebkit2gtk-4.1.so.0`, o el AppImage se queja de fontconfig, instala esos paquetes (y `fontconfig` si hace falta).

### Distros probadas

Instalación, arranque y desinstalación probados en contenedores con la release 0.4.8:

| Distro | Formato | Resultado |
|---|---|---|
| Debian 12 y 13 | `.deb` | OK |
| Ubuntu 22.04 y 24.04 | `.deb` | OK |
| Fedora 41 y 42 | `.rpm` | OK |
| openSUSE Tumbleweed | `.rpm` | corregido (la dependencia se declaraba con nombres de Fedora; ahora es por soname) |
| Arch, Void | tar.gz | OK (con las dependencias de ejecución anteriores) |
| Alpine (musl) | — | no soportado |

## Índice

- [Verificar la descarga](#verificar-la-descarga)
- [Servicio siempre activo](#servicio-siempre-activo)
- [Debian, Ubuntu, Kali, Pop!_OS, Mint (.deb)](#debian-ubuntu-kali-pop_os-mint-deb)
- [Fedora y openSUSE (.rpm)](#fedora-y-opensuse-rpm)
- [Arch, Manjaro, EndeavourOS](#arch-manjaro-endeavouros)
- [NixOS y Nix](#nixos-y-nix)
- [Cualquier distro: AppImage](#cualquier-distro-appimage)
- [Cualquier distro: tar.gz](#cualquier-distro-targz)
- [Cualquier distro: desde el código (install.sh)](#cualquier-distro-desde-el-código-installsh)
- [Sin systemd (Void, Artix, Gentoo)](#sin-systemd-void-artix-gentoo)
- [Después de instalar](#después-de-instalar)
- [Actualizar](#actualizar)
- [Actualizaciones automáticas](#actualizaciones-automáticas)
- [Desinstalar](#desinstalar)

## Verificar la descarga

Descarga el archivo y `SHA256SUMS` en la misma carpeta y comprueba solo el que te interesa:

```sh
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
```

Debe mostrar `OK` junto al archivo descargado.

Para comprobar además que la release es auténtica, verifica la firma de `SHA256SUMS` con [minisign](https://jedisct1.github.io/minisign/). La clave pública está en `packaging/minisign.pub` del repositorio:

```
untrusted comment: minisign public key 355583E95D3236CD
RWTNNjJd6YNVNRdXLAtV1NS4krsMJI2RZLLsVlIlsKxDc6ozSHrV0YdF
```

```sh
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/SHA256SUMS.minisig
minisign -Vm SHA256SUMS -P RWTNNjJd6YNVNRdXLAtV1NS4krsMJI2RZLLsVlIlsKxDc6ozSHrV0YdF
sha256sum -c --ignore-missing SHA256SUMS
```

`minisign` debe indicar que la firma y el comentario son correctos; después, `sha256sum` debe mostrar `OK` para tu archivo.

## Servicio siempre activo

El servicio de usuario `display00d` debe estar activo siempre, aunque no abras la app. Cómo queda según la instalación:

| Instalación | Qué ocurre |
|---|---|
| `.deb` / `.rpm` / AUR | el paquete lo habilita para **todos los usuarios** (`systemctl --global enable display00d`) y lo inicia ya en las sesiones abiertas; sin systemd en marcha no hace nada y la app lo arranca con Hyprland (ver [Sin systemd](#sin-systemd-void-artix-gentoo)) |
| `install.sh` | se habilita para tu usuario; con `--system`, de forma global |
| AppImage | la app instala y arranca el servicio al abrirla (y lo comprueba cada vez que se abre) |
| NixOS / Home Manager | lo hace el módulo |

Qué hace el servicio:

- Al conectar una pantalla aplica la mejor configuración: la recordada o, si es nueva, su máxima resolución y frecuencia.
- Recuerda por monitor y por combinación de monitores posición, resolución, frecuencia, escala, rotación, VRR y duplicado.
- Aprende también los cambios hechos fuera de Display00, una vez que llevan unos segundos estables.
- Vuelve a aplicar tu configuración tras `hyprctl reload`.
- Mantiene actualizado el archivo de monitores, para que al iniciar sesión ya salga bien.
- Gestiona el modo tapa y consume casi nada en reposo.
- En AppImage, `install.sh` de usuario y Nix (con `autoUpdate`), busca e instala las versiones nuevas (ver [Actualizaciones automáticas](#actualizaciones-automáticas)).

Comprobarlo:

```sh
systemctl --user status display00d
journalctl --user -u display00d -f
```

## Debian, Ubuntu, Kali, Pop!_OS, Mint (.deb)

Compatible con Debian 12+ y Ubuntu 22.04+ (el paquete se compila en Ubuntu 22.04, glibc 2.35).

```sh
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00_0.6.2_amd64.deb
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
sudo apt install ./Display00_0.6.2_amd64.deb
```

`apt` resuelve `libwebkit2gtk-4.1-0` y `libgtk-3-0`. Instala `/usr/bin/display00`, `/usr/bin/display00d` y la unidad `/usr/lib/systemd/user/display00d.service`, que el paquete habilita para todos los usuarios (ver [Servicio siempre activo](#servicio-siempre-activo)).

Después: `display00`

## Fedora y openSUSE (.rpm)

```sh
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00-0.6.2-1.x86_64.rpm
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
```

Fedora:

```sh
sudo dnf install ./Display00-0.6.2-1.x86_64.rpm
```

openSUSE (el paquete no está firmado):

```sh
sudo zypper install --allow-unsigned-rpm ./Display00-0.6.2-1.x86_64.rpm
```

Dependencias declaradas por soname (`libwebkit2gtk-4.1.so.0` y `libgtk-3.so.0`), que resuelven igual en Fedora y openSUSE. **Versiones 0.4.8 y anteriores en openSUSE:** declaraban `webkit2gtk4.1`, un nombre de Fedora que zypper no encuentra; instala `libwebkit2gtk-4_1-0` y `gtk3` y usa el [AppImage](#cualquier-distro-appimage) o el [tar.gz](#cualquier-distro-targz). Instala `/usr/bin/display00` y `/usr/bin/display00d`.

Después: `display00`

## Arch, Manjaro, EndeavourOS

**Opción garantizada: `makepkg` desde el repositorio**

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/mmgonzalez66/Display00
cd Display00/packaging/arch
makepkg -si
```

Este `PKGBUILD` descarga el tarball de la etiqueta `v0.6.2` de GitHub (necesita que esa etiqueta exista) y compila con `rust`, `nodejs` y `pnpm`. Para compilar la rama principal, usa `PKGBUILD-git`:

```sh
cp PKGBUILD-git PKGBUILD   # en una carpeta de trabajo limpia
makepkg -si
```

**AUR** (puede que el paquete aún no esté publicado; si el comando no lo encuentra, usa `makepkg`):

```sh
yay -S display00        # versión estable
yay -S display00-git    # última versión del repositorio
# o con paru:
paru -S display00
```

Dependencias en tiempo de ejecución: `webkit2gtk-4.1`, `gtk3`, `glib2`. Opcionales: `hyprland`, `hyprlock` (bloqueo del modo tapa), `systemd` (servicio de usuario; en Artix u otras bases sin systemd el daemon arranca con Hyprland desde el archivo de monitores, ver [Sin systemd](#sin-systemd-void-artix-gentoo)), `polkit` (instalar actualizaciones desde la app). El paquete instala `/usr/bin/display00`.

Después: `display00`

## NixOS y Nix

Probar sin instalar:

```sh
nix run github:mmgonzalez66/Display00#display00-bin   # binario precompilado (rápido, x86_64)
nix run github:mmgonzalez66/Display00                 # compilado desde el código (Rust + pnpm)
```

`display00-bin` es el tar.gz firmado de la última release, sin compilar nada: tarda segundos en lugar de varios minutos. Se actualiza solo al publicar cada versión (`nix/release.json`). El paquete compilado (`display00`) es el que se usa por defecto y funciona también en `aarch64-linux`. Ambos instalan la entrada de escritorio (aparece en tu lanzador de aplicaciones), los iconos y la unidad de usuario.

**Se actualiza solo, como en el resto de distros** (x86_64, opción `autoUpdate`, activada por defecto): el servicio instala cada versión nueva firmada en `~/.local/share/display00/nix`, preparada para las librerías de tu sistema, y el paquete la usa en lugar de la de la store sin necesidad de `nixos-rebuild`. Si un `nixos-rebuild` trae una versión igual o más nueva, o cambia las librerías, vuelve a usar la de la store. Para un sistema puramente declarativo: `programs.display00.autoUpdate = false;` (entonces se actualiza con `nix flake update`).

> Si al compilar ves un error de hash de `pnpmDeps` (`got: sha256-...`), abre una incidencia: el CI lo comprueba en cada cambio de dependencias, pero mientras tanto puedes usar `display00-bin`.

### Flake con módulo NixOS

```nix
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.display00.url = "github:mmgonzalez66/Display00";
  inputs.display00.inputs.nixpkgs.follows = "nixpkgs";

  outputs = { nixpkgs, display00, ... }: {
    nixosConfigurations.mi-equipo = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        display00.nixosModules.default
        {
          programs.display00.enable = true;
          programs.display00.prebuilt = true;   # binario de la release, sin compilar (opcional)
        }
      ];
    };
  };
}
```

Instala el paquete y crea y habilita el servicio de usuario `display00d` (arranca al iniciar sesión, con `default.target`, y también con `graphical-session.target`; así funciona con y sin UWSM). Opciones: `programs.display00.enable`, `programs.display00.autoUpdate` (por defecto `true`: se actualiza sola sin reconstruir; solo x86_64), `programs.display00.prebuilt` (por defecto `false`: usa el binario precompilado de la última release en lugar de compilar; solo x86_64) y `programs.display00.package` (para fijar un paquete concreto).

### Home Manager

```nix
{
  imports = [ inputs.display00.homeManagerModules.default ];

  programs.display00 = {
    enable = true;
    hyprlandInclude = true;   # añade el source de monitors.conf a Hyprland
    prebuilt = true;          # opcional: binario precompilado, sin compilar
  };
}
```

`hyprlandInclude` (por defecto `false`) añade `source = ~/.config/hypr/monitors.conf` a `wayland.windowManager.hyprland.extraConfig`, y solo se aplica si `wayland.windowManager.hyprland.enable = true`. Es necesario porque con Home Manager la configuración de Hyprland es de solo lectura y la app no puede añadir la línea sola. Si usas una configuración Lua a mano, añade tú el `require("monitors")` (ver [más abajo](#hacer-que-hyprland-cargue-el-archivo-de-monitores)).

Con Nix, `display00` queda en el `PATH` del perfil o del sistema (al instalar el paquete o con `programs.display00.enable`). Después: `display00`

## Cualquier distro: AppImage

```sh
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00_0.6.2_amd64.AppImage
chmod +x Display00_0.6.2_amd64.AppImage
./Display00_0.6.2_amd64.AppImage
```

- Las AppImage necesitan **FUSE 2** (`libfuse2` / `libfuse2t64` en Debian/Ubuntu 24.04+, `fuse2` en Arch, `fuse` en Fedora, `libfuse2` en openSUSE, `fuse` en Void). Sin FUSE, ejecuta con:

  ```sh
  ./Display00_0.6.2_amd64.AppImage --appimage-extract-and-run
  ```

  (la actualización automática y el servicio siguen funcionando: el daemon se copia a `~/.local/share/display00/`).

- La AppImage incluye `display00d`. Al abrirse, la app lo **copia a `~/.local/share/display00/display00d`** y crea la unidad de usuario (o, sin systemd, el arranque con Hyprland) apuntando a esa copia, para que no dependa de la ubicación del AppImage.
- No se integra en el menú de aplicaciones por sí sola. Para tener el comando `display00`, entrada de menú e icono, usa el `install.sh` (desde un clon del repositorio):

  ```sh
  ./scripts/install.sh --appimage /ruta/Display00_0.6.2_amd64.AppImage
  ```

  Lo instala como `~/.local/bin/display00` (con `.desktop` e icono); `--uninstall` lo elimina. Alternativa manual, solo el comando:

  ```sh
  install -Dm755 Display00_*.AppImage ~/.local/bin/display00
  ```

Después: `display00` (asegúrate de que `~/.local/bin` está en el `PATH`).

## Cualquier distro: tar.gz

```sh
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/display00-0.6.2-linux-x86_64.tar.gz
tar xzf display00-0.6.2-linux-x86_64.tar.gz
cd display00-0.6.2-linux-x86_64
```

Contiene `display00`, `display00d`, `display00d.service`, `display00.desktop`, `icons/`, `install.sh`, `LICENSE` y `README.md`. La forma recomendada es el `install.sh` incluido, que **no compila nada** (instala los binarios que lleva al lado), crea la unidad de usuario con la ruta correcta, deja el marcador que permite la actualización automática y activa el servicio:

```sh
./install.sh            # en ~/.local, sin sudo
./install.sh --system   # en /usr/local (usa sudo o doas)
```

Instalación manual equivalente en `~/.local`:

```sh
install -Dm755 display00  ~/.local/bin/display00
install -Dm755 display00d ~/.local/bin/display00d
install -Dm644 display00.desktop ~/.local/share/applications/display00.desktop
install -Dm644 icons/display00.svg ~/.local/share/icons/hicolor/scalable/apps/display00.svg
mkdir -p ~/.config/systemd/user
sed "s|^ExecStart=.*|ExecStart=$HOME/.local/bin/display00d|" display00d.service > ~/.config/systemd/user/display00d.service
systemctl --user daemon-reload
```

(la instalación manual no deja el marcador `install-kind`, así que no se actualiza sola). Asegúrate de que `~/.local/bin` está en tu `PATH`. Después: `display00`

> Los binarios del tar.gz se enlazan contra `webkit2gtk-4.1` y glibc ≥ 2.35. `install.sh` comprueba con `ldd` que las librerías estén y, si faltan, las instala o te da el comando exacto (ver [Dependencias de ejecución](#dependencias-de-ejecución-targz-y-appimage)). Con `--system` sin systemd, el autoarranque se escribe en `/etc/xdg/autostart` y no se crea la unidad de systemd.

## Cualquier distro: desde el código (install.sh)

Compila e instala desde un clon del repositorio. Detecta tu gestor de paquetes (apt, dnf, zypper, pacman, xbps, emerge, apk), instala las dependencias de compilación (pide confirmación), comprueba Rust ≥ 1.88 y Node ≥ 20 (instala `rustup` y activa `pnpm` si hace falta) y compila.

```sh
git clone https://github.com/mmgonzalez66/Display00
cd Display00
./scripts/install.sh
```

| Opción | Efecto |
|---|---|
| *(ninguna)* | instala en `~/.local` (binarios en `~/.local/bin`, unidad en `~/.config/systemd/user`) |
| `--system` | instala en `/usr/local` usando `sudo` o `doas` (unidad en `/etc/systemd/user`) |
| `-y`, `--yes` | no pregunta (instala dependencias y rustup sin confirmar) |
| `--no-deps` | no intenta instalar dependencias del sistema (instálalas tú: Rust ≥ 1.88, Node 20.19+ o 22.12+, pnpm y los paquetes `-devel` de WebKitGTK 4.1 y GTK 3) |
| `--appimage RUTA` | instala un AppImage como `~/.local/bin/display00` (o `/usr/local/bin` con `--system`), con `.desktop` e icono; sin compilar |
| `--uninstall` | desinstala (con el mismo `--system` que se usó al instalar) |
| `-h`, `--help` | ayuda |

El comando queda en `~/.local/bin/display00` (o `/usr/local/bin` con `--system`); el script avisa si `~/.local/bin` no está en el `PATH`. Después: `display00`

En NixOS el script se niega y remite al flake.

## Sin systemd (Void, Artix, Gentoo)

`display00d` funciona con cualquier init (runit, OpenRC, s6, dinit...). No hay servicio de usuario propio para ellos: la app y `install.sh` lo arrancan **con Hyprland desde el archivo de monitores de Display00**. Qué hace la app según el entorno:

| Entorno | Qué hace la app al abrirse o al cambiar un ajuste |
|---|---|
| Unidad aportada por paquete/NixOS | `systemctl --user start display00d` (si el paquete ya la activó para todos) o `enable --now` |
| systemd de usuario, sin unidad | copia el binario si hace falta, escribe `~/.config/systemd/user/display00d.service` y la activa |
| **Sin systemd de usuario** (Void, Artix, Gentoo-OpenRC, SSH sin sesión, contenedores) | arranca el daemon al momento (pid en `$XDG_RUNTIME_DIR/display00d.pid` o `~/.local/state/display00/run/display00d.pid`), escribe `~/.config/autostart/display00d.desktop` y añade al archivo de monitores (`monitors.conf` / `monitors.lua`) un bloque que lo arranca con Hyprland |

Hyprland **no ejecuta el autoarranque XDG**, por eso el arranque va en el archivo de monitores, que Display00 ya genera y mantiene (nunca se toca tu `hyprland.conf`/`hyprland.lua` para esto). El bloque queda así:

```ini
# >>> display00d: arranque con Hyprland (sistema sin systemd)
exec-once = '/home/tú/.local/bin/display00d'
# <<< display00d
```

```lua
-- >>> display00d: arranque con Hyprland (sistema sin systemd)
hl.on("hyprland.start", function()
    hl.exec_cmd("'/home/tú/.local/bin/display00d'")
end)
-- <<< display00d
```

Solo funciona si tu configuración principal **incluye** el archivo de monitores (`source = ~/.config/hypr/monitors.conf` o `require("monitors")`): la app lo ofrece con un aviso y lo añade al pulsar el botón (o al «tomar el control» de los monitores). Ajustes → Acerca de → Servicio indica si falta. Si prefieres otra vía, `dex -a` (ejecuta los autoarranques XDG) también sirve. Lanzar el daemon dos veces no es un problema: la segunda copia espera, sin hacer nada, a que termine la primera.

En Void, instala `elogind` (o `seatd` + sesión propia) para que existan `XDG_RUNTIME_DIR` y el socket de Hyprland; en Gentoo-OpenRC, `elogind` también. Sin `XDG_RUNTIME_DIR` el pid va a `~/.local/state/display00/run/display00d.pid`.

Sin systemd, el bloqueo de la tapa en logind necesita `elogind-inhibit` (o `systemd-inhibit`); si no existe, el daemon avisa en su log y la tapa seguirá gestionándola el sistema. Los logs van a la salida del proceso (con `exec-once`, a la de Hyprland).

## Después de instalar

Con cualquier paquete basta con **abrir Display00** desde el menú de aplicaciones (o con `display00`): el asistente de primer arranque configura el resto, sin terminal. Las secciones siguientes son solo para hacerlo a mano.

### Hacer que Hyprland cargue el archivo de monitores

Display00 guarda tu disposición en `~/.config/hypr/monitors.lua` (config Lua, si existe `hyprland.lua`) o `~/.config/hypr/monitors.conf` (clásica). Hyprland **debe cargarlo** o los cambios se perderán al reiniciar.

- **Automático:** al abrir la app aparece un aviso con el botón **Añadirlo automáticamente**. Hace una copia de tu configuración principal en `~/.local/state/display00/backups/` (la primera versión previa se conserva siempre como `.display00-orig`) y añade la línea.
- **Manual, Lua** (`~/.config/hypr/hyprland.lua`):

  ```lua
  require("monitors")
  ```

- **Manual, clásica** (`~/.config/hypr/hyprland.conf`):

  ```ini
  source = ~/.config/hypr/monitors.conf
  ```

- **Home Manager:** `programs.display00.hyprlandInclude = true;` o bien

  ```nix
  wayland.windowManager.hyprland.extraConfig = ''
    source = ~/.config/hypr/monitors.conf
  '';
  ```

Si tu configuración ya tiene reglas `monitor=` o `hl.monitor`, colócala **antes** de la línea de Display00, o elimínalas, para que no se pisen.

### Activar el servicio

Normalmente no hay que hacer nada: el servicio ya queda habilitado al instalar (ver [Servicio siempre activo](#servicio-siempre-activo)) y la app lo activa si no lo estuviera. Para hacerlo a mano:

```sh
systemctl --user enable --now display00d
systemctl --user status display00d
journalctl --user -u display00d -f
```

Si instalaste con el flake de NixOS o Home Manager, el servicio ya viene definido.

## Actualizar

| Método | Cómo |
|---|---|
| `.deb` / `.rpm` | descarga la nueva versión e instálala igual (`sudo apt install ./nuevo.deb`, `sudo dnf install ./nuevo.rpm`) |
| AUR / makepkg | `yay -Syu` o repite `git pull && makepkg -si` en `packaging/arch` |
| Nix | `nix flake update display00` y reconstruye |
| Cualquiera | `display00d --update-now` busca e instala la última versión ahora (pide permisos si hacen falta) |
| AppImage | se actualiza sola (ver [Actualizaciones automáticas](#actualizaciones-automáticas)); a mano, descarga el nuevo archivo: la app reemplaza la copia de `~/.local/share/display00/display00d` si cambió |
| `install.sh` | `git pull && ./scripts/install.sh` |

Todas las instalaciones x86_64 con glibc (incluidas AUR y Nix) también se actualizan solas (ver [Actualizaciones automáticas](#actualizaciones-automáticas)). Tras actualizar a mano, reinicia el servicio: `systemctl --user restart display00d`.

## Actualizaciones automáticas

Cada versión publicada en GitHub va **firmada con minisign** (`SHA256SUMS` + `SHA256SUMS.minisig`). Las versiones sin firma válida **no se instalan nunca**. Cómo se actualiza cada instalación:

| Instalación | Actualización |
|---|---|
| `.deb` / `.rpm` / AUR (`display00`) / `install.sh --system` | un temporizador del sistema, `display00-update.timer` (root), comprueba cada 6 h e instala solo (AUR: el `.pkg.tar.zst` firmado de la release, con `pacman -U`); se omite si **cualquier** usuario tiene desactivado «Actualizar automáticamente». `install.sh --system` sin systemd usa una tarea de cron (`/etc/cron.d/display00`) |
| AppImage / `install.sh` (usuario) | el propio servicio `display00d` consulta la API de GitHub cada hora y, entre medias, mira cada minuto si hay versión nueva (sin gastar el cupo de la API); la instala en segundo plano en cuanto se publica |
| Nix (`autoUpdate`, por defecto) | igual que el AppImage: el servicio la instala en `~/.local/share/display00/nix` y el paquete la usa sin reconstruir |
| Nix con `autoUpdate = false`, aarch64 | `nix flake update` y reconstruir |
| `display00-git` (AUR) y compilado desde el código | `git pull` (y volver a compilar) |

Todo funciona aunque no abras nunca la app: el servicio o el temporizador comprueban, instalan y reinician el servicio con la versión nueva.

Conexiones a internet (solo con GitHub):

- **Servicio de usuario** (AppImage, `install.sh` de usuario, Nix con `autoUpdate`): consulta `api.github.com/repos/mmgonzalez66/Display00/releases/latest` cada hora (la primera, 2 min después de arrancar si la anterior fue hace más de una hora) y, entre medias, hace cada minuto una petición `HEAD` a `github.com/mmgonzalez66/Display00/releases/latest`.
- **Temporizador del sistema** (`.deb`, `.rpm`, AUR, `install.sh --system`): consulta la API 10 min después de arrancar el equipo y luego cada 6 h (con hasta 30 min de retraso aleatorio).
- **App**: consulta la API al pulsar **Buscar actualizaciones** o **Instalar ahora** y, al abrirse, solo si nunca se ha comprobado.
- Solo cuando hay una versión nueva se descargan `SHA256SUMS`, `SHA256SUMS.minisig` y el paquete que corresponde.

Con **Actualizar automáticamente** desactivado, ni el servicio ni el temporizador se conectan; la app, solo en los casos anteriores.

En la app: **Ajustes → Actualizaciones** muestra la versión, permite buscar, **instalar ahora** (solo donde Display00 puede instalarla; si no, explica cómo actualizar) y tiene el interruptor **Actualizar automáticamente**. Si hay una versión nueva que no se instala sola (Nix sin `autoUpdate`, código, o con el interruptor desactivado), aparece un aviso en la barra. Cuando se instala una versión nueva con la app abierta (en segundo plano o con **Instalar ahora**), la app se reinicia sola con la versión nueva; si tienes cambios sin aplicar o una prueba pendiente de confirmar, espera a que termines.

Con `.deb`/`.rpm`/AUR/`install.sh --system`:

```sh
systemctl status display00-update.timer          # estado del temporizador
sudo systemctl start display00-update.service    # forzar una comprobación ahora
```

Requisitos y límites:

- Se necesita `curl` (o `wget`); respetan `https_proxy`. El temporizador de root no hereda tu entorno: para un proxy usa `sudo systemctl edit display00-update.service` y añade `Environment=https_proxy=http://proxy:3128`.
- Si GitHub limita las consultas (HTTP 403/429) la app lo indica y reintenta a los 15 min.
- La primera versión que se actualiza sola en AUR, en Nix y en `install.sh --system` es la 0.5.6: desde una anterior, actualiza esa vez a mano.
- Desde la app, `.deb`/`.rpm`/AUR piden permisos con `pkexec`: hace falta `polkit` y un agente de autenticación en la sesión (si no, actualiza a mano o espera al temporizador).
- No se instala nada si la glibc del sistema es < 2.35, en arquitecturas distintas de x86_64 ni en musl.

**Desactivarlas:** el interruptor de la app; con el temporizador también `sudo systemctl disable --now display00-update.timer`; en Nix, `programs.display00.autoUpdate = false`.

## Desinstalar

Tus ajustes y la memoria de monitores (`~/.config/display00/`, `~/.local/state/display00/`) no se borran automáticamente; elimínalos si lo deseas. Antes, desactiva el servicio:

```sh
systemctl --user disable --now display00d
```

| Método | Comando |
|---|---|
| `.deb` | `sudo apt remove display00` |
| `.rpm` | `sudo dnf remove display00` / `sudo zypper remove display00` |
| Arch | `sudo pacman -R display00` (o `display00-git`) |
| Nix / Home Manager | quita `programs.display00.enable` y reconstruye |
| AppImage | borra el archivo, `~/.local/share/display00/` y `~/.config/systemd/user/display00d.service` (o `~/.config/autostart/display00d.desktop`) |
| `install.sh` | `./scripts/install.sh --uninstall` (añade `--system` si instalaste así) |

`./scripts/install.sh --uninstall` borra también la unidad de usuario, el autoarranque XDG, el fichero de pid, `~/.local/share/display00/` y el bloque de arranque del archivo de monitores (modo sin systemd). Los paquetes deb/rpm/pacman borran al desinstalarse el estado y la caché del actualizador de root (`/var/lib/display00`, `/var/cache/display00`). Sin `install.sh` y sin systemd, elimina también `~/.config/autostart/display00d.desktop` y el bloque `>>> display00d … <<< display00d` del archivo de monitores. La línea `source`/`require("monitors")` de tu configuración de Hyprland puedes dejarla o quitarla; el archivo `monitors.lua`/`monitors.conf` también es tuyo. Si dejaste que Display00 **tomara el control**, tus reglas `monitor` anteriores siguen comentadas con `[Display00] desactivado:` (tus monitores siguen configurados por `monitors.conf`/`monitors.lua`). Para recuperarlas, antes de desinstalar usa **Ajustes → Pantallas → Restaurar configuración anterior**; también hay una copia de seguridad de cada fichero tocado.
