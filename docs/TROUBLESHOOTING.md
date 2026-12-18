# Solución de problemas

## Los cambios se pierden al reiniciar Hyprland

Hyprland no está cargando el archivo de monitores de Display00. La app lo avisa con un banner; pulsa **Añadirlo automáticamente**, o añade tú la línea:

- Lua (`~/.config/hypr/hyprland.lua`): `require("monitors")`
- Clásica (`~/.config/hypr/hyprland.conf`): `source = ~/.config/hypr/monitors.conf`

Con Home Manager/Nix la configuración es de solo lectura: usa `programs.display00.hyprlandInclude = true;`. Detalles en [INSTALL.md](INSTALL.md#hacer-que-hyprland-cargue-el-archivo-de-monitores).

Si ya está la línea y aun así no se respeta, comprueba que no hay reglas `monitor=`/`hl.monitor` posteriores que la sobrescriban.

## Mis reglas antiguas siguen aplicándose

Con la autoconfiguración activa, Display00 comenta tus reglas anteriores. Si alguna sigue aplicándose:

- Puede estar en un archivo incluido que Display00 no siguió: busca `monitor`, `monitorv2` o `hl.monitor` en el resto de tu configuración (`grep -rn "monitor" ~/.config/hypr`) y los `source =`/`require` que cargan archivos de monitores (p. ej. el de nwg-displays).
- Que la línea de include de Display00 esté **después** de las reglas, o que otro archivo cargado más tarde las repita.
- Con **NixOS / Home Manager** la configuración es de solo lectura y Display00 no puede desactivar nada: la app muestra qué líneas quitar o comentar en tu configuración de Nix; hazlo y reconstruye.

## Restaurar mi configuración anterior a mano

Lo normal es **Ajustes → Pantallas → Restaurar configuración anterior**. A mano:

```sh
grep -rn "\[Display00\] desactivado: " ~/.config/hypr
```

En cada línea que salga, quita el prefijo `# [Display00] desactivado: ` (clásica) o `-- [Display00] desactivado: ` (Lua). Para que Hyprland no cargue ya el archivo de Display00, comenta su línea de include (`require("monitors")` o `source = ~/.config/hypr/monitors.conf`). Después recarga: `hyprctl reload`.

Las copias de seguridad están en `~/.local/state/display00/backups/`; el nombre lleva la ruta del original con `/` sustituido por `%` (por ejemplo `%home%tu%.config%hypr%hyprland.lua.display00-bak-<fecha>`). La primera versión previa a Display00 se guarda siempre como `.display00-orig` y no se borra; puedes copiar la que quieras encima del original.

## Hyprland no está en ejecución

Si la app muestra "Hyprland no está en ejecución", inicia sesión en Hyprland (Display00 necesita su socket) y pulsa **Reintentar**.

## Los colores o el contraste cambian por HDMI

Por HDMI, los modos que coinciden con un formato de **televisión** (CTA-861: 1080p, 1440p ultrawide, 4K, 720p... a 24/25/30/50/60/100/120/144/200/240 Hz exactos y sus variantes NTSC) se emiten con **rango de color limitado** (16-235). Muchos monitores lo interpretan como rango completo y el negro sale gris y lavado. Los modos de **PC** (p. ej. 1920x1080 a 119,98 Hz) se emiten con rango completo.

Display00 aplica por HDMI siempre el modo de PC equivalente (±0,6 Hz) si el monitor lo ofrece; si no, al aplicar el modo desde la app genera un modeline CVT con borrado reducido (que no es formato de televisión), con la cuenta atrás por si la pantalla se queda sin señal. La configuración automática no crea modelines nuevos: usa el modo que anuncia la pantalla o el modeline que ya tenías. Si aun así los colores se ven mal:

- Pulsa la **vista previa** y comprueba qué modo se está aplicando.
- Prueba otra frecuencia en la lista.
- Si tu monitor tiene ajuste de "rango RGB" o "nivel de negro", ponlo en automático/completo.
- Prueba DisplayPort (no sufre este problema).

## El portátil se suspende al cerrar la tapa

El modo tapa funciona porque `display00d` mantiene un **inhibidor de logind** (`handle-lid-switch`) mientras está activo. Comprueba:

```sh
systemctl --user status display00d          # debe estar active (running)
systemd-inhibit --list                       # debe aparecer "Display00 ... handle-lid-switch ... block"
journalctl --user -u display00d -f           # mensajes en vivo
```

Causas habituales:

- El servicio no está activo. **Ajustes → Acerca de → Servicio** indica si está en marcha y, si la app no pudo arrancarlo al abrirse, el motivo. Actívalo: `systemctl --user enable --now display00d` (sin systemd, ver [más abajo](#el-servicio-no-arranca-sin-systemd)).
- **Modo tapa desactivado** en la app (tarjeta "Tapa del portátil").
- No hay `systemd-inhibit` ni `elogind-inhibit` (el log dice "aviso: no hay systemd-inhibit ni elogind-inhibit..."). Instálalo o configura `HandleLidSwitch=ignore` en `/etc/systemd/logind.conf`.
- logind o polkit rechazan el inhibidor: el log dice "el inhibidor de logind terminó con código N a los X s: la tapa no queda bloqueada en logind; nuevo intento en N s", y el motivo del rechazo (p. ej. "Access denied") también queda en el registro. El daemon lo vuelve a pedir con esperas crecientes (2, 4, 8… s, hasta 5 min); mientras tanto, cerrar la tapa puede suspender el equipo.
- Tu configuración de Hyprland tiene binds `switch:on/off:Lid Switch` que interfieren; desactívalos (la app avisa).
- Otro gestor de energía (p. ej. `hypridle`, TLP) actúa sobre la tapa.
- **Portátiles sin ACPI** (ARM: Apple Silicon con Asahi, Snapdragon...): la tapa se lee del interruptor `SW_LID` del dispositivo de entrada (si tu usuario está en el grupo `input`) o, si no, de la propiedad `LidClosed` de logind/elogind (necesita `busctl` o `dbus-send`). Comprueba que `busctl get-property org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager LidClosed` responde.

## No aparece el bloqueo de pantalla al cerrar la tapa

- Comprueba que **Bloquear la sesión** está activado en la tarjeta de la tapa.
- El comando por defecto es `loginctl lock-session`, que solo funciona si algo escucha la señal de bloqueo (típicamente `hypridle` con `lock_cmd = pidof hyprlock || hyprlock`). Si `hyprlock` está instalado, Display00 lo usa como alternativa cuando el comando falla o cuando la sesión sigue sin bloquear a los 5 s (lo comprueba con `hyprctl locked`, si tu Hyprland lo tiene). Sin `hyprlock`, escribe tu bloqueador en **Comando de bloqueo**; el registro del servicio avisa si la sesión no llegó a bloquearse (`journalctl --user -u display00d`).
- El bloqueo solo se lanza si no hay ya un bloqueador en marcha, y cuando las salidas llevan 1,5 s estables.
- Prueba el comando a mano en una terminal.

## `display00: command not found`

El comando no está en tu `PATH`. Es típico tras `install.sh` o una instalación manual en `~/.local/bin`. Añádelo:

```sh
# bash / zsh: añade a ~/.bashrc o ~/.zshrc
export PATH="$HOME/.local/bin:$PATH"

# fish
fish_add_path ~/.local/bin
```

Abre una terminal nueva (o recarga el archivo con `source`). Con `.deb`, `.rpm` o AUR el comando es `/usr/bin/display00` y no hace falta nada.

## Ventana en blanco o errores gráficos (NVIDIA / WebKit)

Display00 compone la interfaz en la GPU (renderizador DMA-BUF de WebKitGTK), salvo con el controlador propietario de NVIDIA o sin GPU, donde establece `WEBKIT_DISABLE_DMABUF_RENDERER=1` por su cuenta. Si la ventana sale en blanco o con errores gráficos, fuerza primero ese modo:

```sh
WEBKIT_DISABLE_DMABUF_RENDERER=1 display00
```

Si sigue en blanco, desactiva también el modo de composición:

```sh
WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 display00
```

Para hacerlo permanente, copia `/usr/share/applications/display00.desktop` a `~/.local/share/applications/` y cambia la línea `Exec=` por `Exec=env WEBKIT_DISABLE_DMABUF_RENDERER=1 display00` (añade la otra variable si la necesitaste).

## El AppImage no arranca

- Error de FUSE (`dlopen(): error loading libfuse.so.2`): instala FUSE 2 (`libfuse2` en Debian/Ubuntu, `fuse2` en Arch, `fuse` en Fedora), o ejecuta:

  ```sh
  ./Display00_0.6.2_amd64.AppImage --appimage-extract-and-run
  ```

- Comprueba el permiso de ejecución: `chmod +x Display00_*.AppImage`.
- Falta `webkit2gtk-4.1`/GTK 3 u otra librería del sistema: lanza `display00 --foreground` desde una terminal para ver el error.

## El servicio no arranca (sin systemd)

Sin systemd de usuario, la app (o `install.sh`) arranca el daemon y añade al archivo de monitores un bloque `>>> display00d` que lo arranca con Hyprland (Hyprland no lee el autoarranque XDG). Si tras reiniciar no está en marcha, casi siempre es que tu configuración principal no incluye el archivo de monitores: actívalo desde el aviso de la app. **Ajustes → Acerca de → Servicio** indica si falta el include, si no se pudo añadir el bloque (archivo de solo lectura) y si el daemon está en marcha. Ver [INSTALL.md](INSTALL.md#sin-systemd-void-artix-gentoo).

Comprobar si está corriendo:

```sh
cat "${XDG_RUNTIME_DIR:-$HOME/.local/state/display00/run}"/display00d.pid; pgrep -a display00d
grep -A2 ">>> display00d" ~/.config/hypr/monitors.conf ~/.config/hypr/monitors.lua 2>/dev/null
```

Con systemd, si `systemctl --user status display00d` falla con "unit not found", instala con un paquete o abre la app: al arrancar crea la unidad y activa el servicio. Si Ajustes → Acerca de → Servicio dice "parado: No se encuentra display00d…", comprueba que el binario está en `/usr/bin`, `/usr/local/bin`, junto a `display00` o en el `PATH` (o define `DISPLAY00D=/ruta/display00d`).

El daemon espera a Hyprland si todavía no está en marcha y se reconecta si Hyprland se reinicia.

## Aviso de dpkg sobre `/usr/lib/systemd/system` al desinstalar

En Debian/Ubuntu, `apt remove display00` puede avisar de que el directorio `/usr/lib/systemd/system` (o `/usr/lib/systemd/user`) no se elimina. Es inocuo: el directorio es del sistema y lo comparten otros paquetes; los ficheros de Display00 sí se borran.

## Un monitor se configura mal al conectarlo

Display00 recuerda lo último que **confirmaste** para ese monitor. Para empezar de cero, en **Ajustes → Pantallas → Monitores recordados** pulsa **Olvidar**. También puedes desactivar la autoconfiguración en **Ajustes → Pantallas → Autoconfiguración**. Los datos están en `~/.config/display00/monitors.json`.

- **Hub MST o dock con poco ancho de banda:** si con varios monitores Hyprland no acepta el modo pedido (p. ej. baja a 60 Hz), se recuerda así **solo para esa combinación**; conectado solo o en otro sitio, el monitor vuelve a su mejor modo.
- **Dos monitores idénticos:** se distinguen por el número de serie de su EDID, aunque los cambies de puerto. Si el EDID no trae número de serie (o es el mismo en los dos), se distinguen por el puerto: intercambiarlos de puerto intercambia sus ajustes.
- **VRR:** si el monitor tiene el mismo VRR que `misc:vrr`, la regla lo hereda (`vrr = -1` en Lua; sin `vrr` en `hyprland.conf`) en vez de fijarlo. Los modos 2 y 3 (solo en pantalla completa) de una regla existente se conservan.

## Los espacios de trabajo no vuelven a su monitor

Al desconectar un monitor, Hyprland lleva sus espacios de trabajo a otra pantalla y no los devuelve al reconectarlo (ni al abrir la tapa). Con la autoconfiguración activa, `display00d` recuerda en qué monitor vivía cada espacio de trabajo y se los devuelve en cuanto vuelve a estar activo; el log del daemon muestra `espacio de trabajo N devuelto a DP-1`. Esa memoria dura lo que la sesión del daemon (no se guarda en disco) y no afecta a los espacios especiales (scratchpads). Si tienes reglas `workspace = N, monitor:...`, Hyprland ya las aplica por su cuenta.

## Las actualizaciones automáticas no funcionan

Solo se instalan versiones firmadas; una release sin firma válida se ignora. Comprueba el interruptor **Ajustes → Actualizaciones → Actualizar automáticamente** (ahí aparece también el error de la última comprobación) y, con `.deb`/`.rpm`/AUR/`install.sh --system`, el temporizador:

```sh
systemctl status display00-update.timer
sudo systemctl start display00-update.service   # forzar una comprobación
journalctl -u display00-update.service -n 50 --no-pager
```

Con AppImage, `install.sh` de usuario y Nix el propio servicio se actualiza: mira `journalctl --user -u display00d -f`. Detalles en [INSTALL.md](INSTALL.md#actualizaciones-automáticas).

## Reportar errores

Abre una incidencia en <https://github.com/mmgonzalez66/Display00/issues> con:

- Versión de Display00 y método de instalación (deb, rpm, AUR, Nix, AppImage...).
- Distribución, `hyprctl version` y si usas configuración Lua o clásica.
- Modelo de portátil/monitores y tipo de conexión (HDMI, DP, eDP).
- Log del daemon: `journalctl --user -u display00d -b --no-pager | tail -n 200`
- Salida de `systemctl --user status display00d` y `systemd-inhibit --list`.
- Salida de `hyprctl monitors all -j` (puede contener números de serie de tus monitores; edítalos si te preocupa).
- Contenido de `~/.config/display00/settings.json` y de `~/.config/hypr/monitors.lua` / `monitors.conf`.
- Si es un fallo de la interfaz, la salida de `display00 --foreground` (`-f`) en una terminal: por defecto la app se abre desatachada y no muestra logs.
