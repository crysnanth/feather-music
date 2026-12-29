#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ "$(id -u)" = 0 ]; then
 echo 'Execute sem sudo. Apenas o APT pedirá a senha.' >&2
 exit 1
fi
sudo apt install ./feather-music_0.17.2-1_amd64.deb
test -x /usr/bin/feather-music
dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
old="$dir/feather-music.desktop"
if [ -f "$old" ]; then
 if cmp -s "$old" Feather/Feather.desktop && [ ! -e "$old.portatil" ]; then
  mv -n "$old" "$old.portatil"
  update-desktop-database "$dir"
 else
  echo 'Atalho local preservado. Para usar o pacote, execute feather-music --desktop.'
 fi
fi
