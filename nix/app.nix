{
  # nixpkgs inputs
  cmake,
  lib,
  mtdutils,
  rsync,
  stdenv,

  # defined by this project
  cargo-config,
  hdzero-goggle-src,
  rust,
  toolchain,

  # one of: goggle, goggle2, boxpro
  target,
}:
let
  inherit (lib)
    readFile
    toUpper
    ;
  # builtins.split gives [ text [ version ] text ].
  version = builtins.head (
    builtins.elemAt (builtins.split "PRODUCT_VERSION \"([^\"]*)\"" (
      readFile (hdzero-goggle-src + "/src/core/product.h")
    )) 1
  );
in
stdenv.mkDerivation {
  pname = "hdzero-${target}";
  version = version;
  src = hdzero-goggle-src;
  postPatch = ''
    substituteInPlace ./mkapp/mkapp_ota.sh \
      --replace-fail "APP_VERSION=\$(get_app_version)" "APP_VERSION=${version}"
    patchShebangs --build ./mkapp/mkapp_ota.sh
  '';
  dontConfigure = true;
  dontInstall = true;
  dontFixup = true;
  nativeBuildInputs = [
    cmake
    mtdutils
    rsync
    rust
  ];
  buildPhase = ''
    export CARGO_HOME=$(mktemp -d)
    cp ${cargo-config} $CARGO_HOME/config.toml
    mkdir build_${target}
    cmake . -DHDZ_${toUpper target}=ON -DCMAKE_BUILD_TYPE=Release -DCMAKE_TOOLCHAIN_FILE=${toolchain}/share/buildroot/toolchainfile.cmake -Bbuild_${target}
    cd build_${target}
    make all -j$NIX_BUILD_CORES
    mv out $out
  '';
}
