{
  description = "OpenStreetMap distribution on Logos — Geofabrik hosting, Logos Storage mirrors, LEZ region registry, and a Basecamp app";

  inputs = {
    logos-module-builder = {
      url = "github:logos-co/logos-module-builder";
      # Override the builder's bundler with our fork: it adds ktmw32 to
      # the Windows system-DLL allowlist (RocksDB's KTM import) on top of
      # upstream main, which already allowlists winscard/bcryptprimitives
      # — our pinned lock predated those. Remove once upstream merges
      # ktmw32.
      inputs.nix-bundle-lgx.url = "github:aegonmyy/nix-bundle-lgx/main";
    };
    # Wallez core (optional dependency of osm_app; see app/metadata.json).
    # The input name must match the metadata name exactly: the builder
    # resolves the dependency contract from flakeInputs.<name>.
    e_wallet_core = {
      url = "github:evice-labs/e-wallet-core/v0.4.4";
      inputs.logos-module-builder.follows = "logos-module-builder";
    };
    nixpkgs.follows = "logos-module-builder/nixpkgs";
    # WallezKit: drop-in QML wallet connector for Basecamp dApps. Pinned
    # to an exact revision (the v3.0.0 tag predates the capability API
    # the app configures); bundled into the app package below.
    wallez-kit = {
      url = "github:evice-labs/e-wallet-kit/12073b5ca6658218a6094aadc5011dd141b89196";
      flake = false;
    };
  };

  outputs = inputs@{ self, nixpkgs, logos-module-builder, wallez-kit, ... }:
    let
      # Match the module-builder's own system set (lib/common.nix `systems`),
      # which adds "x86_64-windows" when logos-nix is available. The builder
      # bakes its pinned logos-nix into `lib`, so mkLogosModule already
      # produces a packages.x86_64-windows attribute (a mingw cross build
      # realised on a Linux runner) — we just have to forward it here. This
      # lets the catalog release action's windows-x86_64 leg find
      # .#packages.x86_64-windows.lgx-portable.
      supportedSystems = [ "aarch64-darwin" "x86_64-darwin" "aarch64-linux" "x86_64-linux" "x86_64-windows" ];

      # The OSM core module. Its Rust core (liblogos_osm.so on Linux,
      # .dylib on macOS, .dll on Windows) is loaded at runtime via dlopen.
      # They are pre-built and committed under module/vendor/<system>/
      # (x86_64-linux and aarch64-linux via the build-linux-cdylib
      # workflow, aarch64-darwin via build-darwin-cdylib, Windows via
      # scripts/build-windows-cdylib.sh).
      # Packaging does not compile the core, so a stale vendored binary
      # ships silently: scripts/check-vendored-core.sh (CI:
      # vendored-core-check) fails when a shipped core is missing or
      # predates the SDK source. The external_libraries + vendor_path
      # mechanism stages
      # the right one per platform, and metadata `include` lists all three
      # spellings so the builder copies whichever it finds.
      osmModule = logos-module-builder.lib.mkLogosModule {
        src = ./module;
        configFile = ./module/metadata.json;
        flakeInputs = inputs;
        # Windows: bundle the Rust core next to the plugin so its $ORIGIN
        # RPATH resolves it with no env vars. The dll is cross-built by
        # scripts/build-windows-cdylib.sh and committed under
        # module/vendor/x86_64-windows/.
        postInstall = ''
          if ls "$out"/lib/*.dll >/dev/null 2>&1 && [ -f "${toString ./module}/vendor/x86_64-windows/logos_osm.dll" ]; then
            cp -L "${toString ./module}/vendor/x86_64-windows/logos_osm.dll" "$out"/lib/
            echo "vendored windows core (logos_osm.dll)"
          fi
        '';
      };

      # The Basecamp app (QML): host/registrar and consumer flows. Talks to
      # the OSM module over RemoteObjects.
      osmAppModule = logos-module-builder.lib.mkLogosQmlModule {
        src = ./app;
        configFile = ./app/metadata.json;
        flakeInputs = inputs // { osm = osmModule; };
      };

      # The minimal embedding example: a Basecamp module that depends only on
      # the SDK module and uses the consumer subset of its API to resolve a
      # region to the CID the registry records for it. This is the shape the
      # prize asks other modules to copy.
      osmConsumerModule = logos-module-builder.lib.mkLogosQmlModule {
        src = ./examples/consumer-app;
        configFile = ./examples/consumer-app/metadata.json;
        flakeInputs = inputs // { osm = osmModule; };
      };

      # Bundle WallezKit into the app package QML tree so Main.qml can
      # import "WallezKit" at runtime inside Basecamp.
      withWallezKit = system: basePkgs:
        let
          buildSystem = if system == "x86_64-windows" then "x86_64-linux" else system;
          pkgs = nixpkgs.legacyPackages.${buildSystem};
          nix-bundle-lgx = logos-module-builder.inputs.nix-bundle-lgx;
          nix-bundle-logos-module-install =
            logos-module-builder.inputs.nix-bundle-logos-module-install;
          wrapped = (pkgs.runCommand "osm_app-module" {} ''
            cp -a ${basePkgs.default} $out
            chmod -R u+w $out
            rm -rf $out/lib/qml/WallezKit
            mkdir -p $out/lib/qml/WallezKit
            cp -r ${wallez-kit}/. $out/lib/qml/WallezKit/
            chmod -R u+w $out/lib/qml/WallezKit
            # Theme the kit modal to the app palette; the kit has
            # no theme injection point, so overwrite its Theme.qml.
            cp ${./app/wallez-theme.qml} $out/lib/qml/WallezKit/Theme.qml
            # Modal primary button text is theme.textPrimary (off-white
            # for headings); on the yellow accent it must be canvas-dark.
            sed -i '/return "Connect Wallet";/,/font.family/ s/color: theme.textPrimary/color: "#152521"/' $out/lib/qml/WallezKit/ConnectModal.qml
          '') // {
            inherit (basePkgs.default) src version;
          };
        in
        basePkgs // {
          default = wrapped;
          lgx = nix-bundle-lgx.bundlers.${system}.default wrapped;
          lgx-portable = nix-bundle-lgx.bundlers.${system}.portable wrapped;
          install = nix-bundle-logos-module-install.bundlers.${system}.dev wrapped;
          install-portable =
            nix-bundle-logos-module-install.bundlers.${system}.portable wrapped;
        };

      packagesFor = system:
        let
          osmPkgs = osmModule.packages.${system} or {};
          appPkgs = withWallezKit system (osmAppModule.packages.${system} or {});
          consumerPkgs = osmConsumerModule.packages.${system} or {};
          prefix = tag: set:
            nixpkgs.lib.mapAttrs' (k: v: nixpkgs.lib.nameValuePair "${tag}-${k}" v) set;
        in
          osmPkgs
          // prefix "osm" osmPkgs
          // prefix "osm-app" appPkgs
          // prefix "osm-consumer" consumerPkgs;
    in {
      packages = nixpkgs.lib.genAttrs supportedSystems packagesFor;
    };
}
