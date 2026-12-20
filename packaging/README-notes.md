# Packaging notes (for docs)

Version 0.7.0. Identifier `net.apfutura.display00`.

## Files
- `src-tauri/tauri.conf.json`: bundle targets deb/rpm/appimage, metadata, extra files (`display00d` to `/usr/bin`, unit to `/usr/lib/systemd/user/display00d.service`; AppImage gets `usr/bin/display00d`).
- `packaging/systemd/display00d.service`: user unit. deb/rpm (`packaging/scripts/postinst.sh`) and pacman (`packaging/arch/display00.install`) enable it for every user (`systemctl --global enable`); otherwise the app enables and starts it on launch.
- `packaging/systemd/display00-update.{service,timer}`: root updater (`display00d --system-update`, every 6 h) for deb/rpm/pacman and `install.sh --system` (cron in `/etc/cron.d/display00` without systemd). Packages enable it once; it skips the update if any user has `"autoUpdate": false`.
- `packaging/display00.desktop`: desktop entry (used by install.sh, Arch, tarball; Tauri generates its own `Display00.desktop` for deb/rpm/AppImage).
- `packaging/arch/PKGBUILD` (tag source `v$pkgver`, run `updpkgsums`) and `PKGBUILD-git` (`display00-git`, rename to PKGBUILD for AUR).
- `packaging/arch/PKGBUILD-bin`: `display00-bin` (prebuilt tarball). `mkpkgbuild-bin.sh` fills in `pkgver` and the tarball sha256 for both the release (`display00-bin-X-1-x86_64.pkg.tar.zst`) and AUR (`aur.yml`).
- `packaging/arch/PKGBUILD-release`: binary `display00` package built by the release workflow from the tarball (`display00-X-1-x86_64.pkg.tar.zst`, listed in the signed SHA256SUMS). The Arch root timer installs it with `pacman -U`; keep `pkgname=display00` so it upgrades the AUR package.
- `flake.nix`: `packages.default|display00|display00-bin` (`display00-bin` only on x86_64), `apps.default|display00d`, `devShells.default`, `nixosModules.default`, `homeManagerModules.default` (`programs.display00.enable`, `.package`, `.prebuilt`, `.autoUpdate`, and `.hyprlandInclude` in Home Manager). `nix/release.json` pins the release tarball used by `display00-bin`.
- `scripts/install.sh`: source/tarball install; `--system` (/usr/local, sudo/doas), `--yes`, `--no-deps`, `--uninstall`. User install puts a unit in `~/.config/systemd/user`.
- `.github/workflows/ci.yml` (fmt, clippy -D warnings, test, pnpm build, test:ui), `release.yml` (on tag `v*`; its `nix-pin` job updates `nix/release.json`), `aur.yml` (`display00-bin` to AUR) and `nix.yml` (flake check, `pnpmDeps` hash, `display00-bin`).

## Commands
- Build all bundles: `pnpm tauri build` -> `target/release/bundle/{deb,rpm,appimage}/`
  (`Display00_0.7.0_amd64.deb`, `Display00-0.7.0-1.x86_64.rpm`, `Display00_0.7.0_amd64.AppImage`).
- Release assets: the three above + `display00-<ver>-linux-x86_64.tar.gz` + `display00-<ver>-1-x86_64.pkg.tar.zst` + `display00-bin-<ver>-1-x86_64.pkg.tar.zst` + `SHA256SUMS` + `SHA256SUMS.minisig`.
- Arch: `cd packaging/arch && makepkg -si`.
- Nix: `nix run github:mmgonzalez66/Display00` (or `#display00-bin`, prebuilt). When `pnpm-lock.yaml` changes, update `pnpmDeps.hash` in `flake.nix` (`nix.yml` fails and prints the `got:` hash).
- Nix with Home Manager: Hyprland config is read-only; set `programs.display00.hyprlandInclude = true`
  (appends `source = ~/.config/hypr/monitors.conf`).

## Known gaps
- LICENSE (MIT) is present and installed by the PKGBUILDs and the tarball.
- deb/rpm bundles also ship Tauri's `libgsttauriasset.so` (media plugin, ~harmless); could be dropped with `bundleMediaFramework` only affecting AppImage.
- Local builds on Arch link against glibc 2.39; release builds on ubuntu-22.04 (glibc 2.35) are what supports Debian 12+/Ubuntu 22.04+. `release.yml` fails if a binary needs a newer glibc; the updater refuses to install on glibc < 2.35 and on musl/non-x86_64.
- The `.rpm` requires by soname (`libwebkit2gtk-4.1.so.0()(64bit)`, `libgtk-3.so.0()(64bit)`), valid on Fedora and openSUSE (the rpm crate used by Tauri does not auto-generate requires). The `.deb` has no `depends` in tauri.conf.json: Tauri already adds `libwebkit2gtk-4.1-0, libgtk-3-0` (declaring them duplicated the field).
- deb/rpm ship `Display00.desktop` (Tauri names it after productName) while install.sh/tarball/Arch use `display00.desktop`; not unified because that needs renaming productName.
- dpkg may warn about `/usr/lib/systemd/system` on removal: Tauri also packs the parent directories of the extra files; harmless.
- NixOS/HM unit is wanted by `default.target` and `graphical-session.target` (Hyprland without UWSM never starts the latter).
