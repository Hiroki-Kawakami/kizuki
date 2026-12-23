{ pkgs, mozcData }:

let
  inherit (pkgs) lib;
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  engine = pkgs.rustPlatform.buildRustPackage {
    pname = "kizuki-engine";
    inherit version;
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [ ../Cargo.toml ../Cargo.lock ../crates ];
    };
    cargoLock.lockFile = ../Cargo.lock;
  };

  dict = pkgs.runCommand "kizuki-dict-${version}" { } ''
    mkdir $out
    ${engine}/bin/kizuki dict build --mozc ${mozcData} $out/kizuki.dict
  '';

  app = pkgs.stdenvNoCC.mkDerivation {
    pname = "kizuki";
    inherit version;
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [ ../macos ../crates/ffi/include ];
    };

    # Uses the Xcode installed on the machine, which the sandbox hides.
    __noChroot = true;

    dontConfigure = true;
    # Fixup would strip the executable and break its signature.
    dontFixup = true;

    buildPhase = ''
      runHook preBuild
      export HOME=$TMPDIR
      /bin/bash macos/bundle.sh ${engine}/lib/libkizuki_ffi.a ${dict}/kizuki.dict Kizuki.app
      runHook postBuild
    '';

    installPhase = ''
      runHook preInstall
      mkdir -p "$out/Library/Input Methods"
      cp -R Kizuki.app "$out/Library/Input Methods/"
      runHook postInstall
    '';

    meta = {
      description = "Japanese IME";
      license = lib.licenses.mit;
      platforms = lib.platforms.darwin;
    };
  };
in
{
  mozc-data = mozcData;
  kizuki-dict = dict;
}
// lib.optionalAttrs pkgs.stdenv.hostPlatform.isDarwin {
  kizuki = app;
}
