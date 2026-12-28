# Cargo settings that take the packages of rust/Cargo.lock from the nix store,
# because a nix build has no network.
{
  rustPlatform,
  writeText,
}:
writeText "cargo-config.toml" ''
  [source.crates-io]
  replace-with = "nix-store"

  [source.nix-store]
  directory = "${rustPlatform.importCargoLock { lockFile = ../rust/Cargo.lock; }}"
''
