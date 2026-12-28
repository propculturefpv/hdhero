{
  # nixpkgs inputs
  busybox,
  python3,
  stdenv,

  # defined by this project
  cargo-config,
  hdzero-goggle-src,
  rust,
}:
stdenv.mkDerivation {
  name = "hdzero-host-tests";
  src = hdzero-goggle-src;
  nativeBuildInputs = [
    python3
    rust
  ];
  dontConfigure = true;
  dontInstall = true;
  dontFixup = true;
  buildPhase = ''
    runHook preBuild
    export CARGO_HOME=$(mktemp -d)
    cp ${cargo-config} $CARGO_HOME/config.toml
    # Only the one name: its cp, tar and others would replace the normal ones.
    mkdir $TMPDIR/bin
    ln -s ${busybox}/bin/busybox $TMPDIR/bin/busybox
    export PATH=$PATH:$TMPDIR/bin
    bash test/run.sh
    touch $out
    runHook postBuild
  '';
}
