# Feather Music · Standalone

Por padrão, este executável inicia o player do projeto Feather com o Spotify Web Playback SDK em uma janela dedicada do navegador. A busca, as músicas curtidas e as playlists oferecem **Tocar a partir daqui** nas faixas disponíveis. Esse modo usa as credenciais do cliente original. O Spotify pode solicitar autorização separada para leitura e controle.

Use `--local` para abrir o protótipo nativo em Rust e Slint. As instruções de biblioteca e áudio local abaixo se referem exclusivamente a esse modo.

## Executar

Na pasta `Standalone`, com Rust estável e Cargo instalados, execute

```sh
cargo test --locked
cargo run --locked
cargo run --locked -- --local
```

No Windows, use o alvo `x86_64-pc-windows-gnu` com MinGW-w64. Para compilar a versão otimizada, use `cargo build --release --locked`. No Debian, instale também os cabeçalhos do ALSA (`libasound2-dev`) para a saída de áudio.

## Modo local com Slint

**Abrir arquivo** reproduz MP3, FLAC ou Ogg Vorbis estéreo a 44,1 kHz. O decodificador do Librespot alimenta o Rodio diretamente na janela Slint. O player exibe o tempo decorrido e permite pausar, retomar, parar e ajustar o volume do aplicativo. A faixa toca até o fim, sem o limite de 15 segundos do teste isolado. O volume inicial é 25%.

**Entrar e lembrar** solicita streaming e leitura da biblioteca, de playlists privadas e colaborativas pelo OAuth PKCE e guarda a credencial de renovação em **Feather Standalone** no cofre do sistema. Ao iniciar, o Feather tenta restaurar a conexão sem navegador e mantém a sessão do Librespot em memória. **Sair e esquecer** encerra a sessão e remove essa entrada local. O cliente original tem credenciais independentes. Se você entrou antes desta atualização e receber um erro de permissão, use **Sair e esquecer** e depois **Entrar e lembrar** uma vez para conceder a leitura.

Com a sessão ativa, MP3 e FLAC compatíveis usam o player nativo do Librespot. O índice temporário inclui apenas o arquivo escolhido, por link físico. Para MP3 sem metadados de até 32 MiB, o aplicativo pode criar uma cópia temporária com título, sem alterar o original. O índice é removido ao liberar o player. Sem sessão, para Ogg ou quando não é possível criar o índice, o aplicativo usa o decodificador do Librespot diretamente com Rodio.

## Biblioteca do Spotify

- **Curtidas** lista as músicas salvas.
- **Playlists** lista as playlists da conta. Use **Abrir** para consultar as faixas e **Voltar à lista** para retornar à mesma página. O Spotify pode limitar o acesso ao conteúdo de playlists de terceiros.
- Digite uma música ou artista e pressione Enter ou **Buscar**. **Anterior** e **Próxima** navegam em páginas de até 10 itens.

As consultas usam a Web API do Spotify diretamente no Rust, com renovação automática do acesso. A janela não abre navegador durante as consultas. O Feather não altera a biblioteca nem reproduz o catálogo do Spotify. Arquivos locais funcionam sem conta.

## Fila e reprodução

**Fila daqui** seleciona a faixa inicial e inclui as próximas curtidas da página na ordem exibida. A fila existe em memória e é limpa ao carregar uma nova página com sucesso. Ações sobre músicas locais, restritas ou sem identificador válido ficam desabilitadas.

O módulo Rust `playback` mantém a fila. A janela Slint recebe os metadados e indica a seleção. A fila fornece IDs do Spotify, que não são URLs de áudio. Selecionar uma faixa não inicia streaming.

### Teste isolado da saída de áudio

Na pasta `Standalone`, execute `cargo run --locked --manifest-path probes/audio/Cargo.toml`. O teste usa o backend Rodio do `librespot-playback` 0.8.0. Ele abre a saída padrão, envia dois blocos de silêncio estéreo de 250 ms a 44,1 kHz e aguarda o fim de cada bloco. O terminal mostra uma linha por ciclo concluído. Nenhum som audível é esperado.

O teste não cria sessão no Spotify, não consulta o cofre e não verifica a reprodução do catálogo. Os [mantenedores do Librespot](https://github.com/librespot-org/librespot#readme) relatam falhas de reprodução em algumas contas Premium.

Para testar os controles do player integrado, defina `FEATHER_TEST_AUDIO` com o caminho de um arquivo compatível de pelo menos cinco segundos. Execute `cargo test --locked local_transport -- --ignored` com uma saída de áudio disponível. O teste usa volume zero no aplicativo.

### Reprodução de um arquivo local

Na pasta `Standalone`, execute

```powershell
cargo run --locked --offline --manifest-path probes/audio/Cargo.toml --bin local -- "C:\Música\faixa.mp3"
```

O teste lê até 15 segundos de MP3, FLAC ou Ogg Vorbis estéreo a 44,1 kHz pelo decodificador do Librespot e envia o áudio ao Rodio. Ele aplica ganho de 25% ao sinal sem alterar o volume do Windows. A duração e o pico exibidos no terminal medem o sinal enviado, não o som nos alto-falantes. Nenhum login é necessário.

### Teste opcional de autenticação

Em `Standalone`, execute `cargo run --locked --manifest-path probes/audio/Cargo.toml --bin login`. Esse teste separado abre o Spotify no navegador padrão para autorizar o escopo `streaming` via OAuth PKCE e aguarda o retorno em `127.0.0.1:8888/callback` por até cinco minutos. Ele verifica a conexão do Librespot e encerra a sessão sem persistir credenciais. A autorização do aplicativo no Spotify pode permanecer ativa. O teste não solicita faixas nem valida o streaming.

O player de arquivos locais funciona no próprio processo. A fila de curtidas do Spotify é independente desse player.
