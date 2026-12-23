{
  description = "kizuki development environment";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-26.05";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        mozcData = import ./nix/mozc-data.nix { inherit pkgs; };
      in {
        packages = import ./nix/packages.nix { inherit pkgs mozcData; };

        devShells.default = pkgs.mkShell {
          packages = [
            pkgs.cargo
            pkgs.rustc
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
          ];
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          KIZUKI_MOZC_DIR = "${mozcData}";
        };
      }
    ) // {
      darwinModules.default = import ./nix/darwin-module.nix self;
    };
}
