# Feather Music para Windows

A tela é feita em Slint, desenhada pelo processador, sem navegador. O som sai pelo [Spotify Soloist](https://developer.spotify.com/documentation/soloist), que roda como processo filho e é controlado por WebSocket local. Biblioteca, estado, bandeja, atualização e a base do login usam os mesmos arquivos de `Feather/src`.

## Login

Na primeira abertura, a pessoa vai ao navegador duas vezes: para criar a chave do Soloist e para dar uma só permissão ao Feather, que vale para as playlists, as curtidas e o controle. O login é salvo no Gerenciador de Credenciais sem perguntar. Os logins separados das versões até a 0.24 continuam valendo; se faltar algum, o Feather pede a permissão única.

## Soloist

O Soloist não pode ser distribuído com o Feather. Na primeira conexão, o programa o baixa do Spotify, confere a assinatura digital da Spotify AB, guarda a chave criada pela pessoa e se anuncia na rede para o celular conectar. Tudo fica em `%LOCALAPPDATA%\Feather Music\Soloist`. Se existir `%LOCALAPPDATA%\FeatherTesteSoloist`, ela é usada no lugar. A variável `FEATHER_SOLOIST` indica outra pasta. A chave nunca deve entrar no repositório.

Quando a versão do Soloist vence, a tela oferece o download da nova.

## Compilar para Windows

    cargo build --release --locked --target x86_64-pc-windows-gnu

O instalador é gerado com `../gerar-instalador.sh Feather`.

## Ver a tela sem conta

    FEATHER_SOLOIST=testes/soloist-falso cargo run --features demo

Usa músicas inventadas e um Soloist falso, sem som. Qualquer chave serve. O aviso de versão nova também é inventado: o primeiro download falha e o segundo termina. `FALSO_ESPERA=5` simula a espera pelo celular.
