#!/bin/sh
set -eu
cd "$(dirname "$0")"
[ "$(dpkg --print-architecture)" = amd64 ] || exit 1
version=$(sed -n 's/^version="\([0-9.]*\)"$/\1/p' Cargo.toml)
[ -n "$version" ]
cargo build --release --locked
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
share="$root/usr/share"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/feather" "$root/usr/bin/feather-music"
install -Dm644 feather.svg "$share/icons/hicolor/scalable/apps/feather-music.svg"
desktop="$share/applications/feather-music.desktop"
install -Dm644 Feather.desktop "$desktop"
sed -i 's|^Exec=.*|Exec=/usr/bin/feather-music --desktop|;s|^Icon=.*|Icon=feather-music|' "$desktop"
desktop-file-validate "$desktop"
install -Dm644 LEIAME.md "$share/doc/feather-music/LEIAME.md"
for file in painel/extension.js painel/metadata.json; do
 install -Dm644 "$file" "$share/gnome-shell/extensions/feather-panel@feather-music.local/${file##*/}"
done
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<META
Package: feather-music
Version: $version-1
Architecture: amd64
Maintainer: Feather Music <feather@localhost.localdomain>
Depends: libc6 (>= 2.41), libgcc-s1, brave-browser, zenity, xdg-utils
Recommends: gnome-keyring
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Description: Feather Music para Debian 13
 Biblioteca pessoal e controles do Spotify Connect em janela do Brave.
META
dpkg-deb --root-owner-group --build "$root" "../feather-music_${version}-1_amd64.deb"
