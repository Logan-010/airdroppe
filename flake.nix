{
  description = "Airdroppe Flake";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";

    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    naersk = {
      url = "github:nix-community/naersk";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      fenix,
      naersk,
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
        };

        lib = pkgs.lib;
        isLinux = pkgs.stdenv.hostPlatform.isLinux;

        toolchain = with fenix.packages.${system}; combine [
          latest.toolchain
          targets.wasm32-unknown-unknown.latest.rust-std
        ];

        naersk-lib = pkgs.callPackage naersk {
          cargo = toolchain;
          rustc = toolchain;
        };

        frontend = pkgs.buildNpmPackage {
          pname = "airdroppe-frontend";
          version = "0.1.0";

          src = lib.cleanSourceWith {
            src = ./ui;
            filter =
              path: type:
              lib.cleanSourceFilter path type
              && !(builtins.elem (builtins.baseNameOf path) [
                "node_modules"
                "dist"
              ]);
          };

          nodejs = pkgs.nodejs_26;
          npmDepsHash = "sha256-xIzlaqAVVI4rindEELYS4pv2FSJCESF4RfVQalgOeXY=";

          installPhase = ''
            runHook preInstall
            mkdir -p "$out"
            cp -r dist/. "$out/"
            runHook postInstall
          '';
        };

        nativeBuildInputs = with pkgs; [
          pkg-config
        ];

        buildInputs =
          with pkgs;
          [
            openssl
            stdenv.cc.cc.lib
          ]
          ++ lib.optionals isLinux ([
            gtk3
            cairo
            glib
            dbus
            gdk-pixbuf
            webkitgtk_4_1
            libsoup_3
            librsvg
            gsettings-desktop-schemas
          ]);

        runtimeLibraryPath = lib.makeLibraryPath buildInputs;

        source = lib.cleanSourceWith {
          src = ./.;
          filter =
            path: type:
            lib.cleanSourceFilter path type
            && !(builtins.elem (builtins.baseNameOf path) [
              "target"
              "node_modules"
              "dist"
              ".direnv"
            ]);
        };

        cli = naersk-lib.buildPackage {
          name = "airdroppe-cli";
          version = (builtins.fromTOML (builtins.readFile ./cli/Cargo.toml)).package.version;

          root = source;
          inherit nativeBuildInputs;
          buildInputs = [ pkgs.openssl ];

          cargoBuildOptions =
            options:
            options
            ++ [
              "--package"
              "airdroppe-cli"
              "--locked"
            ];
        };

        app = naersk-lib.buildPackage {
          name = "airdroppe";

          version = (builtins.fromTOML (builtins.readFile ./app/Cargo.toml)).package.version;

          root = source;

          inherit nativeBuildInputs buildInputs;

          cargoBuildOptions =
            options:
            options
            ++ [
              "--package"
              "airdroppe"
              "--locked"
            ];

          overrideMain = attrs: {
            nativeBuildInputs =
              attrs.nativeBuildInputs
              ++ lib.optionals isLinux [
                pkgs.wrapGAppsHook3
              ];

            postPatch = (attrs.postPatch or "") + ''
              mkdir -p ui/dist
              cp -r ${frontend}/. ui/dist/
            '';

            preFixup =
              (attrs.preFixup or "")
              + lib.optionalString isLinux ''
                gappsWrapperArgs+=(
                  --prefix LD_LIBRARY_PATH : "${runtimeLibraryPath}"
                  --prefix GIO_EXTRA_MODULES : "${pkgs.glib-networking}/lib/gio/modules"
                )
              '';
          };
        };
      in
      {
        packages.default = app;
        packages.airdroppe = app;
        packages.airdroppe-cli = cli;
        packages.frontend = frontend;

        devShells.default = pkgs.mkShell (
          {
            inherit nativeBuildInputs buildInputs;

            packages = with pkgs; [
              toolchain
              rust-analyzer
              cargo-tauri
              trunk
              clang
              llvmPackages.bintools

              nodejs_26
              typescript
              typescript-language-server
              prefetch-npm-deps

              git
              just

              file
              binutils
            ];

            CC_wasm32_unknown_unknown =
              "${pkgs.llvmPackages.clang-unwrapped}/bin/clang";
            AR_wasm32_unknown_unknown =
              "${pkgs.llvmPackages.llvm}/bin/llvm-ar";
            RUST_SRC_PATH = "${toolchain}/lib/rustlib/src/rust/library";
          }
          // lib.optionalAttrs isLinux {
            LD_LIBRARY_PATH = runtimeLibraryPath;
            GIO_EXTRA_MODULES = "${pkgs.glib-networking}/lib/gio/modules";
          }
        );
      }
    );
}
