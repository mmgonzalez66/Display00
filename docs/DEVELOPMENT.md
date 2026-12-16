# Desarrollo

## Arquitectura

Monorepo con workspace de Cargo y un frontend en pnpm.

```
src/                      Frontend React + TypeScript (Vite)
  components/             LayoutCanvas, MonitorPanel, LidCard, SettingsDialog, IncludeBanner...
  lib/                    api.ts (llamadas Tauri), layout.ts, snap.ts (+ tests), theme.ts
src-tauri/                App Tauri 2 (binario `display00`): lib.rs (comandos), watch.rs (eventos)
crates/display00-core/    Lógica compartida (sin UI)
  ipc.rs                  Sockets de Hyprland, detección Lua/clásico, hyprctl
  monitor.rs              Modelo de monitor
  config.rs               Generación/lectura de monitors.lua|conf, include, copias (backups)
  modes.rs                Modos "de PC" en HDMI (rango de color)
  profiles.rs             Memoria por monitor (EDID) y por combinación
  settings.rs             settings.json
  lid.rs                  Estado de la tapa (ACPI)
  clamshell.rs            Máquina de estados del modo tapa (con tests)
  service.rs              Instalación/control del servicio display00d
crates/display00d/        Daemon (autoconfiguración + modo tapa + inhibidor de logind)
packaging/                unidad systemd, .desktop, PKGBUILD (arch)
scripts/install.sh        Instalador desde código
flake.nix                 Paquete Nix, módulos NixOS y Home Manager
.github/workflows/        ci.yml y release.yml
```

### Comunicación con Hyprland

- **Lecturas**: directamente por el socket de control `.socket.sock` (p. ej. `j/monitors all`), sin lanzar procesos. Los eventos llegan por `.socket2.sock`. La instancia se descubre en las carpetas de socket de `$XDG_RUNTIME_DIR/hypr/<firma>`.
- **Acciones** (poco frecuentes): por `hyprctl`.
- **Lua vs clásico**: `ipc::detect_flavor` devuelve Lua si existe `~/.config/hypr/hyprland.lua` (respeta `XDG_CONFIG_HOME`). En Lua las acciones van con `hyprctl eval '<lua>'` (`hl.monitor{...}`) y el archivo es `monitors.lua`; en clásico, `hyprctl keyword monitor ...` / `dispatch` y `monitors.conf`. Cada acción (`MonitorCmd`) lleva las dos variantes.

### Datos en disco

| Archivo | Contenido |
|---|---|
| `~/.config/display00/settings.json` | `lidMode`, `autoConfigure`, `lockOnLidClose`, `lockCommand` (el daemon lo relee al cambiar mtime/tamaño) |
| `~/.config/display00/monitors.json` | configuración por monitor (EDID) y perfiles por combinación |
| `~/.local/state/display00/clamshell.json` | estado del modo tapa (pantalla interna guardada, qué desactivamos nosotros, espejos pendientes) |
| `$XDG_RUNTIME_DIR/display00d.pid` (o `~/.local/state/display00/run/display00d.pid`) | pid del daemon en modo sin systemd |
| `~/.local/state/display00/display00d.lock` | cerrojo (`flock`) de instancia única: una segunda copia espera a que termine la activa |
| `~/.local/share/display00/hyprland-autostart` | modo sin systemd: ruta del daemon que el archivo de monitores arranca con Hyprland (`config::with_autostart`) |

Todas las escrituras se hacen con fichero temporal + `rename`. Se respetan `XDG_CONFIG_HOME` y `XDG_STATE_HOME`.

### Servicio

`service.rs` distingue tres casos: unidad **aportada por paquete/Nix** (solo `enable --now`), **systemd propio** (copia del binario a `~/.local/share/display00/` si no está en una ruta estable y escribe la unidad de usuario) y **sin systemd** (autoarranque XDG + arranque desacoplado + bloque `exec-once`/`hyprland.start` en el archivo de monitores, que `install.sh` escribe igual: un test compara ambos). El daemon localiza su binario con `$DISPLAY00D`, junto al ejecutable, `/usr/bin`, `/usr/lib/display00`, `/usr/local/bin` o `$PATH`.

## Entorno de desarrollo

Requisitos: Rust ≥ 1.88, Node ≥ 20, pnpm 10 y las dependencias de Tauri (`webkit2gtk-4.1`, `gtk3`...). Con Nix: `nix develop`.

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
pnpm test:ui                                 # tests del frontend (snap)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Empaquetado y release

Los paquetes los genera Tauri (`bundle.targets`: deb, rpm, appimage) con `pnpm tauri build`; la configuración (dependencias, ficheros extra: `display00d` y la unidad systemd) está en `src-tauri/tauri.conf.json`.

### Proceso de release

0. Añade a `CHANGELOG.md` una sección `## [X.Y.Z] - YYYY-MM-DD` (con `### Novedades`, `### Mejoras`, `### Correcciones`) antes de etiquetar: es lo que ve el usuario en la ventana "Novedades" y el cuerpo de la release; el workflow falla si falta. Las versiones suben de parche (0.4.2, 0.4.3…).
1. Sube la versión en todos estos sitios: `src-tauri/tauri.conf.json` (`version`), `package.json`, `Cargo.toml` (`[workspace.package] version`; `src-tauri/Cargo.toml` también tiene versión propia) y `version` en `flake.nix`. Actualiza también `pkgver` en `packaging/arch/PKGBUILD`.
2. Commit y etiqueta:

   ```sh
   git tag vX.Y.Z && git push origin main vX.Y.Z
   ```

3. `release.yml` (al empujar una etiqueta `v*`, en `ubuntu-22.04`) construye y publica en GitHub Releases: `Display00_X.Y.Z_amd64.deb`, `Display00-X.Y.Z-1.x86_64.rpm`, `Display00_X.Y.Z_amd64.AppImage`, `display00-X.Y.Z-linux-x86_64.tar.gz`, `SHA256SUMS` y `SHA256SUMS.minisig` (firma minisign de `SHA256SUMS`), con las notas tomadas de la sección de `CHANGELOG.md` de esa versión. La firma usa el secreto `MINISIGN_SECRET_KEY` de GitHub Actions.
4. **Nix**: la primera vez, `pnpmDeps.hash` en `flake.nix` es `lib.fakeHash`. Ejecuta `nix build`, copia el hash `got: sha256-...` al flake y haz commit; genera también `flake.lock` con `nix flake lock`.
5. **AUR** (automático; **pendiente**: aún no hay cuenta AUR con la clave de `AUR_SSH_PRIVATE_KEY` registrada, así que el trabajo `aur` falla al subir y `display00-bin` no está publicado): tras publicar la release, el trabajo `aur` (`.github/workflows/aur.yml`) genera el PKGBUILD de `display00-bin` desde `packaging/arch/PKGBUILD-bin` (`mkpkgbuild-bin.sh` pone `pkgver` y el sha256 del tar.gz firmado), lo prueba con `makepkg` en Arch y lo sube a AUR con el secreto `AUR_SSH_PRIVATE_KEY` (clave SSH registrada en la cuenta AUR). Si falla, la release sigue publicada: reinténtalo en Actions → AUR → Run workflow con la versión. La release incluye también `display00-bin-X.Y.Z-1-x86_64.pkg.tar.zst`, hecho con el mismo PKGBUILD, que el temporizador instala encima con `pacman -U`. `display00` y `display00-git` (compilan desde el código) no se publican en AUR.

### Firma de las releases

Los clientes (`display00-update.service` y el servicio `display00d` en AppImage/`install.sh`) solo instalan una versión si `SHA256SUMS.minisig` verifica contra la clave pública embebida, que es `packaging/minisign.pub`. Las releases sin firma no se instalan nunca.

- El secreto **`MINISIGN_SECRET_KEY`** (Settings → Secrets and variables → Actions) contiene la clave privada; `release.yml` firma `SHA256SUMS` con ella.
- La **clave privada vive fuera del repositorio**: guarda una copia de seguridad en un lugar seguro y no la subas nunca.
- **Si se pierde** (o se compromete), hay que generar un par nuevo, publicar la nueva clave pública en `packaging/minisign.pub` y actualizar el secreto. Los clientes antiguos **no podrán actualizarse solos**: tendrán que reinstalar a mano la versión que incluya la clave nueva.
- Verificación manual de una descarga: ver [INSTALL.md](INSTALL.md#verificar-la-descarga).
