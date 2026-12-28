#!/bin/sh
# Compila o Feather para Windows x64 e gera o instalador. Requer mingw-w64 e nsis.
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version="\([0-9.]*\)"$/\1/p' Cargo.toml)
[ -n "$version" ]
target=x86_64-pc-windows-gnu
cargo build --release --locked --target "$target"
exe=$(realpath "${CARGO_TARGET_DIR:-target}/$target/release/feather.exe")
out="$(realpath ..)/Instalar-Feather-Music-$version.exe"
makensis -V2 -WX -INPUTCHARSET UTF8 "-DVERSAO=$version" "-DEXE=$exe" "-DSAIDA=$out" instalador.nsi
echo "$out"
