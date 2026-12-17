{
  description = "Display00: display settings manager for Hyprland (GUI + monitor/lid daemon)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f system nixpkgs.legacyPackages.${system});

      # Última release publicada (la actualiza el workflow de release al publicar).
      release = builtins.fromJSON (builtins.readFile ./nix/release.json);

      # Librerías de los binarios de la release: display00-bin y la autoactualización.
      binLibs = pkgs: with pkgs; [
        stdenv.cc.cc.lib
        glib
        glib-networking
        gtk3
        gdk-pixbuf
        cairo
        dbus
        libsoup_3
        librsvg
        webkitgtk_4_1
      ];

      mkPackage = pkgs:
        pkgs.rustPlatform.buildRustPackage (finalAttrs: {
          pname = "display00-unwrapped";
          version = "0.5.10";
          src = self;

          cargoLock.lockFile = ./Cargo.lock;

          pnpmDeps = pkgs.fetchPnpmDeps {
            pnpm = pkgs.pnpm_10;
            inherit (finalAttrs) pname version src;
            fetcherVersion = 5;
            hash = "sha256-BK8gMl7UcWhnVrUrCxbb5hIR1GvWx9LaCOzTmT3N+bE=";
          };

          nativeBuildInputs = with pkgs; [
            cargo-tauri.hook
            nodejs
            pnpm_10
            pnpmConfigHook
            pkg-config
          ];

          buildInputs = with pkgs; [
            openssl
            webkitgtk_4_1
            gtk3
            glib-networking
            librsvg
          ];

          # The tauri hook runs `cargo tauri build` inside src-tauri and installs the
          # contents of the deb bundle (display00, display00d, desktop file, icons, unit).
          # beforeBuildCommand builds the daemon with cargo (offline vendored deps OK).
          # El entorno de GTK lo pone el lanzador (wrapDisplay00), también para la versión
          # autoactualizada.
          dontWrapGApps = true;
          cargoRoot = ".";
          buildAndTestSubdir = "src-tauri";
          tauriBundleType = "deb";
          # The hook builds with an explicit --target, so the daemon (built by
          # beforeBuildCommand) lives under target/<triple>/release, not target/release.
          tauriBuildFlags = [
            "--config"
            (builtins.toJSON {
              bundle.linux.deb.files."/usr/bin/display00d" =
                "../target/${pkgs.stdenv.hostPlatform.rust.rustcTarget}/release/display00d";
            })
          ];

          postInstall = ''
            substituteInPlace $out/lib/systemd/user/display00d.service \
              --replace-fail /usr/bin/display00d $out/bin/display00d
            # Launchers without the profile in PATH need an absolute Exec=.
            for f in $out/share/applications/*.desktop; do
              [ -e "$f" ] || continue
              sed -i -E 's|^Exec=display00( \|$)|Exec='"$out"'/bin/display00\1|' "$f"
            done
          '';

          meta = {
            description = "Display settings manager for Hyprland";
            homepage = "https://github.com/mmgonzalez66/Display00";
            license = pkgs.lib.licenses.mit;
            mainProgram = "display00";
            platforms = systems;
          };
        });

      # Binario precompilado de la release (tar.gz firmado del CI): sin compilar Rust ni
      # pnpm. Solo x86_64. Para usarlo: programs.display00.prebuilt = true.
      mkBinPackage = pkgs:
        pkgs.stdenv.mkDerivation {
          pname = "display00-bin-unwrapped";
          inherit (release) version;
          src = pkgs.fetchurl { inherit (release) url hash; };

          nativeBuildInputs = [ pkgs.autoPatchelfHook ];
          buildInputs = binLibs pkgs;

          dontConfigure = true;
          dontBuild = true;

          installPhase = ''
            runHook preInstall
            install -Dm755 display00 $out/bin/display00
            install -Dm755 display00d $out/bin/display00d
            install -Dm644 display00d.service $out/lib/systemd/user/display00d.service
            substituteInPlace $out/lib/systemd/user/display00d.service \
              --replace-fail /usr/bin/display00d $out/bin/display00d
            install -Dm644 display00.desktop $out/share/applications/display00.desktop
            sed -i -E 's|^Exec=display00( \|$)|Exec='"$out"'/bin/display00\1|' \
              $out/share/applications/display00.desktop
            install -Dm644 icons/display00.svg $out/share/icons/hicolor/scalable/apps/display00.svg
            for s in 32 64 128; do
              install -Dm644 icons/''${s}x''${s}.png $out/share/icons/hicolor/''${s}x''${s}/apps/display00.png
            done
            install -Dm644 icons/icon.png $out/share/icons/hicolor/512x512/apps/display00.png
            runHook postInstall
          '';

          meta = {
            description = "Display settings manager for Hyprland (prebuilt release binary)";
            homepage = "https://github.com/mmgonzalez66/Display00";
            license = pkgs.lib.licenses.mit;
            mainProgram = "display00";
            platforms = [ "x86_64-linux" ];
            sourceProvenance = [ pkgs.lib.sourceTypes.binaryNativeCode ];
          };
        };

      # Paquete final: lanzadores en bin/ (entorno de GTK, curl/tar para el actualizador) y la
      # unidad y el .desktop apuntando a ellos. Con selfUpdate (x86_64) el lanzador usa la
      # versión que instala la autoactualización en ~/.local/share/display00/nix si es más
      # nueva que la de la store y se preparó (patchelf) para estas mismas librerías; si no,
      # la de la store. Así se actualiza sola como en el resto de distros, sin nixos-rebuild.
      wrapDisplay00 = pkgs: pkgs.lib.makeOverridable ({ core, selfUpdate ? true }:
        let
          inherit (pkgs) lib;
          canSelfUpdate = selfUpdate && pkgs.stdenv.hostPlatform.system == "x86_64-linux";
          interp = pkgs.stdenv.cc.bintools.dynamicLinker;
          rpath = lib.makeLibraryPath (binLibs pkgs);
          tools = lib.makeBinPath (with pkgs; [ curl gnutar gzip ]);
          coreutils = "${pkgs.coreutils}/bin";
          launcher = name: pkgs.writeText "display00-launcher-${name}" (''
            #!${pkgs.runtimeShell}
            export DISPLAY00D=@out@/bin/display00d
            PATH="''${PATH:+$PATH:}${tools}"
            export PATH
          '' + lib.optionalString canSelfUpdate ''
            ov="''${XDG_DATA_HOME:-$HOME/.local/share}/display00/nix"
            export DISPLAY00_NIX_OVERLAY="$ov" DISPLAY00_NIX_BIN=@out@/bin \
              DISPLAY00_NIX_INTERP=${interp} DISPLAY00_NIX_RPATH=${rpath} \
              DISPLAY00_NIX_PATCHELF=${pkgs.patchelf}/bin/patchelf
            # Nunca como root (sudo -E / su conservan el HOME del usuario) ni con un overlay
            # que no sea del usuario actual.
            if [ "$(${coreutils}/id -u)" != 0 ] && [ -O "$ov" ] && [ -O "$ov/bin/${name}" ] \
              && [ -x "$ov/bin/${name}" ] && read -r v 2>/dev/null <"$ov/version" \
              && read -r l 2>/dev/null <"$ov/libs" \
              && [ "$l" = "$DISPLAY00_NIX_INTERP $DISPLAY00_NIX_RPATH" ] \
              && [ "$v" != "${core.version}" ] \
              && [ "$(printf '%s\n%s\n' "${core.version}" "$v" | ${coreutils}/sort -V | ${coreutils}/tail -n 1)" = "$v" ]; then
              exec "$ov/bin/${name}" "$@"
            fi
          '' + ''
            exec ${core}/bin/${name} "$@"
          '');
        in
        pkgs.stdenv.mkDerivation {
          pname = lib.removeSuffix "-unwrapped" core.pname;
          inherit (core) version;
          dontUnpack = true;
          nativeBuildInputs = [ pkgs.wrapGAppsHook3 ];
          # Esquemas, módulos GIO (TLS) y cargadores de imágenes para la interfaz.
          buildInputs = binLibs pkgs;
          dontWrapGApps = true;
          installPhase = ''
            runHook preInstall
            mkdir -p $out/bin
            substitute ${launcher "display00"} $out/bin/display00 --subst-var out
            substitute ${launcher "display00d"} $out/bin/display00d --subst-var out
            chmod 755 $out/bin/display00 $out/bin/display00d
            cp -rL --no-preserve=mode ${core}/share $out/share
            if [ -d ${core}/lib/systemd/user ]; then
              mkdir -p $out/lib/systemd
              cp -rL --no-preserve=mode ${core}/lib/systemd/user $out/lib/systemd/user
            fi
            # Unidad y .desktop: a los lanzadores, no a los binarios del paquete interno.
            for d in $out/share $out/lib; do
              [ -d "$d" ] && grep -rlF ${core} "$d" || true
            done | while read -r f; do
              substituteInPlace "$f" --replace-quiet ${core} $out
            done
            runHook postInstall
          '';
          postFixup = ''
            wrapGApp $out/bin/display00
          '';
          passthru.unwrapped = core;
          meta = core.meta // { mainProgram = "display00"; };
        });

      # Paquete elegido por los módulos.
      pickPackage = cfg: system:
        let p = nixpkgs.legacyPackages.${system}; in
        wrapDisplay00 p {
          core = if cfg.prebuilt then mkBinPackage p else mkPackage p;
          selfUpdate = cfg.autoUpdate;
        };

      # Home Manager style unit (sections).
      daemonService = pkg: {
        Unit = {
          Description = "Display00: autoconfiguración de monitores y modo tapa (Hyprland)";
          PartOf = [ "graphical-session.target" ];
          After = [ "graphical-session.target" ];
          StartLimitIntervalSec = 0;
        };
        Service = {
          ExecStart = "${pkg}/bin/display00d";
          Restart = "always";
          RestartSec = 2;
          KillMode = "process";
        };
        # default.target: Hyprland sin UWSM/integración systemd nunca activa
        # graphical-session.target y el daemon no arrancaría al iniciar sesión.
        Install.WantedBy = [ "default.target" "graphical-session.target" ];
      };
    in
    {
      packages = forAll (system: pkgs: rec {
        display00 = wrapDisplay00 pkgs { core = mkPackage pkgs; };
        default = display00;
      } // nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
        display00-bin = wrapDisplay00 pkgs { core = mkBinPackage pkgs; };
      });

      apps = forAll (system: pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/display00";
        };
        display00d = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/display00d";
        };
      });

      devShells = forAll (system: pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${system}.default.unwrapped ];
          packages = with pkgs; [ rustc cargo clippy rustfmt rust-analyzer nodejs pnpm_10 cargo-tauri ];
          shellHook = ''
            export XDG_DATA_DIRS="${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}:$XDG_DATA_DIRS"
          '';
        };
      });

      # NixOS: installs the package and a *user* unit (systemd.user.services).
      # NOTE: if Hyprland is managed by Home Manager its config is read-only, so
      # Display00 cannot write monitors.conf into hyprland.conf; use the Home Manager
      # module below with `hyprlandInclude = true`, or add
      #   source = ~/.config/hypr/monitors.conf
      # to your Hyprland config yourself.
      # Enabling the module (programs.display00.enable = true) starts display00d with every
      # graphical session (wantedBy graphical-session.target). With autoUpdate (default, x86_64)
      # Display00 updates itself like on other distros; otherwise via `nix flake update`.
      # `prebuilt = true` installs the release binary instead of compiling it.
      nixosModules.default = { config, lib, pkgs, ... }:
        let cfg = config.programs.display00; in {
          options.programs.display00 = {
            enable = lib.mkEnableOption "Display00 display settings manager";
            prebuilt = lib.mkOption {
              type = lib.types.bool;
              default = false;
              description = ''
                Use the prebuilt binary from the latest GitHub release (display00-bin, x86_64
                only) instead of building from source (Rust + pnpm, slow).
              '';
            };
            autoUpdate = lib.mkOption {
              type = lib.types.bool;
              default = true;
              description = ''
                Let Display00 update itself without a rebuild, as on other distros: newer
                signed releases are installed in ~/.local/share/display00/nix (patched for
                this package's libraries) and used instead of the store version until a
                rebuild brings a newer one. x86_64 only. Set to false for a purely
                declarative setup (updates then come with `nix flake update`).
              '';
            };
            package = lib.mkOption {
              type = lib.types.package;
              default = pickPackage cfg pkgs.stdenv.hostPlatform.system;
              defaultText = lib.literalExpression "display00 (or display00-bin with prebuilt = true), with autoUpdate";
              description = "The Display00 package to use.";
            };
          };
          config = lib.mkIf cfg.enable {
            environment.systemPackages = [ cfg.package ];
            systemd.user.services.display00d = {
              description = "Display00: autoconfiguración de monitores y modo tapa (Hyprland)";
              partOf = [ "graphical-session.target" ];
              after = [ "graphical-session.target" ];
              unitConfig.StartLimitIntervalSec = 0;
              # No para los usuarios de sistema (gdm/sddm, root...).
              unitConfig.ConditionUser = "!@system";
              # default.target: sin UWSM, graphical-session.target no se activa con Hyprland.
              wantedBy = [ "default.target" "graphical-session.target" ];
              # Las unidades de NixOS solo llevan un PATH mínimo (coreutils, grep, sed,
              # systemd...): sin esto el daemon no encuentra hyprctl, setsid ni el
              # comando de bloqueo. Mismo PATH que el resto de servicios de usuario.
              path = [ "/run/wrappers" "/etc/profiles/per-user/%u" "/run/current-system/sw" ];
              serviceConfig = {
                ExecStart = "${cfg.package}/bin/display00d";
                Restart = "always";
                RestartSec = 2;
                KillMode = "process";
              };
            };
          };
        };

      homeManagerModules.default = { config, lib, pkgs, ... }:
        let cfg = config.programs.display00; in {
          options.programs.display00 = {
            enable = lib.mkEnableOption "Display00 display settings manager";
            prebuilt = lib.mkOption {
              type = lib.types.bool;
              default = false;
              description = ''
                Use the prebuilt binary from the latest GitHub release (display00-bin, x86_64
                only) instead of building from source (Rust + pnpm, slow).
              '';
            };
            autoUpdate = lib.mkOption {
              type = lib.types.bool;
              default = true;
              description = ''
                Let Display00 update itself without a rebuild, as on other distros: newer
                signed releases are installed in ~/.local/share/display00/nix (patched for
                this package's libraries) and used instead of the store version until a
                rebuild brings a newer one. x86_64 only. Set to false for a purely
                declarative setup (updates then come with `nix flake update`).
              '';
            };
            package = lib.mkOption {
              type = lib.types.package;
              default = pickPackage cfg pkgs.stdenv.hostPlatform.system;
              defaultText = lib.literalExpression "display00 (or display00-bin with prebuilt = true), with autoUpdate";
              description = "The Display00 package to use.";
            };
            hyprlandInclude = lib.mkOption {
              type = lib.types.bool;
              default = false;
              description = ''
                Append `source = ~/.config/hypr/monitors.conf` to the Home Manager managed
                Hyprland config (read-only), so monitors written by Display00 are loaded.
                Only applies when wayland.windowManager.hyprland.enable is true.
              '';
            };
          };
          config = lib.mkIf cfg.enable (lib.mkMerge [
            {
              home.packages = [ cfg.package ];
              systemd.user.services.display00d = daemonService cfg.package;
            }
            (lib.mkIf (cfg.hyprlandInclude && (config.wayland.windowManager.hyprland.enable or false)) {
              wayland.windowManager.hyprland.extraConfig = ''
                source = ~/.config/hypr/monitors.conf
              '';
            })
          ]);
        };
    };
}
