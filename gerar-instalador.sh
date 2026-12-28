#!/bin/sh
# Compila uma edição para Windows x64 e gera o instalador. Requer mingw-w64 e nsis.
# Uso: ./gerar-instalador.sh Feather|Standalone
set -eu
cd "$(dirname "$0")"
case "${1:-}" in
 Feather) nome="Feather Music" bin=feather ;;
 Standalone) nome="Feather Standalone" bin=feather-standalone ;;
 *) echo "Uso: $0 Feather|Standalone" >&2; exit 1 ;;
esac
raiz=$(pwd)
cd "$1"
version=$(sed -n 's/^version *= *"\([0-9.]*\)"$/\1/p' Cargo.toml)
[ -n "$version" ]
target=x86_64-pc-windows-gnu
cargo build --release --locked --target "$target"
exe=$(realpath "${CARGO_TARGET_DIR:-target}/$target/release/$bin.exe")
out="$raiz/Instalar-$(echo "$nome" | tr ' ' -)-$version.exe"
makensis -V2 -WX -INPUTCHARSET UTF8 "-DEDICAO=$1" "-DNOME=$nome" "-DVERSAO=$version" \
 "-DEXE=$exe" "-DSAIDA=$out" "$raiz/instalador.nsi"
echo "$out"
