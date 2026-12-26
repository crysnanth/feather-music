# Feather Music

Cliente pessoal em Rust para Debian 13 e Windows x64. Usa Spotify Connect e o Web Playback SDK em uma janela dedicada do navegador. Requer Spotify Premium e uma conta autorizada no aplicativo do Spotify.

## Instalação

Baixe os pacotes em [Releases](https://github.com/crysnanth/feather-music/releases). A edição Debian usa Brave. A edição portátil para Windows procura Brave, Edge ou Chrome. As credenciais são salvas no cofre do sistema quando você autoriza. Cada sistema exige seu próprio login.

- [Guia Debian](Feather/LEIAME.md)
- [Guia Windows](Feather/Windows.txt)
- [Medidor de recursos](Medidor/README.md)
- [Protótipo de atalhos locais](Atalhos.html)

## Desenvolvimento

Use Rust com suporte à edição 2024, Cargo e Node.js para os testes da interface. O Client ID do Spotify é o identificador público do aplicativo. O fluxo PKCE usa a URL de retorno `http://127.0.0.1:8888/callback`. Não adicione segredos nem tokens ao repositório.

```sh
cd Feather
cargo test --locked
node test-connect.cjs
node test-panel.cjs
cargo build --release --locked
```

No Debian, execute `./target/release/feather --desktop` ou gere o pacote com `./gerar-deb.sh`. O atalho portátil original contém caminhos locais. O gerador do pacote substitui esses caminhos pelos de instalação.

Para compilar para Windows pelo Linux, instale o compilador e o windres do MinGW-w64 x64 e execute na pasta Feather:

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --locked --target x86_64-pc-windows-gnu
```

A versão Windows passou em testes via Wine. Falta validar reprodução e autenticação no Windows nativo. As métricas do Linux e o indicador do GNOME são específicos do Debian.
