# Registro de cambios

Todos los cambios relevantes de Display00 se documentan en este archivo.
El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/).

## [0.7.0] - 2026-12-20

### Novedades

- **Estilo "Vision" rediseñado por completo.** La ventana es ahora un escenario oscuro y abierto: el lienzo ya no tiene marco, lleva una rejilla de puntos y cuatro marcas de encuadre, y la barra y el panel son placas mates de borde fino. El color aparece solo donde importa. Funciona con los 17 temas.
- **La pantalla elegida se enciende.** Se rellena con el color de acento del tema, su marco lleva los colores del tema y un reflejo la recorre al elegirla.
- **Lo pendiente de aplicar destaca.** El botón «Aplicar cambios» y la barra «Tienes cambios sin aplicar» llevan la luz del tema, con un destello al aparecer.
- **Tema "Vision" con paleta y fondo nuevos**: negro azulado con luz violeta y cian.
- **Tipografía nueva en "Vision"**: Geist, y Geist Mono para puertos, posiciones y código. Los temas Pixel y Terminal conservan su letra monoespaciada.

### Mejoras

- **"Vision" es más ligero.** Ya no usa desenfoques ni cristal translúcido, y en reposo no se mueve nada: el reflejo de la pantalla elegida dura menos de cinco segundos y se para.
- **Ajustes, la galería de temas, el menú rápido y «Novedades» usan los mismos materiales** que la ventana principal.
- **Los desplegables de "Vision" siguen el tema.** Antes salían con el fondo gris del sistema; ahora llevan el fondo y la flecha del tema, y se atenúan cuando están deshabilitados.
- **Avisos más legibles en "Vision".** La indicación del lienzo, los errores y el aviso de configuración de Hyprland van sobre un fondo opaco, así que el dibujo de fondo de temas como Pixel o Sakura ya no pasa por detrás de la letra.

## [0.6.3] - 2026-12-20

### Mejoras

- **Los avisos ya no tapan el panel.** Aparecen centrados sobre el lienzo, encima de la barra de cambios, en lugar de cubrir los campos de la pantalla elegida.
- **Una pantalla desactivada desde el arranque explica qué hacer**: «Activa "Usar esta pantalla" para elegir su resolución y su frecuencia», en lugar de «Detectando…».

### Correcciones

- **Bloquear al cerrar la tapa funciona con cualquier comando.** Si el comando de bloqueo era una orden a un shell siempre en marcha (`qs ipc call …`, `dms ipc call lock lock`, `ags request …`), Display00 creía que ya había un bloqueo y no bloqueaba nunca.
- **Una pantalla desactivada desde el arranque de Hyprland se puede volver a usar desde la app.** Antes quedaba sin resolución y «Aplicar cambios» se bloqueaba; ahora toma su mejor modo (la mayor resolución y, en ella, la mayor frecuencia).
- **La actualización automática funciona cuando la carpeta de instalación es un enlace**, como `/usr/local` en Fedora Silverblue, Kinoite o Bazzite.
- **Estilo "Vision": la barra «Tienes cambios sin aplicar», los avisos y la pestaña activa vuelven a tener fondo.** Se mezclaban con lo que había detrás.
- **El menú rápido de temas queda alineado** («Sistema» en la misma columna que los demás) y, en "Vision", ya no deja ver el panel a través.
- **Ajustes → Apariencia: la vista previa de «Sistema» mide lo mismo que las demás**, con el tema oscuro y el claro en diagonal.
- **Ajustes → Acerca de: la fila de la versión queda alineada** con «Novedades».
- **Estilo "Anime": el punto de campo modificado ya no cae a una línea aparte** bajo «Frecuencia de actualización».
- **Los mensajes de actualización del servicio ya no repiten «[Display00]»** en el registro.

## [0.6.2] - 2026-12-18

### Mejoras

- **Duplicar una pantalla se entiende de un vistazo.** En el lienzo, la pantalla que duplica a otra aparece detrás de ella, un poco desplazada y con «· duplica» en su franja.
- **Pestañas más claras.** Los nombres largos se recortan con puntos suspensivos y muestran el nombre completo al pasar el ratón, un degradado indica que hay más pestañas a los lados, la pestaña elegida o enfocada siempre queda a la vista y dos monitores con el mismo nombre se distinguen.
- **Esc descarta los cambios, pero se pueden recuperar** con «Deshacer» en el aviso que aparece (o con Ctrl+Z).
- **Los errores no desaparecen solos.** Se quedan hasta que los cierras con ✕, y aplicar bien otro cambio ya no borra un error que no tenga que ver.
- **Arranque más ligero y Ajustes al instante.** Los diálogos se cargan al usarlos (el código de arranque baja de 347 a 296 kB) y la app pregunta menos al sistema: guarda unos segundos lo que ya sabe. La tarjeta de la tapa deja de consultar su estado con la ventana oculta.
- **Zoom con Ctrl + / Ctrl −** para agrandar toda la interfaz.
- **Ajustes → Acerca de dice cómo arranca el servicio**: con systemd gestionado por el paquete del sistema, con systemd sin gestionar o junto a Hyprland.
- **Más accesible.** El aviso de confirmación anuncia la cuenta atrás a los 10 y a los 5 segundos, los botones de solo icono muestran su nombre también con el foco del teclado, el foco se ve en la pestaña y el botón activos del estilo "Anime", ningún texto baja de 12 px y los errores de las coordenadas se leen con el lector de pantalla.
- **Una pantalla recién conectada muestra «Detectando modo…»** mientras Hyprland aún no le ha dado resolución, en lugar de 0 × 0.

### Correcciones

- **Si un diálogo falla al abrirse, se cierra y avisa**, en lugar de dejar la ventana en blanco; y si falla la app entera, una pantalla de error explica que tus pantallas no han cambiado.
- **Display00 ya no envía a Hyprland una disposición imposible**: rechaza tamaño 0, una rotación que no existe o una frecuencia no válida antes de escribir nada.
- **Si falla volver a la configuración anterior, el error queda a la vista** con un aviso para que revises tus pantallas.
- **Si Hyprland se reinicia mientras aplicas, su aviso ya no se queda fijo** cuando vuelve.
- **Arrastrar en el lienzo es más fiable**: volver a coger una pantalla que aún se movía parte de donde se ve, y conectar o desconectar un monitor durante el arrastre ya no la mueve.
- **Una actualización con el archivo dañado dice cuál** y qué sumas de comprobación no coinciden.

### Seguridad

- **La ventana solo puede usar las órdenes que necesita** (permisos por orden en lugar de todos) y la política de contenido bloquea objetos incrustados, cambios de `<base>` y envíos de formularios.

## [0.6.1] - 2026-12-18

### Mejoras

- **Cambiar de tema ya no congela la ventana.** El fundido usa una capa que se desvanece, en lugar de animar el color de cada elemento (casi un segundo de bloqueo).
- **El teclado responde al instante.** Elegir pantalla o apartado con el teclado ya no lanza animaciones, y al mover una pantalla con las flechas la tarjeta sigue a la tecla sin retraso. Con el ratón todo sigue animado.
- **El estilo "Anime" es más ágil**: cambiar de pantalla tarda 0,6 s (antes 1,4 s) y la entrada de la app, menos de medio segundo (antes 1,2 s).
- **Nada salta al abrir la app.** La barra, el aviso de include y el lienzo aparecen a la vez y en su sitio, y el botón de autoconfiguración ya no cambia de ancho. La tarjeta de la tapa del portátil pasa al final del panel para no empujar el resto, y el diálogo de autoconfiguración ya no se recoloca al cargar las reglas.
- **Mejor contraste.** Los textos secundarios se leen bien (4,5:1) en todos los temas y estilos, el botón principal de Vision y el chip «Activo» también en los temas claros, y el contorno del foco se ve en todos los controles.
- **Navegación completa con el teclado.** Tab pasa de la pantalla seleccionada a su panel; las flechas solo mueven la pantalla con el foco en el lienzo; «Extender/Duplicar» y el estilo de interfaz se eligen con las flechas; el historial de Novedades se desplaza con el teclado; el foco vuelve a su sitio al cerrar los diálogos y no se pierde en el asistente inicial; y las pestañas indican cuál está seleccionada y cuál desactivada. En Clásico ya se puede llegar a las pestañas que no caben.
- **El aviso de include descartado no vuelve en cada arranque** si tu configuración de Hyprland es de solo lectura (Nix, Home Manager).

### Correcciones

- **La sesión se bloquea al cerrar la tapa aunque no haya hypridle.** Si a los 5 s Hyprland sigue sin bloquear, se lanza hyprlock.
- **El equipo ya no se puede suspender por un inhibidor del modo tapa caído.** Si logind lo rechaza, se reintenta con esperas crecientes y el motivo queda en el registro, en vez de relanzarse en bucle sin avisar.
- **Dos monitores idénticos sin número de serie ya no reciben la misma regla** al aplicar desde la app.
- **Si falla aplicar y también deshacer, se avisa de los dos errores**, y el daemon ya no aprende esa mezcla como una disposición buena.
- **Los espacios de trabajo vuelven a la pantalla del portátil al abrir la tapa.**
- **Si falla una acción del modo tapa con un monitor externo, se reintenta al segundo**, con esperas crecientes (antes podía tardar hasta 15 s).
- **«Olvidar» un monitor conectado ya no se deshace solo**; se vuelve a aprender cuando cambian las pantallas conectadas.
- **Seguridad: el daemon solo se conecta a un Hyprland de tu propio usuario**; ignora los sockets de otros usuarios y los enlaces simbólicos.
- **Un `settings.json` ilegible ya no se pierde en silencio**: la app avisa, usa los valores por defecto y guarda una copia del archivo antes de sustituirlo.
- **Tomar el control de los monitores es más seguro**: si algo falla a mitad, se deshace todo lo hecho y se avisa si deshacerlo también falla.
- **Los errores del daemon llegan a la app**: Ajustes → Acerca de muestra si está en marcha y su último error.
- **Donde Display00 no puede actualizarse solo, la app ya no ofrece «Instalar ahora»** y explica cómo actualizar.
- **Menos fallos silenciosos**: la tarjeta de la tapa vuelve atrás si no se pudo guardar un cambio, el asistente inicial muestra el error si falla la búsqueda de reglas, sin systemd se avisa si no se pudo añadir el arranque con Hyprland, un `monitors.json` ilegible se muestra como error, y los fallos al instalar el daemon desde el AppImage quedan en el registro.

## [0.6.0] - 2026-12-18

### Mejoras

- **Estilo "Anime" rediseñado.** Los 17 temas estrenan fondo: ilustraciones pintadas como los fondos de una película de animación (pixel art en Pixel 8-bit), minimalistas y en la paleta de cada tema, en lugar de los dibujos planos. Cada pantalla del lienzo muestra ese mismo cuadro con su propio encuadre, como el fondo de escritorio, así que toda la ventana comparte la paleta del tema.
- **Interfaz del estilo "Anime" más sobria**: línea fina, textos sin contorno, títulos en M PLUS Rounded en lugar de Dela Gothic One, el acento del propio tema en lugar del amarillo fijo y movimientos sin rebotes.

## [0.5.10] - 2026-12-17

### Novedades

- **Nuevo estilo de interfaz "Anime"**: dibujo de línea de tinta y color plano. Cada tema tiene su propio fondo ilustrado, minimalista y de tonos apagados (un robot gigante en Mecha, un cerezo en Sakura, un dragón en Mazmorra, un drakkar en Hielo nórdico…) y cada pantalla lleva su propia escena ilustrada. Se elige en Ajustes → Apariencia; Vision sigue siendo el predeterminado y Clásico no cambia.
- **Nuevo tema "Noche de verano"** (categoría Anime): azul tinta con acentos amarillos, a juego con el estilo Anime.

## [0.5.9] - 2026-12-16

### Correcciones

- **Los televisores y proyectores HDMI ya no pueden quedarse sin señal por un modeline automático.** El modo CVT con borrado reducido (rango de color completo) solo se genera cuando eliges el modo en la app, con la cuenta atrás para deshacerlo; el daemon y las recargas usan el modo que anuncia la pantalla o el modeline que ya estabas usando.
- **Una actualización que no arranca ya no se instala.** Antes de sustituir los binarios (instalación local o AppImage) se comprueba que la versión nueva arranca; si no, se conserva la actual.
- **Si el daemon se reinicia en bucle, busca enseguida una versión corregida**, en vez de esperar a la consulta de los 2 minutos, a la que no llegaría.
- **`sudo -E display00d --update-now` ya no deja ficheros de root en tu carpeta personal**, que bloqueaban las actualizaciones siguientes.
- **`install.sh --system` respeta el temporizador de actualizaciones si lo desactivaste**, y al desinstalar ya no desactiva el del paquete deb/rpm/pacman.
- **Un `monitors.json` corrupto enlazado desde tus dotfiles conserva el enlace.**
- **El modo tapa usa la misma carpeta de estado que su comprobación de arranque** cuando `XDG_STATE_HOME` está vacía.
- **El daemon ya no reconecta en bucle** si Hyprland cierra el socket de eventos nada más abrirlo.
- **Display00 ya no sobrescribe un fichero de monitores con configuración propia.** Si `monitors.lua` o `monitors.conf` contiene algo más que reglas de monitor (espacios de trabajo, atajos, código Lua…), no se regenera y se avisa, en vez de perder esas líneas.
- **El include del fichero de monitores se reconoce por su ruta real.** Otro `monitors.conf` (p. ej. `configs/monitors.conf`) ya no cuenta como incluido, así que tomar el control ya no puede dejar Hyprland sin reglas de monitor.
- **Un error de escritura (disco lleno, cuota…) ya no puede dejar vacía la configuración.** Solo se escribe sin fichero temporal cuando la carpeta no lo permite.
- **Un `APPIMAGE` heredado de otra aplicación ya no se toma por el de Display00**, así que una actualización ya no puede sobrescribir el AppImage de otro programa.
- **`install.sh --uninstall` solo quita el bloque de arranque si está completo**; nunca borra hasta el final del fichero.
- **Las versiones se publican solo si pasan los tests y sus binarios arrancan.** La firma de la release se hace en un paso aparte que no ejecuta código de dependencias, y las acciones de CI van fijadas por commit.
- **Los tests ya no pueden tocar la configuración real de Hyprland.**

## [0.5.8] - 2026-12-16

### Correcciones

- **Los límites de ancho de banda de un hub MST o un dock ya no rebajan la memoria del monitor.** Si Hyprland no acepta el modo con esa combinación, se recuerda solo para ella; solo o en otro sitio, el monitor vuelve a su mejor modo.
- **El VRR de un monitor nuevo ya no pisa `misc:vrr`.** Si coincide con el ajuste global, la regla lo hereda (`vrr = -1` en Lua; sin `vrr` en `hyprland.conf`).
- **Dos monitores idénticos se distinguen por el número de serie del EDID**, así que conservan sus ajustes aunque cambien de puerto. Lo recordado por puerto en versiones anteriores se traslada solo.

### Mejoras

- **Los espacios de trabajo vuelven a su monitor** al reconectarlo o al abrir la tapa.
- **La tapa se detecta también en portátiles sin ACPI** (ARM), mediante el interruptor `SW_LID` o logind/elogind.

## [0.5.7] - 2026-12-16

### Correcciones

- **AutoConfig recuerda el perfil aunque conectes y desconectes muchas veces.** Antes, tras dos reconexiones del mismo monitor dejaba de restaurar su perfil y se quedaba con la configuración por defecto de Hyprland.
- **Mejor resolución y frecuencia:** se prefiere 3840x2160@60 a 4096x2160@30, así que ya no se eligen modos "cine" a baja frecuencia. En los ultrapanorámicos se mantiene la resolución nativa: 3440x1440@100 gana a 2560x1440@144.
- **Al arrancar con monitores ya conocidos de escritorios distintos, ya no quedan superpuestos.** Al desconectar el monitor del medio, los de la derecha se desplazan para cerrar el hueco.
- **Una sola copia del daemon.** Si se lanza dos veces (servicio y `exec-once`, o una sesión reabierta), la segunda espera sin hacer nada a que termine la primera.
- Si Hyprland ignora una recarga, el daemon no aprende el estado revertido. Las ráfagas de eventos de conexión se agrupan mejor: 400 ms de silencio y como máximo 1,5 s.
- Las salidas virtuales (HEADLESS, FALLBACK) no se guardan en el archivo de monitores.
- Los ajustes, la memoria de monitores y el estado de la tapa se escriben con `fsync`, así que sobreviven a un corte de luz justo después de guardar.
- El bloqueo al cerrar la tapa funciona también con BusyBox (sin `setsid -f`).

### Mejoras

- **Sin systemd (Void, Artix, Gentoo-OpenRC…):** el daemon arranca solo con Hyprland. La app e `install.sh` añaden al archivo de monitores un bloque `exec-once` (o `hyprland.start` en Lua) y lo retiran al desinstalar. Ya no hay que editar la configuración a mano.
- La unidad de usuario no se inicia para usuarios de sistema (`ConditionUser=!@system`): ni gdm, ni sddm, ni greeter.
- Con el paquete instalado, activar una función solo arranca el servicio. No crea un enlace por usuario en `~/.config/systemd/user` que quedara roto al desinstalar.
- El `.deb` recomienda `pkexec | policykit-1`, necesario para instalar actualizaciones desde la app.

### Desinstalación

- Los paquetes deb, rpm y pacman borran `/var/lib/display00` y `/var/cache/display00`, donde guardan su estado y su caché el actualizador de root. `install.sh --uninstall` hace lo mismo.
- `install.sh` ya no muestra un falso aviso de "falta FUSE" en sistemas con `pipefail` y una caché de `ldconfig` grande.

## [0.5.6] - 2026-12-16

### Seguridad

- Al cerrar la tapa la sesión vuelve a bloquearse de verdad. El servicio arranca antes que Hyprland y no recibía `WAYLAND_DISPLAY`, así que hyprlock se cerraba al instante ("Couldn't connect to a wayland compositor") y la sesión quedaba sin bloquear. Ahora el bloqueador recibe el entorno de la sesión de Hyprland.
- Actualizaciones de paquetes deb/rpm y de instalaciones de sistema: el paquete ya verificado se copia como administrador a una carpeta propia y se vuelve a comprobar allí antes de instalarlo (sin seguir enlaces y con tamaño máximo), para que ningún otro programa pueda cambiarlo entre la comprobación y la instalación.
- Las descargas solo aceptan direcciones `https://`.
- Sin `XDG_RUNTIME_DIR`, el pid, la marca de cambio pendiente y el socket de la interfaz ya no van a `/tmp` (compartido), sino a una carpeta privada (`~/.local/state/display00/run`).
- Los enlaces del proyecto apuntan al repositorio actual (`mmgonzalez66/Display00`), también el origen del PKGBUILD.

### Mejoras

- **Se actualiza sola en todas las instalaciones**, aunque nunca abras la app:
  - **NixOS / Nix** (x86_64): el servicio instala cada versión firmada en `~/.local/share/display00/nix`, preparada para las librerías de tu sistema, y el paquete la usa sin `nixos-rebuild`. Si un rebuild trae una versión igual o más nueva, o cambia las librerías, se vuelve a la de la store. Se desactiva con `programs.display00.autoUpdate = false`.
  - **Arch / AUR** (`display00`): cada release publica un `.pkg.tar.zst` firmado y un temporizador de root lo instala con `pacman -U`. `display00-git` sigue actualizándose desde git.
  - **`install.sh --system`** (/usr/local): instala el mismo temporizador de root, o una tarea de cron si no hay systemd.
  - Nuevo `display00d --update-now` para buscar e instalar la última versión desde una terminal.
- Los paquetes `.deb` y `.rpm` dependen de `curl` (o `wget`): en una Debian o Ubuntu mínima sin ellos, las actualizaciones automáticas no podían descargar nada.
- NixOS y Nix: nuevo paquete precompilado `display00-bin` (el tar.gz firmado de la última release, sin compilar Rust ni pnpm) y opción `programs.display00.prebuilt = true` en los módulos de NixOS y Home Manager. Se mantiene al día solo al publicar cada versión (#1).

### Correcciones

- Si desactivas el temporizador de actualización (`systemctl disable display00-update.timer`), actualizar el paquete ya no lo vuelve a activar.
- El paquete de Nix vuelve a compilar: el hash de las dependencias pnpm estaba desactualizado desde la 0.5.1 (#4, gracias a Martín). Un nuevo CI de Nix lo comprueba en cada cambio de dependencias para que no se repita.
- Paquete de Nix: la entrada de escritorio ya se instala con la ruta completa del programa (el ajuste fallaba por un error de sintaxis y rompía la compilación) (#1).

## [0.5.5] - 2026-12-15

### Mejoras

- La interfaz va mucho más fluida: ahora se dibuja con la tarjeta gráfica. Abrir diálogos y cambiar de pestaña pasa de unos 20-35 fotogramas por segundo, con tirones, a la frecuencia de tu pantalla (hasta 120). Con el controlador propietario de NVIDIA o sin tarjeta gráfica sigue el modo anterior, más compatible.
- Animaciones al cambiar de pestaña: el fondo de la pestaña activa se desliza hasta la nueva (pantallas, Ajustes y vista de la configuración), el panel de la pantalla entra escalonado desde el lado al que vas, la pantalla elegida en el lienzo late una vez y cada apartado de Ajustes entra suave. Se desactivan si el sistema pide reducir el movimiento.
- Menos trabajo al cambiar algo en Hyprland (por ejemplo, el foco de pantalla): solo se vuelven a dibujar las pantallas afectadas.

### Correcciones

- Estilo Clásico: al pasar el ratón por la pestaña activa de Ajustes ya no aparece un borde.

## [0.5.4] - 2026-12-14

### Correcciones

- Con el módulo de NixOS, el modo tapa vuelve a funcionar: el servicio no encontraba `hyprctl`, `setsid` ni el comando de bloqueo porque NixOS le daba un PATH mínimo; ahora usa el mismo que el resto de servicios de usuario (#2, gracias a Martín).

## [0.5.3] - 2026-12-12

### Mejoras

- Las actualizaciones llegan al momento: el servicio mira cada minuto si hay una versión nueva publicada (una consulta mínima a la web de GitHub, sin gastar el cupo de su API) y la instala en segundo plano en cuanto aparece, en lugar de esperar hasta una hora.
- La app se reinicia sola al actualizarse, tanto si la versión nueva la instala el servicio en segundo plano como si pulsas **Instalar ahora**: ya no hace falta cerrarla y abrirla a mano. Si tienes cambios sin aplicar o una prueba pendiente de confirmar, espera a que termines.
- El actualizador usa la nueva dirección del repositorio en GitHub.

## [0.5.2] - 2026-12-12

### Correcciones

- Con el disco lleno (o sin cuota), guardar ya no puede dejar `hyprland.conf` o `monitors.lua` cortados a medias: el fichero original se conserva intacto.
- Al tomar el control, una línea `source = carpeta/*.conf` ya no se desactiva entera (con tus binds y reglas) porque uno de los ficheros se llame "monitors": solo se comentan sus reglas de monitor.
- Con dos monitores idénticos ya no se conserva una regla antigua por descripción que pisaba la configuración de ambos.
- Un título de ventana con caracteres no válidos ya no hace que el daemon y la app pierdan los avisos de Hyprland.
- Si Hyprland rechaza reactivar la pantalla del portátil, el modo tapa reintenta con calma en lugar de insistir cuatro veces por segundo.
- Si falla volver a duplicar una pantalla al abrir la tapa, se vuelve a intentar más tarde en lugar de olvidarlo.
- Las actualizaciones automáticas ya no acumulan descargas antiguas en `~/.cache/display00` (se limpian en la siguiente).
- Cambiar la escala, la resolución o la rotación, o volver a activar una pantalla, ya no deja huecos ni pantallas solapadas: se recoloca sola.
- Moverse con las flechas por el menú de tema ya no desplaza la pantalla seleccionada.
- Esc ya no pierde los cambios para siempre: Ctrl+Z los recupera.
- Si el aviso "¿Mantener esta configuración?" aparece sobre Ajustes, Esc revierte (como debe) y el teclado no se escapa a Ajustes.
- El enlace al repositorio en Ajustes → Acerca de abre el navegador.
- La tarjeta de la tapa muestra los errores en vez de desaparecer, y el asistente inicial ya no promete una disposición que no va a mostrar.
- Activar una función sin el daemon disponible ya no deja el ajuste guardado mientras la interfaz dice lo contrario.
- `install.sh` se niega a ejecutarse con sudo sin `--system` (instalaba en la carpeta de root).

### Mejoras

- La vista previa de la configuración es un diálogo accesible (el foco no se escapa y Esc la cierra).
- La interfaz tiene una política de seguridad de contenido (CSP) estricta.
- La tarjeta de la tapa ya no lanza `systemctl` cada 5 segundos para saber si el servicio está activo.

## [0.5.1] - 2026-12-11

### Mejoras

- Nuevo estilo de interfaz "Vision", inspirado en Vision UI: tarjetas de cristal con degradados, bordes luminosos y barra superior y panel flotantes. Está activado por defecto.
- La tipografía Plus Jakarta Sans se incluye en la aplicación, así que no necesita conexión ni instalación aparte.
- Puedes volver al aspecto anterior en Ajustes → Apariencia → Estilo de interfaz ("Clásico").
- Nuevo tema "Vision" (azul noche con violeta y cian). El resto de temas conservan sus colores.
- La decoración Mecha se adapta al nuevo diseño.

## [0.5.0] - 2026-12-11

### Correcciones

- Cambiar de tema ya no cierra la aplicación (el fundido de la 0.4.9 hacía fallar a WebKitGTK; ahora es una transición de colores normal).
- Al soltar una pantalla ya no se quedan visibles las guías de alineación ni el aviso de "Movimiento libre".
- La pantalla duplicada sigue a su origen sin retraso al arrastrar.

### Mejoras

- Arrastrar pantallas es mucho más fluido: solo se mueve la pantalla arrastrada, una vez por fotograma, y los cambios se guardan al soltar (los valores X/Y del panel se actualizan al soltar).
- Las animaciones de las pantallas ya no recalculan la página y se pausan al redimensionar la ventana.
- Menos trabajo en segundo plano: la interfaz solo se redibuja cuando algo cambia de verdad.

## [0.4.9] - 2026-12-11

### Correcciones

- Display00 ya se abre desde los lanzadores de aplicaciones aunque `~/.local/bin` no esté en su PATH (el instalador escribe la ruta completa del programa en el acceso directo).
- En ventanas estrechas (por ejemplo en mosaico, por debajo de 900 px) la interfaz ya no se corta: el lienzo pasa arriba y el panel debajo.
- El botón de autoconfiguración ya indica qué está activado en ventanas estrechas ("Auto").
- Los botones de icono de la barra superior muestran el foco al usar el teclado.
- La cuenta atrás de "¿Mantener esta configuración?" avanza de forma continua.

### Mejoras

- Las pantallas del lienzo se dibujan como monitores reales y muestran más o menos información según su tamaño.
- Animaciones: las pantallas se deslizan a su sitio al organizar, deshacer o ajustar; transición al cambiar de tema; respuesta al pulsar botones e interruptores; indicador deslizante en Extender/Duplicar. Se desactivan si el sistema pide reducir el movimiento.
- Títulos y textos del panel más claros.

## [0.4.8] - 2026-12-10

### Correcciones

- Con la tapa del portátil cerrada y un monitor externo, recargar Hyprland (configuración Lua) ya no enciende la pantalla del portátil.
- Display00 ya no deja nunca todas las pantallas apagadas: se corrigen perfiles guardados dañados, espejos imposibles (una pantalla que se duplica a sí misma o a una apagada), modos que no existen y el fallo al reactivar la pantalla interna; también tras suspender el equipo.
- Los monitores idénticos que no tienen número de serie ya se distinguen correctamente.
- El paquete .rpm ya se instala en openSUSE.
- Las actualizaciones muestran mensajes claros cuando GitHub limita las consultas y no se instalan si tu sistema es demasiado antiguo para la nueva versión.
- La aplicación impide aplicar disposiciones imposibles y ya no se queda atascada en la cuenta atrás de confirmación.

### Mejoras

- El instalador instala las dependencias según tu distribución, funciona en sistemas sin systemd y admite rutas con espacios.
- Display00 no reescribe los archivos de configuración si no han cambiado, para evitar recargas innecesarias de Hyprland.

## [0.4.7] - 2026-12-10

### Correcciones

- Con la tapa cerrada y un monitor externo, abrir Display00, abrir Ajustes o seleccionar una pantalla ya no hace parpadear la pantalla ni enciende un instante la del portátil (Display00 ya no provoca recargas de la configuración de Hyprland al consultarla).

## [0.4.6] - 2026-12-10

### Novedades

- Ajustes ahora se organiza en apartados (Apariencia, Pantallas, Actualizaciones y Acerca de) con una barra lateral, para encontrar cada opción sin desplazarte por una lista larga.
- Ajustes recuerda el último apartado que abriste y vuelve a él la próxima vez.

## [0.4.5] - 2026-12-10

### Correcciones

- Las actualizaciones automáticas ya no se retrasan horas si el equipo se suspende: se comprueba al volver de la suspensión y cada hora.

## [0.4.4] - 2026-12-10

### Novedades

- Nuevo tema Grafito: negro y grises neutros, sin ningún tono azul. Pasa a ser el oscuro por defecto.
- Medianoche sigue disponible en la galería de Ajustes → Apariencia.
- Quien usaba el oscuro anterior pasa a Grafito automáticamente, una sola vez; después puedes volver a Medianoche cuando quieras.

## [0.4.3] - 2026-12-10

### Novedades

- 14 temas ambientados en anime, series y juegos: Sakura, Mecha, Rōnin, Bosque espiritual, Espacio profundo, Neón urbano, Terminal, Mazmorra, Arcade synthwave, Pixel 8-bit, Vampiro y Hielo nórdico, además de Medianoche y Claro.
- Galería con vista previa en Ajustes → Apariencia, con filtro por categoría y manejo completo con teclado.
- Menú rápido de temas en la barra superior.
- El tema que ya tenías (claro, oscuro o el del sistema) se migra automáticamente.

### Mejoras

- El tema se aplica antes de pintar la ventana, sin destello, y «Sistema» sigue en vivo al tema del escritorio.

## [0.4.2] - 2026-12-10

### Correcciones

- Las copias de seguridad de tu configuración van ahora a `~/.local/state/display00/backups/`, y la primera versión anterior a Display00 se conserva siempre.
- Escritura de la configuración más segura: atómica y con nombres de monitor con caracteres especiales bien escapados.
- Se respetan las reglas comentadas, `$variables` en `source` y los valores VRR 2 y 3 de tu configuración.
- Las llamadas a Hyprland tienen tiempo máximo: un Hyprland colgado ya no bloquea la app ni el servicio.
- El servicio limita los reintentos de aplicar una configuración y restaura la recordada si la app muere durante una prueba sin confirmar.
- Al cerrar la app con un cambio sin confirmar, se deshace; el cambio se marca antes de aplicarlo.
- Solo se abre una ventana de Display00: abrirla de nuevo enfoca la existente.
- Mejoras en el diálogo de confirmación (teclado), el clic en el lienzo y la reconexión con el servicio.
- Actualizaciones más robustas: bloqueo de instalación, versiones en borrador ignoradas y detección de ejecutable borrado.
- Si ya tienes la última versión, la app lo indica en vez de decir que se ha actualizado.
- La actualización automática del sistema respeta el ajuste de desactivarla de cualquier usuario.
- El servicio systemd se reinicia siempre tras un fallo y se retira una unidad de usuario antigua que lo anulaba.
- El instalador es atómico y reinicia el servicio sin bloquearse.

## [0.4.1] - 2026-12-10

### Correcciones

- El servicio ya no reaplica la configuración en bucle cuando Hyprland no acepta un ajuste; se recuerda el estado real.
- El servicio ya no deja procesos huérfanos al reiniciarse.
- La app ya no cambia la ruta del servicio en instalaciones locales.
- Una pantalla nueva conectada antes de iniciar sesión ya no se superpone a las demás.

### Mejoras

- El servicio configura y recuerda las pantallas nuevas aunque la app esté cerrada.

## [0.4.0] - 2026-12-10

### Novedades

- Servicio siempre activo: se habilita al instalar y se inicia con la sesión.
- Al conectar pantallas aplica la mejor configuración y recuerda cada una.
- Aprende los cambios de pantallas hechos fuera de la app.
- Reaplica tu configuración tras recargar Hyprland.
- Mantiene al día el archivo de monitores.
- Actualizaciones automáticas firmadas, con la sección **Actualizaciones** en Ajustes.
- Ventana de **Novedades** al actualizar a una versión nueva.

### Mejoras

- Las actualizaciones se adaptan a cada instalación: temporizador del sistema en `.deb` y `.rpm`, segundo plano en AppImage e instalación local, y aviso en AUR y Nix.

## [0.3.0] - 2026-12-10

### Novedades

- Autoconfiguración: Display00 pasa a gestionar los monitores de Hyprland.
- Desactiva las reglas de monitores anteriores comentándolas, sin borrarlas y con copia de seguridad.
- Propone la mejor configuración con confirmación de 15 s.
- Restaurar configuración anterior: deja los archivos exactamente como estaban.
- Asistente de primer arranque.
- Pantalla informativa cuando Hyprland no está en ejecución.
- Botón de autoconfiguración en la barra superior.

### Mejoras

- Todo o nada: si algo falla, tu configuración queda intacta.

## [0.2.1] - 2026-12-10

### Novedades

- El comando `display00` abre la app desde el terminal sin bloquearlo.
- Opciones `--foreground`, `--version` y `--help`.
- `install.sh` permite instalar la AppImage como comando con su icono (`--appimage`).

### Mejoras

- Aviso si `~/.local/bin` no está en el `PATH`.
- Documentación de cómo abrir la app con cada método de instalación.

## [0.2.0] - 2026-12-10

### Novedades

- Compatible con Hyprland con configuración Lua y clásica, y con versiones antiguas.
- Paquetes `.deb`, `.rpm`, AppImage, AUR, flake de Nix, script de instalación y `tar.gz`.
- Sección **Sistema** en Ajustes.
- Bloqueo con `hyprlock` como alternativa en el modo tapa.
- Documentación completa y licencia MIT.

### Mejoras

- El servicio se adapta a cada sistema: paquete, NixOS, unidad propia o autoarranque XDG.
- Aviso en la interfaz si falta la línea que carga el archivo de monitores.
- El modo tapa se oculta en equipos sin tapa.

## [0.1.0] - 2026-12-10

### Novedades

- Primera versión: lienzo para colocar y configurar pantallas en Hyprland.
- Aplicar cambios con confirmación y reversión automática en 15 s.
- Modo tapa con bloqueo de sesión opcional.
- Memoria por monitor: recuerda resolución, refresco, escala, rotación y disposición.
- Autoconfiguración al conectar pantallas nuevas.
- Actualización en tiempo real de monitores y tapa.
- Duplicar pantalla (mirror) en pantallas externas.
- Modo claro y oscuro, con opción Sistema.
- Atajos de teclado: flechas, Ctrl+S, Ctrl+Z y Esc.
- Nuevo logo.

### Mejoras

- Imán más fuerte al colocar pantallas; con Ctrl se mueven libremente.
- Interfaz reorganizada con pestañas por pantalla y barra flotante de Aplicar y Descartar.
- Solo se ofrecen escalas válidas para cada resolución.
- Tapa sin parpadeos y menor consumo en reposo.

### Correcciones

- Por HDMI se usan modos de PC para que el negro no se vea gris.
- Los archivos de ajustes corruptos ya no reinician la configuración.
- Falso aviso de cambios sin aplicar al llegar un evento.
- Texto recortado en los desplegables.
