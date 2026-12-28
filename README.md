# Feather Music

O player principal usa o **Spotify Web Playback SDK**. No Windows, abra `Feather/target/release/feather.exe` após compilar. Escolha uma faixa na busca, nas curtidas ou em uma playlist e clique em **Tocar a partir daqui**. Mantenha a janela aberta durante a reprodução.

O executável de [Standalone](Standalone/README.md) abre o mesmo player por padrão. Para usar o protótipo Slint com arquivos locais, passe `--local`.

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

As métricas do Linux e o indicador do GNOME são específicos do Debian.

## Testes no Windows x64

Além dos testes anteriores via Wine, validamos o Feather Music 0.14.0 (`24f6c12`) no Windows nativo com o Brave. A compilação de release foi concluída com Rust e Cargo 1.101.0 e MinGW-w64 (GCC 16.2.0), usando o alvo `x86_64-pc-windows-gnu`.

| Teste | Resultado |
| --- | --- |
| Feather em Rust | Os 7 testes padrão passaram. O teste opcional do Gerenciador de Credenciais também passou e removeu a entrada temporária. |
| Interface | Passaram os testes do Spotify Connect e a simulação do painel do GNOME em Node.js. |
| Medidor | O teste unitário de identificação de processos passou. |
| Autenticação e biblioteca | O Feather abriu no Brave, concluiu a autenticação do Spotify Connect e carregou as músicas curtidas. |
| Reprodução | Após a autorização de controle, o player iniciou uma faixa das curtidas. O contador avançou de 0:09 para 0:19 e o player confirmou a pausa em 0:22. |

A verificação da reprodução usou o estado e o contador do player. A saída de áudio não foi conferida diretamente. O teste automatizado `biblioteca_real`, que exige autorização salva, ficou de fora desta rodada.
