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
# O Rust 1.101 com binutils anterior ao 2.44 gera um programa que fecha ao abrir no Windows
# (https://github.com/rust-lang/rust/issues/168322). O Wine não mostra a falha.
# Um executável de 64 bits não deve ter relocações HIGHLOW, de 32 bits.
relocacoes=$(x86_64-w64-mingw32-objdump -p "$exe")
case "$relocacoes" in
 *HIGHLOW*) echo "Relocações de 32 bits em $exe: ele não abriria no Windows. Use o Rust 1.100.1 ou binutils 2.44 ou mais novo." >&2; exit 1 ;;
esac
# O executável do Feather carrega o WebView2 por esta biblioteca da Microsoft, que fica ao lado dele.
dll=
if [ "$1" = Feather ]; then
 dll=$(find "$(dirname "$exe")/build" -path '*x64/WebView2Loader.dll' -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
 [ -n "$dll" ]
fi
out="$raiz/Instalar-$(echo "$nome" | tr ' ' -)-$version.exe"
makensis -V2 -WX -INPUTCHARSET UTF8 "-DEDICAO=$1" "-DNOME=$nome" "-DVERSAO=$version" \
 "-DEXE=$exe" ${dll:+"-DDLL=$dll"} "-DSAIDA=$out" "$raiz/instalador.nsi"
echo "$out"
