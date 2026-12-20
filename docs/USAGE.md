# Guía de uso

## Abrir la app

Desde el menú de aplicaciones o con `display00` en una terminal (se abre desatachada y la terminal queda libre). Opciones: `--foreground`/`-f` (se queda en primer plano y muestra los logs, útil para depurar), `--version`/`-V` y `--help`/`-h`.

## Asistente de primer arranque

Al abrir la app por primera vez (cuando no existe `~/.config/display00/settings.json`) aparece un asistente. Se muestra **una sola vez**: saltarlo también cuenta como visto.

1. **Bienvenida**.
2. **Tu sistema**: versión de Hyprland, tipo de configuración (Lua o clásica), monitores detectados y reglas de monitor anteriores encontradas.
3. **Que Display00 gestione tus pantallas** (recomendado) o **Ahora no**. Ver [Autoconfiguración](#autoconfiguración-display00-toma-el-control).
4. **Modo tapa**, solo si el equipo es un portátil.
5. **Listo**.

Si Hyprland no está en ejecución, la app muestra **"Hyprland no está en ejecución"** con un botón **Reintentar**.

## Pantalla principal

- **Lienzo**: muestra los monitores a escala. Arrastra una pantalla para moverla.
- **Pestañas de monitores** (arriba): una por pantalla; la seleccionada se edita en el panel lateral.
- **Barra superior**: botón **Autoconfiguración** (indica si está activada), Organizar, Deshacer, vista previa de la configuración, volver a leer las pantallas, atajos de teclado, tema y Ajustes. Si hay una versión nueva que no se instala sola, aparece además un aviso que abre Ajustes → Actualizaciones.
- **Barra inferior**: **Descartar** (Esc) y **Aplicar** (Ctrl+Intro).

## Colocar pantallas

- **Imán**: al arrastrar, las pantallas se enganchan a bordes, alineaciones y centros (se muestran guías). Al soltar nunca quedan sueltas ni solapadas.
- **Ctrl + arrastrar**: movimiento libre, sin imán.
- **Organizar**: coloca las pantallas activas una junto a otra, en fila y sin huecos.
- **Deshacer** (Ctrl+Z): revierte el último cambio aún no aplicado.

### Atajos de teclado

| Atajo | Acción |
|---|---|
| Flechas | mover la pantalla seleccionada 10 px |
| Mayús + flechas | mover en pasos de 100 px |
| Ctrl + arrastrar | mover sin imán |
| Ctrl + Intro (o Ctrl + S) | aplicar cambios |
| Esc | descartar cambios (se pueden recuperar con **Deshacer** en el aviso que aparece) |
| Ctrl + Z | deshacer |
| Tab | cambiar entre pantallas y controles |

## Propiedades de una pantalla

Panel con secciones **Modo de visualización**, **Imagen** y **Posición**:

- **Resolución** y **frecuencia de actualización** se eligen por separado: primero la resolución (de mayor a menor) y luego las frecuencias disponibles para ella.
- **Escala** en porcentaje. Solo se ofrecen las escalas **válidas** para el modo actual: Hyprland exige que ancho/escala y alto/escala sean (casi) enteros. Se muestra la resolución lógica resultante. Si cambias la resolución y la escala deja de ser válida, se elige la válida más cercana.
- **Rotación** y **frecuencia variable (VRR)**.
- **Activar / desactivar** cada pantalla.

### Duplicar pantalla

Solo en **pantallas externas**: el selector *Extender / Duplicar* permite que una pantalla HDMI/DP muestre lo mismo que la del portátil u otra externa. La pantalla interna no puede duplicar a otra.

Si una externa duplica la del portátil y cierras la tapa (con el modo tapa activo), la externa pasa a ser la principal y vuelve a duplicar al abrir la tapa.

## Aplicar y confirmar

1. **Aplicar** envía la configuración a Hyprland en caliente.
2. Aparece un diálogo con cuenta atrás de **15 s**. Pulsa **Mantener cambios** (Intro) o **Revertir** (Esc).
3. Si no confirmas (o te quedas sin imagen), se **revierte sola**: la cuenta atrás corre en el backend.
4. Al confirmar se escribe `~/.config/hypr/monitors.lua` o `monitors.conf` (con copia en `~/.local/state/display00/backups/`; la primera versión previa se conserva siempre como `.display00-orig`), conservando las reglas de los monitores que no están conectados, y la disposición queda guardada para esa combinación de monitores.

Si Hyprland no carga ese archivo, aparece el aviso de include; ver [INSTALL.md](INSTALL.md#hacer-que-hyprland-cargue-el-archivo-de-monitores). La **vista previa** (barra superior) muestra la configuración generada en formato Lua y conf.

Display00 usa Lua (`hyprctl eval`) si existe `~/.config/hypr/hyprland.lua`, salvo que Hyprland sea anterior a la 0.55; en otro caso usa el formato clásico (`hyprctl keyword`).

## Autoconfiguración: Display00 toma el control

Activar la autoconfiguración significa que **Display00 gestiona la configuración de tus monitores**. Se activa desde el asistente, con el botón **Autoconfiguración** de la barra superior o en **Ajustes → Pantallas**. Al activarla se muestra una confirmación con la lista de las reglas de monitor anteriores que se van a **desactivar**. Tras aceptar:

1. Recuerda los monitores actuales.
2. Escribe su archivo de monitores: `~/.config/hypr/monitors.lua` (modo Lua) o `~/.config/hypr/monitors.conf` (clásica).
3. Añade la línea de include en tu configuración si falta.
4. **Desactiva** las reglas anteriores comentándolas, **nunca las borra**. Cada línea se marca con el prefijo `# [Display00] desactivado: ` (clásica) o `-- [Display00] desactivado: ` (Lua). Antes de tocar un archivo se guarda una copia `<archivo>.display00-bak-<fecha>`.
5. Recarga Hyprland.
6. Propone la mejor configuración (la recordada o, si no hay, la máxima resolución y luego la máxima frecuencia) con el diálogo habitual de 15 s para confirmar o revertir.

Se detectan líneas `monitor=`, bloques `monitorv2 {}`, llamadas `hl.monitor({...})` e includes de otros archivos de monitores (por ejemplo el de nwg-displays o `require("config.monitors")`), siguiendo recursivamente los `source =` y `require`.

**NixOS / Home Manager**: si la configuración es de solo lectura no se puede desactivar nada automáticamente; la app muestra qué líneas debes quitar o comentar en tu configuración de Nix.

### Restaurar la configuración anterior

- Al **desactivar** la autoconfiguración eliges entre **Solo desactivar** y **Desactivar y restaurar mi configuración anterior**.
- También puedes usar **Ajustes → Pantallas → Restaurar configuración anterior**.

Restaurar descomenta exactamente las líneas marcadas, tal como estaban, comenta la línea de include de Display00 con `[Display00] include desactivado` y recarga Hyprland.

## Memoria y autoconfiguración

Cada monitor se identifica por su **EDID** (fabricante, modelo y nº de serie) y recuerda resolución, refresco, escala, rotación, VRR y última posición. Cada **combinación de monitores conectados** (perfil) recuerda su disposición exacta (posiciones y cuáles están activos).

Con la autoconfiguración activa (**Ajustes → Pantallas → Autoconfiguración**, activada por defecto), el daemon actúa **solo cuando cambia el conjunto de monitores** (nunca pisa lo que pruebas en la app):

1. Si la combinación ya tiene perfil, se restaura tal cual.
2. Si no, cada monitor conocido recupera su configuración y cada monitor nuevo se pone a su máxima resolución y, dentro de ella, la máxima frecuencia. Los que no estaban vuelven a su última posición X/Y si no se solapa con otro; si no, a la derecha. El resultado se guarda.
3. Al confirmar cambios en la app, se guardan para esa combinación.

La primera vez, la memoria se inicializa con la configuración actual y la de `monitors.lua`, sin cambiar nada.

En **Ajustes → Pantallas → Monitores recordados** puedes ver lo guardado de cada monitor y pulsar **Olvidar**: la próxima vez que se conecte se tratará como nuevo.

## Servicio siempre activo

`display00d` se habilita al instalar y funciona aunque la app esté cerrada (ver [INSTALL.md](INSTALL.md#servicio-siempre-activo)). Además de lo descrito arriba, aprende también los cambios de monitores hechos fuera de Display00 (con `hyprctl`, otra herramienta o a mano) una vez que llevan unos segundos estables, y vuelve a aplicar tu configuración tras `hyprctl reload`. Mantiene el archivo de monitores al día para que al iniciar sesión ya salga bien. En AppImage, `install.sh` de usuario y Nix con `autoUpdate`, también busca e instala las actualizaciones ([detalles](INSTALL.md#actualizaciones-automáticas)).

```sh
systemctl --user status display00d
journalctl --user -u display00d -f
```

## Modo tapa

Se activa en la pantalla **interna** (tarjeta "Tapa del portátil" → **Apagar al cerrar la tapa**). La app activa el servicio `display00d` y mientras está activo **bloquea la acción de tapa de logind**, así que cerrar la tapa nunca suspende el equipo.

| Tapa | Monitor externo activo | Resultado |
|---|---|---|
| Cerrada | Sí | la interna se desactiva; el externo queda como único (si lo duplicaba, deja de duplicar mientras tanto) |
| Cerrada | No (se apaga o desconecta) | tras **3 s de gracia** se reactiva la interna con DPMS apagado (nunca quedan 0 salidas) y se bloquea la sesión |
| Abierta | Cualquiera | la interna vuelve a estar activa y encendida; se restauran los espejos |

Detalles:

- **Gracia de 3 s**: si el externo se desconecta y reconecta con la tapa cerrada (parpadeo de cable o de la TV), no se enciende la interna.
- **Bloqueo**: opcional (**Bloquear la sesión**, activado por defecto). Se lanza con las pantallas estables (1,5 s sin altas/bajas) y solo si la sesión no está ya bloqueada ni hay un bloqueador en marcha. El comando por defecto (**Comando de bloqueo**) es `loginctl lock-session`. Si `hyprlock` está instalado, Display00 lo usa como alternativa cuando el comando falla o cuando a los 5 s Hyprland sigue sin bloquear (lo comprueba con `hyprctl locked`); sin `hyprlock`, lo avisa en el registro del servicio. Ver [TROUBLESHOOTING.md](TROUBLESHOOTING.md#no-aparece-el-bloqueo-de-pantalla-al-cerrar-la-tapa).
- **Detección de la tapa**: el daemon la lee de ACPI (`/proc/acpi/button/lid`, la mayoría de portátiles x86); si no hay ACPI (ARM: Apple Silicon con Asahi, Snapdragon…), del interruptor `SW_LID` del dispositivo de entrada (si tu usuario puede leerlo, p. ej. en el grupo `input`) o, si no, de la propiedad `LidClosed` de logind/elogind. Lee la tapa cada segundo con el modo tapa activo (cada 2 s si no), escucha los eventos de Hyprland y recalcula todo en cada cambio y, por si se pierde alguno, cada 5 s (15 s sin autoconfiguración).
- Si tu configuración de Hyprland ya tiene binds `switch:on/off:Lid Switch`, desactívalos: la app avisa si los detecta.
- Al desactivar el modo tapa se restaura la pantalla interna.

## Colores correctos por HDMI

Por HDMI, los modos que coinciden con un formato de televisión (1080p a 60/120 Hz exactos, 720p, 4K a 60 Hz…) se envían con rango de color limitado y el negro se ve gris. Al aplicar un modo en HDMI, Display00 usa automáticamente el equivalente "de PC" (p. ej. 119,98 Hz) o, si no existe, un modeline CVT de borrado reducido (solo al aplicarlo desde la app, que lo deshace si no confirmas). No hay nada que configurar. Más en [TROUBLESHOOTING.md](TROUBLESHOOTING.md#los-colores-o-el-contraste-cambian-por-hdmi).

## Ajustes

Cuatro apartados (se recuerda el último abierto):

- **Apariencia**
  - **Estilo de interfaz**: Vision (placas finas sobre un escenario abierto, con la pantalla elegida encendida; el predeterminado), Anime (fondos pintados de película de animación en la paleta de cada tema, que también muestran las pantallas) o Clásico. Se combina con cualquier tema.
  - **Tema**: 17 temas en cuatro grupos (Clásicos, Anime, Series y ciencia ficción, y Juegos), o **Sistema**, que usa Grafito o Claro según el modo oscuro o claro del escritorio. También desde el botón de tema de la barra superior.
- **Pantallas**
  - **Autoconfiguración**: Display00 gestiona tus pantallas ([detalles](#autoconfiguración-display00-toma-el-control)).
  - **Restaurar configuración anterior**: devuelve tus reglas de monitor originales (ver [arriba](#restaurar-la-configuración-anterior)).
  - **Monitores recordados**: lo que Display00 sabe de cada monitor, con **Olvidar**.
- **Actualizaciones**: versión actual, tipo de instalación, última versión publicada y cuándo se comprobó, el interruptor **Actualizar automáticamente**, **Buscar actualizaciones** e **Instalar ahora** (cuando hay una versión nueva y Display00 puede instalarla; donde no puede, explica cómo actualizar). Ver [cómo funciona](INSTALL.md#actualizaciones-automáticas).
- **Acerca de**: versión de Display00 con el botón **Novedades** (la ventana que aparece tras cada actualización, con el historial de cambios), versión de Hyprland, tipo de configuración (Lua o clásica), archivo de monitores, estado del **Servicio** (systemd o arranque con Hyprland, si lo gestiona el paquete del sistema y si está en marcha o parado, con el motivo si la app no pudo arrancarlo) y enlace al repositorio.
