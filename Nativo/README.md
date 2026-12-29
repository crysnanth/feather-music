# Feather Nativo (protótipo)

Versão experimental do Feather Music sem WebView2. A tela é feita em Slint, desenhada pelo processador, e o som sai pelo [Spotify Soloist](https://developer.spotify.com/documentation/soloist), que roda como processo filho. Login, biblioteca e estado usam os mesmos arquivos de `Feather/src`.

Não tem instalador nem atualização automática e não faz parte dos releases.

## Usar no Windows

O Soloist não pode ser distribuído com o Feather. O protótipo o procura em `%LOCALAPPDATA%\FeatherTesteSoloist`, com a chave e o pareamento já salvos em `dados`. A variável `FEATHER_SOLOIST` indica outra pasta. A chave nunca deve entrar no repositório.

O volume inicial é 20% e, depois, o último usado.

## Compilar

    cargo build --release --target x86_64-pc-windows-gnu

## Ver a tela sem conta

    FEATHER_SOLOIST=testes/soloist-falso cargo run --features demo

Usa músicas inventadas e um Soloist falso, sem som.
