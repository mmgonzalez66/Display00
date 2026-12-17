# Packaging notes (for docs)

Version 0.5.10. Identifier `net.apfutura.display00`.

## Files
- `src-tauri/tauri.conf.json`: bundle targets deb/rpm/appimage, metadata, extra files (`display00d` to `/usr/bin`, unit to `/usr/lib/systemd/user/display00d.service`; AppImage gets `usr/bin/display00d`).
- `packaging/systemd/display00d.service`: user unit (not enabled by packages; the app enables it).
- `packaging/display00.desktop`: desktop entry (used by install.sh, Arch, tarball; Tauri generates its own `Display00.desktop` for deb/rpm/AppImage).
- `packaging/arch/PKGBUILD` (tag source `v$pkgver`, run `updpkgsums`) and `PKGBUILD-git` (`display00-git`, rename to PKGBUILD for AUR).
- `packaging/arch/PKGBUILD-release`: binary `display00` package built by the release workflow from the tarball (`display00-X-1-x86_64.pkg.tar.zst`, listed in the signed SHA256SUMS). The Arch root timer installs it with `pacman -U`; keep `pkgname=display00` so it upgrades the AUR package.
- `flake.nix`: `packages.default`, `apps.default|display00d`, `devShells.default`, `nixosModules.default`, `homeManagerModules.default` (`programs.display00.enable`, `.package`, `.hyprlandInclude`).
- `scripts/install.sh`: source/tarball install; `--system` (/usr/local, sudo/doas), `--yes`, `--no-deps`, `--uninstall`. User install puts a unit in `~/.config/systemd/user`.
- `.github/workflows/ci.yml` (fmt, clippy -D warnings, test, pnpm build, test:ui) and `release.yml` (on tag `v*`).

## Commands
- Build all bundles: `pnpm tauri build` -> `target/release/bundle/{deb,rpm,appimage}/`
  (`Display00_0.5.10_amd64.deb`, `Display00-0.5.10-1.x86_64.rpm`, `Display00_0.5.10_amd64.AppImage`).
- Release assets: the three above + `display00-<ver>-linux-x86_64.tar.gz` + `SHA256SUMS`.
- Arch: `cd packaging/arch && makepkg -si`.
- Nix: `nix run github:mmgonzalez66/Display00`; first build needs `pnpmDeps.hash` filled in (build once, copy the `got:` hash), and `nix flake lock` to create flake.lock.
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
