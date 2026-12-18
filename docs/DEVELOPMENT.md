# Desarrollo

## Arquitectura

Monorepo con workspace de Cargo y un frontend en pnpm.

```
src/                      Frontend React + TypeScript (Vite)
  components/             LayoutCanvas, MonitorPanel, LidCard, SettingsDialog, IncludeBanner...
  lib/                    api.ts (llamadas Tauri), layout.ts, snap.ts, themes.ts y theme.ts (temas),
                          uiStyle.ts (estilos)... con sus tests *.test.ts
src-tauri/                App Tauri 2 (binario `display00`): lib.rs (comandos), watch.rs (eventos),
                          relaunch.rs (reinicio tras una actualización)
crates/display00-core/    Lógica compartida (sin UI)
  ipc.rs                  Sockets de Hyprland, detección Lua/clásico, hyprctl
  monitor.rs              Modelo de monitor
  config.rs               Generación/lectura de monitors.lua|conf, include, copias (backups)
  modes.rs                Modos "de PC" en HDMI (rango de color)
  profiles.rs             Memoria por monitor (EDID) y por combinación
  settings.rs             settings.json
  lid.rs                  Estado de la tapa (ACPI, interruptor SW_LID o logind)
  clamshell.rs            Máquina de estados del modo tapa (con tests)
  takeover.rs             Toma de control: desactivar y restaurar las reglas anteriores
  service.rs              Instalación/control del servicio display00d
  update.rs               Actualizaciones: consulta a GitHub, firma minisign + sha256, instalación
crates/display00d/        Daemon (autoconfiguración + modo tapa + inhibidor de logind + actualizaciones)
packaging/                unidades systemd (daemon y temporizador de actualización), .desktop,
                          scripts deb/rpm, PKGBUILD (arch), minisign.pub
scripts/install.sh        Instalador desde código
flake.nix                 Paquete Nix, módulos NixOS y Home Manager (nix/release.json: binario precompilado)
.github/workflows/        ci.yml, release.yml, aur.yml y nix.yml
```

### Comunicación con Hyprland

- **Lecturas**: directamente por el socket de control `.socket.sock` (p. ej. `j/monitors all`), sin lanzar procesos. Los eventos llegan por `.socket2.sock`. La instancia es la de `HYPRLAND_INSTANCE_SIGNATURE` o, si no, la más reciente de `$XDG_RUNTIME_DIR/hypr`, `/run/user/<uid>/hypr` o `/tmp/hypr` (Hyprland < 0.40), por ese orden; solo valen carpetas y sockets del propio usuario que no sean enlaces simbólicos (`Hyprland::discover`).
- **Acciones** (poco frecuentes): por `hyprctl`.
- **Lua vs clásico**: `ipc::detect_flavor` devuelve Lua si existe `~/.config/hypr/hyprland.lua` (respeta `XDG_CONFIG_HOME`); `Hyprland::flavor` usa además el clásico si el Hyprland en marcha es anterior a la 0.55. En Lua las acciones van con `hyprctl eval '<lua>'` (`hl.monitor{...}`) y el archivo es `monitors.lua`; en clásico, `hyprctl keyword monitor ...` / `dispatch` y `monitors.conf`. Cada acción (`MonitorCmd`) lleva las dos variantes.

### Datos en disco

| Archivo | Contenido |
|---|---|
| `~/.config/display00/settings.json` | `lidMode`, `autoConfigure`, `lockOnLidClose`, `lockCommand`, `autoUpdate` (el daemon lo relee al cambiar mtime/tamaño); si está ilegible, antes de sobrescribirlo se copia a `settings.json.corrupt-<segundos Unix>` |
| `~/.config/display00/monitors.json` | configuración por monitor (EDID) y perfiles por combinación |
| `~/.local/state/display00/clamshell.json` | estado del modo tapa (pantalla interna guardada, qué desactivamos nosotros, espejos pendientes) |
| `$XDG_RUNTIME_DIR/display00d.pid` (o `~/.local/state/display00/run/display00d.pid`) | pid del daemon en modo sin systemd |
| `~/.local/state/display00/display00d.lock` | cerrojo (`flock`) de instancia única: una segunda copia espera a que termine la activa |
| `~/.local/share/display00/hyprland-autostart` | modo sin systemd: ruta del daemon que el archivo de monitores arranca con Hyprland (`config::with_autostart`) |
| `~/.local/state/display00/update.json` | última comprobación de actualizaciones, versión publicada y último error |

Todas las escrituras se hacen con fichero temporal + `rename`. Se respetan `XDG_CONFIG_HOME` y `XDG_STATE_HOME`.

### Servicio

`service.rs` distingue tres casos: unidad **aportada por paquete/Nix** (solo `enable --now`), **systemd propio** (copia del binario a `~/.local/share/display00/` si no está en una ruta estable y escribe la unidad de usuario) y **sin systemd** (arranque desacoplado + bloque `exec-once`/`hyprland.start` en el archivo de monitores, porque Hyprland no lee el autoarranque XDG, + `~/.config/autostart/display00d.desktop` para otros entornos; `install.sh` escribe el mismo bloque y un test compara ambos). El daemon localiza su binario con `$DISPLAY00D`, junto al ejecutable, `/usr/bin`, `/usr/lib/display00`, `/usr/local/bin` o `$PATH`.

## Entorno de desarrollo

Requisitos: Rust ≥ 1.88, Node ≥ 22.12, pnpm 10 y las dependencias de Tauri (`webkit2gtk-4.1`, `gtk3`...). Con Nix: `nix develop`. Node: Vite 8 pide 20.19+ o 22.12+, y `pnpm test:ui` usa `--experimental-strip-types`, que no existe antes de Node 22.6 (el CI usa Node 22).

```sh
git clone https://github.com/mmgonzalez66/Display00 && cd Display00
pnpm install
pnpm tauri dev        # compila display00d y arranca Vite + la app
```

Compilar sin empaquetar:

```sh
pnpm tauri build --no-bundle   # target/release/display00 (+ display00d compilado por beforeBuildCommand)
cargo build --release -p display00d
```

Para probar el daemon desde el árbol de compilación, la app lo busca junto a su propio ejecutable; también puedes fijar `DISPLAY00D=/ruta/display00d`.

## Tests y calidad

Lo que ejecuta el CI (`ci.yml`, en push a `main` y PRs):

```sh
pnpm build                                   # tsc + vite
pnpm test:ui                                 # tests del frontend (src/lib/*.test.ts)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`pnpm test:ui` ejecuta con Node, uno tras otro, los `src/lib/*.test.ts` que figuran en el script `test:ui` de `package.json`. Un archivo de test nuevo no se ejecuta hasta que lo añades a esa lista.

## Empaquetado y release

Los paquetes los genera Tauri (`bundle.targets`: deb, rpm, appimage) con `pnpm tauri build`; la configuración (dependencias, ficheros extra: `display00d` y la unidad systemd) está en `src-tauri/tauri.conf.json`.

### Proceso de release

0. Añade a `CHANGELOG.md` una sección `## [X.Y.Z] - YYYY-MM-DD` (con `### Novedades`, `### Mejoras`, `### Correcciones`) antes de etiquetar: es lo que ve el usuario en la ventana "Novedades" y el cuerpo de la release; el workflow falla si falta. Añade también la versión a la lista que comprueba `src/lib/changelog.test.ts`, que lee el `CHANGELOG.md` real. Lo habitual es subir el parche (0.5.9 → 0.5.10, 0.6.0 → 0.6.1); el número menor sube con los cambios grandes (0.5.0, 0.6.0). Los números se comparan como enteros: 0.5.10 es posterior a 0.5.9.
1. Sube la versión en todos estos sitios: `src-tauri/tauri.conf.json` (`version`), `package.json`, `Cargo.toml` (`[workspace.package] version`), `src-tauri/Cargo.toml` (tiene versión propia) y `version` en `flake.nix`; `release.yml` falla si la etiqueta no coincide con la de `Cargo.toml`, `tauri.conf.json`, `package.json` y `flake.nix`. Después, `cargo check` actualiza `Cargo.lock`. Actualiza también `pkgver` en `packaging/arch/PKGBUILD`, `PKGBUILD-bin`, `PKGBUILD-release` y `PKGBUILD-git` (`X.Y.Z.r0.g0000000`), y los nombres de archivo con la versión en `README.md`, `docs/INSTALL.md`, `docs/TROUBLESHOOTING.md` y `packaging/README-notes.md`. `nix/release.json` no se toca: lo actualiza la propia release (paso 4).
2. Commit y etiqueta:

   ```sh
   git tag vX.Y.Z && git push origin main vX.Y.Z
   ```

3. `release.yml` (al empujar una etiqueta `v*`):
   - **`build`** (`ubuntu-22.04`): comprueba que la etiqueta coincide con la versión, ejecuta `pnpm test:ui` y `cargo test --workspace` como puerta, compila con `pnpm tauri build`, rechaza binarios que exijan glibc > 2.35, prueba que los binarios del tar.gz y del `.deb` arrancan con `--version`, genera los paquetes de pacman y toma las notas de la sección de `CHANGELOG.md` de esa versión.
   - **`publish`** (`ubuntu-24.04`, sin código del proyecto): calcula `SHA256SUMS`, lo firma con minisign usando el secreto `MINISIGN_SECRET_KEY` (sin él, avisa y no publica `SHA256SUMS.minisig`, así que el actualizador rechazará esa versión) y publica primero como borrador y, con todo subido, como release.
   - Archivos publicados: `Display00_X.Y.Z_amd64.deb`, `Display00-X.Y.Z-1.x86_64.rpm`, `Display00_X.Y.Z_amd64.AppImage`, `display00-X.Y.Z-linux-x86_64.tar.gz`, `display00-X.Y.Z-1-x86_64.pkg.tar.zst`, `display00-bin-X.Y.Z-1-x86_64.pkg.tar.zst`, `SHA256SUMS` y `SHA256SUMS.minisig`.
   - Una etiqueta con guion (`v0.7.0-rc.1`) se publica como preversión, sin paquetes de pacman, sin Nix y sin AUR.
4. **Nix**: tras publicar, el trabajo `nix-pin` actualiza `nix/release.json` (versión, URL y hash del tar.gz para `display00-bin`) y lo sube a `main` con el commit `nix: binario precompilado vX.Y.Z`; haz `git pull` antes de seguir. Si falla, haz ese cambio a mano. Si cambia `pnpm-lock.yaml`, actualiza `pnpmDeps.hash` en `flake.nix`: el workflow `nix.yml` falla y muestra el hash correcto (`got: sha256-...`).
5. **AUR** (automático; **pendiente**: aún no hay cuenta AUR con la clave de `AUR_SSH_PRIVATE_KEY` registrada, así que el trabajo `aur` falla al subir y `display00-bin` no está publicado): tras publicar la release, el trabajo `aur` (`.github/workflows/aur.yml`) genera el PKGBUILD de `display00-bin` desde `packaging/arch/PKGBUILD-bin` (`mkpkgbuild-bin.sh` pone `pkgver` y el sha256 del tar.gz firmado), lo prueba con `makepkg` en Arch y lo sube a AUR con el secreto `AUR_SSH_PRIVATE_KEY` (clave SSH registrada en la cuenta AUR). Si falla, la release sigue publicada: reinténtalo en Actions → AUR → Run workflow con la versión. La release incluye también `display00-bin-X.Y.Z-1-x86_64.pkg.tar.zst`, hecho con el mismo PKGBUILD, y `display00-X.Y.Z-1-x86_64.pkg.tar.zst` (de `PKGBUILD-release`): el temporizador instala encima, con `pacman -U`, el del mismo nombre que el paquete instalado. `display00` y `display00-git` (compilan desde el código) no se publican en AUR.

### Firma de las releases

Los clientes (el temporizador `display00-update.service`, el servicio `display00d` en AppImage, `install.sh` de usuario y Nix, e **Instalar ahora** en la app) solo instalan una versión si `SHA256SUMS.minisig` verifica contra la clave pública embebida, que es `packaging/minisign.pub`. Las releases sin firma no se instalan nunca.

- El secreto **`MINISIGN_SECRET_KEY`** (Settings → Secrets and variables → Actions) contiene la clave privada; `release.yml` firma `SHA256SUMS` con ella.
- La **clave privada vive fuera del repositorio**: guarda una copia de seguridad en un lugar seguro y no la subas nunca.
- **Si se pierde** (o se compromete), hay que generar un par nuevo, publicar la nueva clave pública en `packaging/minisign.pub` y actualizar el secreto. Los clientes antiguos **no podrán actualizarse solos**: tendrán que reinstalar a mano la versión que incluya la clave nueva.
- Verificación manual de una descarga: ver [INSTALL.md](INSTALL.md#verificar-la-descarga).
