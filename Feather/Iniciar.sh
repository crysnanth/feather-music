#!/bin/sh
cd "$(dirname "$0")" || exit 1
./feather "$@"
printf '\nPressione Enter para fechar. '
read -r resposta
