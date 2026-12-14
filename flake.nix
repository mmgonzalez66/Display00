{
  description = "Display00: display settings manager for Hyprland (GUI + monitor/lid daemon)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f system nixpkgs.legacyPackages.${system});

      mkPackage = pkgs:
        pkgs.rustPlatform.buildRustPackage (finalAttrs: {
          pname = "display00";
          version = "0.5.3";
          src = self;

          cargoLock.lockFile = ./Cargo.lock;

          pnpmDeps = pkgs.fetchPnpmDeps {
            pnpm = pkgs.pnpm_10;
            inherit (finalAttrs) pname version src;
            fetcherVersion = 5;
            hash = "sha256-fKRhwkq2cc7b0Z0B+n2GBhgcCEs/Lmvy6zQYiXvTP1o=";
          };

          nativeBuildInputs = with pkgs; [
            cargo-tauri.hook
            nodejs
            pnpm_10
            pnpmConfigHook
            pkg-config
            wrapGAppsHook3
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
              sed -i -E 's|^Exec=display00( |$)|Exec='"$out"'/bin/display00\1|' "$f"
            done
          '';

          meta = {
            description = "Display settings manager for Hyprland";
            homepage = "https://github.com/marioxdlolhola/Display00";
            license = pkgs.lib.licenses.mit;
            mainProgram = "display00";
            platforms = systems;
          };
        });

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
        display00 = mkPackage pkgs;
        default = display00;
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
          inputsFrom = [ self.packages.${system}.default ];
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
      # graphical session (wantedBy graphical-session.target). Updates come via `nix flake update`.
      nixosModules.default = { config, lib, pkgs, ... }:
        let cfg = config.programs.display00; in {
          options.programs.display00 = {
            enable = lib.mkEnableOption "Display00 display settings manager";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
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
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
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
