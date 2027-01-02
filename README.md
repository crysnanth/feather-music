# Feather Music

Escolha o player de acordo com a origem das músicas. Os dois projetos são compilados separadamente.

| Edição | Para ouvir | Requisitos de uso | Executável no Windows |
| --- | --- | --- | --- |
| Feather Music ([Windows](Nativo/README.md) e [Debian](Feather/)) | Spotify, incluindo busca, playlists e curtidas | Spotify Premium, conta autorizada, internet e Spotify Soloist (Windows) ou Brave (Debian) | `feather-nativo.exe` |
| [Feather Standalone](Standalone/README.md) | Arquivos locais MP3, FLAC, Ogg Vorbis e WAV | Arquivos de áudio e uma saída de som. Funciona offline, sem conta e sem navegador | `feather-standalone.exe` |

## Feather Music para Spotify

No Windows, a tela é nativa e as músicas tocam pelo [Spotify Soloist](https://developer.spotify.com/documentation/soloist), o player oficial sem tela, sem navegador embutido. No Debian, o aplicativo usa o Web Playback SDK oficial em uma janela do Brave. Consulte os pacotes disponíveis em [Releases](https://github.com/crysnanth/feather-music/releases).

1. Abra o Feather e autorize sua conta no site do Spotify. No Windows, uma só permissão vale para as playlists, as curtidas e o controle, e o login fica salvo no cofre do sistema. No Debian, as permissões são separadas e você escolhe se quer salvar cada uma.
2. As playlists aparecem à esquerda e as músicas no centro, sem precisar clicar em nada. No Windows, o programa abre na última playlist tocada, mesmo que você tenha fechado vendo outra. Escolha outra playlist, abra **Músicas curtidas** ou busque uma música. No Windows, pesquise uma playlist pelo nome no campo acima da lista e fixe as preferidas no topo com o alfinete que aparece ao passar o mouse. Depois das fixadas vêm as mais ouvidas no Feather: cada música tocada por 30 segundos conta para a playlist de onde saiu. O botão ao lado do volume troca a janela por uma miniatura do player, que fica por cima das outras. Passe o mouse sobre ela para ver o alfinete, que desliga isso, e os botões de voltar à janela completa e de fechar. O Feather abre no modo e no lugar da tela em que foi fechado.
3. Clique em uma música para tocar. A fila inclui as faixas seguintes já carregadas na lista, até cem. A reprodução pode ser transferida de outro dispositivo. Mantenha a janela aberta.

Consulte os guias de [Windows](Feather/Windows.txt) e [Debian](Feather/LEIAME.md).

## Feather Standalone para músicas locais

Abra **Abrir arquivos** e escolha uma ou mais músicas. A reprodução começa na primeira faixa e segue a ordem da fila. Clique em uma faixa para mudar de música. Não é preciso passar `--local`.

Veja o [guia do Standalone](Standalone/README.md) para compilar e abrir arquivos pela linha de comando.

## Compilar a partir do código

Use Rust estável com suporte à edição 2024 e Cargo. A partir da raiz do repositório, execute o comando da edição desejada.

```sh
cargo build --release --locked --manifest-path Feather/Cargo.toml
cargo build --release --locked --manifest-path Nativo/Cargo.toml
cargo build --release --locked --manifest-path Standalone/Cargo.toml
```

Cada executável fica em `target/release/` dentro da pasta do respectivo projeto. No Windows com MinGW-w64, os builds usam `x86_64-w64-mingw32-windres` para incorporar o ícone.

### Instaladores do Windows

No Linux, instale o MinGW-w64 e o NSIS e gere o instalador de cada edição a partir da raiz do repositório.

```sh
sudo apt install gcc-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
./gerar-instalador.sh Feather
./gerar-instalador.sh Standalone
```

Os arquivos `Instalar-Feather-Music-<versão>.exe` e `Instalar-Feather-Standalone-<versão>.exe` ficam na raiz. Cada um instala para o usuário atual em `%LOCALAPPDATA%\Programs`, sem pedir administrador, cria o atalho no Menu Iniciar, oferece o da área de trabalho e registra o desinstalador. As duas edições podem ficar instaladas ao mesmo tempo.

### Publicar uma versão

Aumente `version` em `Nativo/Cargo.toml` e atualize o `Cargo.lock`. Quando a mudança chega ao `main`, o GitHub Actions gera os dois instaladores, abre cada programa em um Windows de verdade e, se nenhum fechar sozinho, publica o release `windows-<versão>` com o texto de `texto-do-release.md`. O Feather Music instalado procura versões novas a cada hora, baixa quando a pessoa clica no ícone ao lado da versão, confere o SHA-256 informado pelo GitHub e se atualiza ao reiniciar ou fechar. O Standalone não se atualiza sozinho.

## Desenvolvimento do cliente Spotify

Use Node.js para os testes da interface. O Client ID do Spotify é o identificador público do aplicativo. O fluxo PKCE usa a URL de retorno `http://127.0.0.1:8888/callback`. Não adicione segredos nem tokens ao repositório.

```sh
cd Feather
cargo test --locked
node test-connect.cjs
node test-panel.cjs
cargo build --release --locked
```

No Debian, execute `./target/release/feather --desktop` ou gere o pacote com `./gerar-deb.sh`. O atalho portátil original contém caminhos locais. O gerador do pacote substitui esses caminhos pelos de instalação.

A versão do Windows fica em [Nativo](Nativo/README.md) e reaproveita o login, a biblioteca, o estado, a bandeja e a atualização de `Feather/src`.

As métricas do Linux e o indicador do GNOME são específicos do Debian. Consulte também o [medidor de recursos](Medidor/README.md) e o [protótipo de atalhos locais](Atalhos.html).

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
