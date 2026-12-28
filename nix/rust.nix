# The official Rust release, the same version as rust/rust-toolchain.toml. The one
# in nixpkgs is another version, and has no standard library for the goggles.
# For a new version, take the hashes from https://static.rust-lang.org/dist/<name>.tar.xz.sha256
{
  autoPatchelfHook,
  fetchurl,
  lib,
  stdenv,
  zlib,
}:
let
  version = (lib.importTOML ../rust/rust-toolchain.toml).toolchain.channel;
  component = name: sha256: fetchurl {
    url = "https://static.rust-lang.org/dist/${name}.tar.xz";
    inherit sha256;
  };
in
stdenv.mkDerivation {
  pname = "hdzero-rust";
  inherit version;
  srcs = [
    (component "rustc-${version}-x86_64-unknown-linux-gnu" "e8e8f0a79da23a7526aea34f2da59e96ea8f51e4ef5e5a3831f71f41e63a495e")
    (component "cargo-${version}-x86_64-unknown-linux-gnu" "f0a81f7ea2e3238e85fadb3b9f5bc03111ed368697a04dd350567f6ed836d638")
    (component "rust-std-${version}-x86_64-unknown-linux-gnu" "27c6ff8ce7d6a968dc98c74e0c214a92a1e7b61d7c2b027189040bc649a4bdc1")
    (component "rust-std-${version}-armv7-unknown-linux-musleabihf" "98c1d4a30cbb764d30b1448b91eb2238d66cbecf2574a5674af749212f8972f9")
  ];
  sourceRoot = ".";
  nativeBuildInputs = [ autoPatchelfHook ];
  buildInputs = [
    stdenv.cc.cc.lib
    zlib
  ];
  dontConfigure = true;
  dontBuild = true;
  # Stripping would damage the Rust libraries.
  dontStrip = true;
  installPhase = ''
    runHook preInstall
    for part in */; do
      patchShebangs "$part/install.sh"
      "$part/install.sh" --prefix=$out --disable-ldconfig
    done
    runHook postInstall
  '';
}
