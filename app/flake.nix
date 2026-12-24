{
  description = "OSM distribution on Logos: the Basecamp app (host/registrar and consumer flows)";

  # The catalog release action publishes one module per workflow run: it cds
  # into `module_path` and builds `.#lgx-portable` from the flake it finds
  # there. So the app needs its own flake root to be published alongside the
  # SDK module, which is why this lives in `app/` rather than only in the
  # repository-root flake.

  inputs = {
    logos-module-builder.url = "github:logos-co/logos-module-builder";
    # Wallez core (optional dependency of osm_app; see app/metadata.json).
    # The input name must match the metadata name exactly: the builder
    # resolves the dependency contract from flakeInputs.<name>.
    e_wallet_core = {
      url = "github:evice-labs/e-wallet-core/v0.4.4";
      inputs.logos-module-builder.follows = "logos-module-builder";
    };
    nixpkgs.follows = "logos-module-builder/nixpkgs";
    # The SDK module this app depends on (see metadata.json "dependencies").
    # The default branch, which carries the v0.3 port. Pin this to a tag
    # before any release that has to stay reproducible.
    logos-osm.url = "github:aegonmyy/logos-osm";
    logos-osm.inputs.logos-module-builder.follows = "logos-module-builder";
    # WallezKit: drop-in QML wallet connector for Basecamp dApps. Pinned
    # to an exact revision (the v3.0.0 tag predates the capability API
    # the app configures); bundled into the app package below.
    wallez-kit = {
      url = "github:evice-labs/e-wallet-kit/12073b5ca6658218a6094aadc5011dd141b89196";
      flake = false;
    };
  };

  outputs = inputs@{ logos-module-builder, logos-osm, wallez-kit, ... }:
    let
      moduleOutputs = logos-module-builder.lib.mkLogosQmlModule {
        src = ./.;
        configFile = ./metadata.json;
        # `osm` is the name metadata.json declares; the builder resolves
        # the dependency's interface from this input.
        flakeInputs = inputs // { osm = logos-osm; };
      };
      nixpkgs = logos-module-builder.inputs.nixpkgs;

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
            cp ${./wallez-theme.qml} $out/lib/qml/WallezKit/Theme.qml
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

      packages = nixpkgs.lib.mapAttrs
        (system: basePkgs: withWallezKit system basePkgs)
        moduleOutputs.packages;
    in
    moduleOutputs // { inherit packages; };
}
