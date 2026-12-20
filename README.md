<p align="center"><img src="assets/logo.svg" width="128" alt="Display00"></p>

<h1 align="center">Display00</h1>

<p align="center">Gestor de pantallas para <b>Hyprland</b>: ligero, sin cuentas ni telemetría y con memoria.</p>

<p align="center">
  <a href="https://github.com/mmgonzalez66/Display00/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/mmgonzalez66/Display00"></a>
  <a href="LICENSE"><img alt="Licencia MIT" src="https://img.shields.io/github/license/mmgonzalez66/Display00"></a>
  <a href="https://github.com/mmgonzalez66/Display00/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/mmgonzalez66/Display00/actions/workflows/ci.yml/badge.svg"></a>
</p>

## English summary

Display00 is a lightweight display-settings app for Hyprland: a Tauri 2 GUI (`display00`) plus a tiny Rust daemon (`display00d`) run as a user service. No accounts or telemetry; the only network access is the update check against GitHub (on by default, can be turned off in Settings). It remembers each monitor by EDID, auto-configures newly plugged monitors at their max resolution/refresh, offers a safe lid mode (internal screen off when closing the lid with an external monitor), mirroring, snapping layout canvas and Windows-style 15 s confirm-or-revert. Works with Hyprland's Lua config (0.55+) and classic `hyprland.conf`. The UI and docs are in Spanish. Packages (deb, rpm, AppImage, tar.gz, AUR, Nix flake) are on the [Releases page](https://github.com/mmgonzalez66/Display00/releases/latest); see [docs/INSTALL.md](docs/INSTALL.md).

## Qué es

Display00 es una aplicación de ajustes de pantalla para Hyprland. Se compone de:

- **`display00`**: la interfaz gráfica (Tauri 2 + React; usa el WebKitGTK del sistema, sin Chromium embebido).
- **`display00d`**: un daemon mínimo (sin interfaz) que se ejecuta como servicio de usuario y se encarga de la autoconfiguración, del modo tapa y, en AppImage, `install.sh` de usuario y Nix con `autoUpdate`, de las actualizaciones automáticas.

Sin cuentas ni telemetría. La gestión de pantallas es local; lo único que se conecta a internet es la búsqueda de actualizaciones en GitHub, que está activada por defecto:

- El daemon (AppImage, `install.sh` de usuario y Nix con `autoUpdate`) consulta la API de GitHub cada hora y, entre medias, hace cada minuto una petición `HEAD` a la página de la última release. Con `.deb`, `.rpm`, AUR e `install.sh --system`, la consulta la hace un temporizador del sistema cada 6 h.
- La app consulta al pulsar **Buscar actualizaciones** o **Instalar ahora** y, al abrirse, solo si nunca se ha comprobado.
- Si hay una versión nueva, se descargan de GitHub sus sumas, su firma y el paquete.

Se desactiva con el interruptor **Ajustes → Actualizaciones → Actualizar automáticamente**: así ni el daemon ni el temporizador consultan nada, y la app solo lo hace cuando pulsas sus botones (o al abrirla, si nunca se ha comprobado). En Nix: `programs.display00.autoUpdate = false`. Detalles en [Actualizaciones automáticas](docs/INSTALL.md#actualizaciones-automáticas).

## Funciones

**Pantallas y disposición**
- Lienzo con los monitores a escala, arrastrables, con imán a bordes, alineaciones y centros (con guías). **Ctrl** mueve sin imán.
- Resolución y frecuencia separadas, escala en % (solo las válidas para el modo), rotación, VRR y activar/desactivar cada pantalla.
- Botón **Organizar** (pantallas en fila sin huecos) y **deshacer** (Ctrl+Z).
- Aplicar en caliente con confirmación: si no confirmas en **15 s**, se revierte solo (la cuenta atrás corre en el backend, así que funciona aunque te quedes sin imagen).
- Se guarda en `~/.config/hypr/monitors.lua` (o `monitors.conf`) con copia en `~/.local/state/display00/backups/` (la primera versión previa se conserva siempre como `.display00-orig`), conservando las reglas de monitores desconectados.

**Asistente de primer arranque**
- La primera vez que abres la app (sin `~/.config/display00/settings.json`) un asistente te guía: Bienvenida, Tu sistema, autoconfiguración, modo tapa (solo portátiles) y Listo. Se muestra una sola vez (saltarlo también cuenta).
- Sin terminal: tras instalar cualquier paquete, abre Display00 desde el menú de aplicaciones y el asistente hace el resto.

**Autoconfiguración (Display00 gestiona tus pantallas)**
- Al activarla, Display00 toma el control de la configuración de monitores: **desactiva** (comenta, nunca borra) tus reglas anteriores, con copia de seguridad, y escribe las suyas. Se puede deshacer con **Restaurar configuración anterior**.
- Si tu configuración de Hyprland es de solo lectura (NixOS / Home Manager), la app te indica qué líneas quitar o comentar a mano.

**Memoria y autoconfiguración**
- Cada monitor se identifica por su EDID (fabricante, modelo, nº de serie) y recuerda resolución, refresco, escala, rotación, VRR y posición.
- Cada combinación de monitores recuerda su disposición exacta y la restaura al reconectarla.
- Un monitor nuevo se configura a su máxima resolución y máxima tasa de refresco, a la derecha del resto.

**Modo tapa** (portátiles)
- Al cerrar la tapa con un monitor HDMI/DisplayPort activo, ese pasa a ser el único; al abrirla todo vuelve.
- Si se apaga el externo con la tapa cerrada, el equipo **no se suspende**: la interna se reactiva (tras 3 s de gracia) con DPMS apagado y se bloquea la sesión.

**Duplicar pantalla**
- Una pantalla externa puede mostrar lo mismo que la del portátil u otra externa. Con la tapa cerrada pasa a ser la principal y vuelve a duplicar al abrirla.

**Colores HDMI**
- Los modos "de televisión" (60 o 120 Hz exactos) hacen que la gráfica envíe rango limitado y el negro se vea gris. Display00 usa el modo equivalente de PC (119,98 Hz) o, si no existe, un modeline CVT con borrado reducido.

**Interfaz y teclado**
- 17 temas (5 claros y 12 oscuros, en cuatro grupos: Clásicos, Anime, Series y ciencia ficción, y Juegos) o **Sistema**, que sigue el modo claro u oscuro del escritorio. Tres estilos de interfaz, combinables con cualquier tema: Vision (placas finas y la pantalla elegida encendida, el predeterminado), Anime (fondos pintados) y Clásico.
- Vista previa de la configuración generada (Lua y conf). Atajos: flechas, Mayús, Ctrl+Intro / Ctrl+S, Esc, Ctrl+Z.
- Tiempo real: refleja los cambios de monitores y de la tapa sin perder lo que estés editando.

**Servicio siempre activo**
- `display00d` queda habilitado desde la instalación y funciona sin abrir la app: aplica la mejor configuración al conectar una pantalla, aprende también los cambios hechos fuera de Display00 y reaplica tu configuración tras `hyprctl reload` ([detalles](docs/USAGE.md#servicio-siempre-activo)).

**Actualizaciones automáticas y firmadas**
- Cada versión publicada va firmada con minisign y solo se instalan versiones con firma válida. Se actualiza sola según el tipo de instalación y se puede desactivar en **Ajustes → Actualizaciones** ([detalles](docs/INSTALL.md#actualizaciones-automáticas)).

**Ligereza**
- Daemon de ~0,5 MB y ~2 MB de RAM; lecturas directas por el socket de Hyprland. En reposo consume casi nada.

## Requisitos

- **Hyprland**: configuración **Lua** en 0.55+ (`hyprland.lua`) o **clásica** (`hyprland.conf`) en versiones anteriores. Se detecta sola.
- **webkit2gtk-4.1** y GTK 3. El AppImage y el tar.gz no son autocontenidos: usan WebKitGTK, GTK y fontconfig del sistema (`install.sh` comprueba e instala lo que falte; paquetes por distro en [docs/INSTALL.md](docs/INSTALL.md#dependencias-de-ejecución-targz-y-appimage)).
- Probado en contenedores (0.4.8): Debian 12/13, Ubuntu 22.04/24.04 y Fedora 41/42 (deb/rpm) OK; openSUSE rpm arreglado; Arch y Void con tar.gz OK; Alpine/musl no soportado.
- systemd (recomendado) o cualquier otro init. Sin systemd, Hyprland no lee el autoarranque XDG: la app arranca el daemon y añade a su archivo de monitores un bloque que lo arranca con Hyprland (`exec-once` en la configuración clásica, `hl.on("hyprland.start", …)` en Lua). Hace falta que tu configuración incluya ese archivo ([detalles](docs/INSTALL.md#sin-systemd-void-artix-gentoo)).

| Distribución | Formato | Notas |
|---|---|---|
| Debian 12+, Ubuntu 22.04+, Kali, Pop!_OS, Mint | `.deb` | compilado en Ubuntu 22.04: necesita glibc ≥ 2.35 y x86_64 |
| Fedora, Nobara, openSUSE Tumbleweed | `.rpm` | idem (dependencias por soname, valen en ambas) |
| Arch, Manjaro, EndeavourOS, CachyOS | AUR / `makepkg` | el paquete AUR puede no estar publicado aún |
| NixOS / Nix | flake | módulos NixOS y Home Manager, binario precompilado (`prebuilt = true`); se actualiza sola (`autoUpdate`, x86_64) |
| Cualquiera | AppImage, tar.gz, `install.sh` | |
| Void, Artix, Gentoo (sin systemd) | AppImage / tar.gz / `install.sh` | el daemon [arranca con Hyprland desde el archivo de monitores](docs/INSTALL.md#sin-systemd-void-artix-gentoo), que tu configuración debe incluir |
| Alpine / musl, aarch64, glibc < 2.35 | solo `install.sh` (desde el código) | sin binarios publicados ni actualización automática ([detalles](docs/INSTALL.md#compatibilidad-de-los-binarios-publicados)) |

## Instalación rápida

Descarga desde la [última release](https://github.com/mmgonzalez66/Display00/releases/latest) (guía completa y verificación de firma y SHA256 en [docs/INSTALL.md](docs/INSTALL.md)):

```sh
# Debian / Ubuntu / Mint / Pop!_OS / Kali
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00_0.7.0_amd64.deb
sudo apt install ./Display00_0.7.0_amd64.deb

# Fedora
sudo dnf install https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00-0.7.0-1.x86_64.rpm

# openSUSE
sudo zypper install --allow-unsigned-rpm https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00-0.7.0-1.x86_64.rpm

# Arch (garantizado, desde el repositorio)
git clone https://github.com/mmgonzalez66/Display00 && cd Display00/packaging/arch && makepkg -si

# NixOS / Nix (binario precompilado; sin "#display00-bin" se compila desde el código)
nix run github:mmgonzalez66/Display00#display00-bin

# Cualquier distro
wget https://github.com/mmgonzalez66/Display00/releases/latest/download/Display00_0.7.0_amd64.AppImage
chmod +x Display00_0.7.0_amd64.AppImage && ./Display00_0.7.0_amd64.AppImage
```

> Si hay una versión posterior a 0.7.0, cambia el número en el nombre del archivo (consulta la página de la release).

## Abrir Display00

Escribe `display00` en una terminal: la app se abre **desatachada** (la terminal queda libre y no ves el ruido de logs de WebKit). Opciones:

| Opción | Efecto |
|---|---|
| `-f`, `--foreground` | se queda en primer plano y muestra los logs (útil para depurar) |
| `-V`, `--version` | muestra la versión |
| `-h`, `--help` | ayuda |

Si aparece `display00: command not found`, mira [la solución](docs/TROUBLESHOOTING.md#display00-command-not-found).

## Primeros pasos

1. Abre **Display00** desde el menú de aplicaciones o con `display00`. No hace falta tocar la terminal ni editar archivos.
2. Sigue el **asistente de primer arranque**: Bienvenida, **Tu sistema** (versión de Hyprland, configuración Lua o clásica, monitores y reglas de monitor anteriores encontradas), y elige **Que Display00 gestione tus pantallas** (recomendado) o **Ahora no**.
3. Si lo activas, confirma la lista de reglas anteriores que se van a desactivar. Display00 recuerda tus monitores, escribe su archivo, añade la línea de include si falta, recarga Hyprland y propone la mejor configuración; tienes **15 s** para conservarla, o se revierte.
4. En un portátil, el asistente te pregunta por el **modo tapa** (apagar la interna al cerrar la tapa). El servicio `display00d` ya está activo (la app lo activa por ti si no lo estuviera).
5. Después, arrastra las pantallas, cambia resolución, escala, etc. y pulsa **Aplicar** (Ctrl+Intro).
6. Si Hyprland no está en ejecución, la app muestra "Hyprland no está en ejecución" con **Reintentar**.

Para volver a tu configuración anterior: **Ajustes → Pantallas → Restaurar configuración anterior** ([más información](docs/USAGE.md#restaurar-la-configuración-anterior)).

Guía completa de la interfaz: [docs/USAGE.md](docs/USAGE.md).

## Dónde se guardan los archivos

| Qué | Ruta |
|---|---|
| Disposición de Hyprland | `~/.config/hypr/monitors.lua` (Lua) o `monitors.conf` (clásica), más copias en `~/.local/state/display00/backups/` |
| Ajustes | `~/.config/display00/settings.json` |
| Monitores y disposiciones recordadas | `~/.config/display00/monitors.json` |
| Estado del modo tapa | `~/.local/state/display00/clamshell.json` |
| Unidad systemd (si la crea la app) | `~/.config/systemd/user/display00d.service` |
| Arranque sin systemd | bloque `>>> display00d … <<< display00d` en `monitors.lua`/`monitors.conf`, más `~/.config/autostart/display00d.desktop` |
| Copia del daemon (AppImage / compilación local) | `~/.local/share/display00/display00d` |
| Clave pública de firma (en el repositorio) | `packaging/minisign.pub` |
| Logs | `journalctl --user -u display00d -f` |

## Problemas frecuentes

- **Los cambios se pierden al reiniciar**: falta la línea que carga `monitors.lua`/`monitors.conf` en tu configuración de Hyprland.
- **El portátil se suspende al cerrar la tapa**: revisa que `display00d` esté activo y los binds `switch:Lid Switch`.
- **No aparece el bloqueo de pantalla**: si a los 5 s la sesión sigue sin bloquear, Display00 lanza `hyprlock`; si no lo tienes, instálalo o configura tu bloqueador en **Comando de bloqueo** (tarjeta de la tapa).
- **Ventana en blanco (NVIDIA/WebKit)**: prueba `WEBKIT_DISABLE_DMABUF_RENDERER=1 display00`.

Más soluciones en [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## Compilar desde el código

```sh
git clone https://github.com/mmgonzalez66/Display00 && cd Display00
./scripts/install.sh          # instala dependencias, compila e instala en ~/.local
# o manualmente:
pnpm install && pnpm tauri build --no-bundle   # target/release/{display00,display00d}
```

Entorno de desarrollo, arquitectura y proceso de release: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Contribuir

Issues y pull requests son bienvenidos en [GitHub](https://github.com/mmgonzalez66/Display00/issues). Antes de enviar un PR ejecuta `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` y `pnpm test:ui` (es lo que comprueba el CI). Al reportar un fallo, adjunta lo indicado en [Reportar errores](docs/TROUBLESHOOTING.md#reportar-errores).

## Documentación

[Instalación](docs/INSTALL.md) · [Uso](docs/USAGE.md) · [Solución de problemas](docs/TROUBLESHOOTING.md) · [Desarrollo](docs/DEVELOPMENT.md)

## Licencia

[MIT](LICENSE) © 2026 marioxdlolhola
