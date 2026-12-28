# Feather Standalone

Player local para Windows e Linux, escrito em Rust com interface Slint e áudio Rodio. Reproduz arquivos do computador sem login, navegador ou acesso à internet. Para o catálogo do Spotify, use o [Feather Music](../README.md#feather-music-para-spotify).

## Instalar no Windows

Abra `Instalar-Feather-Standalone-<versão>.exe` e clique em **Concluir**. Depois, use o atalho da área de trabalho ou procure **Feather Standalone** no Menu Iniciar. Para gerar o instalador, veja [Instaladores do Windows](../README.md#instaladores-do-windows).

## Uso

1. Abra o aplicativo e clique em **Abrir arquivos**. Escolha um ou vários arquivos MP3, FLAC, Ogg Vorbis ou WAV.
2. A primeira faixa começa a tocar com volume inicial de 25%. Clique em um nome na fila para mudar de faixa. Ao fim da música, o player avança para o próximo arquivo.
3. Use **Pausar**, **Retomar** ou **Parar**. Depois de parar, **Tocar** recomeça a faixa. O controle de volume afeta apenas o aplicativo.

Uma nova seleção substitui a fila. Cancelar a seleção mantém a música atual. A fila fica na memória até o fechamento. Se um arquivo estiver indisponível ou não puder ser decodificado, escolha outra faixa.

## Compilação

Use Rust estável com suporte à edição 2024. No Debian, instale também os pacotes de desenvolvimento do ALSA e as ferramentas de compilação.

```sh
sudo apt install build-essential pkg-config libasound2-dev
```

Execute estes comandos na pasta `Standalone`. A primeira compilação precisa de acesso às dependências do Cargo. Mantenha a pasta `Feather` ao lado de `Standalone` durante a compilação para incluir o ícone compartilhado.

```sh
cargo test --locked
cargo build --release --locked
```

No Windows, abra `target\release\feather-standalone.exe`. Também é possível informar os arquivos na ordem desejada pelo PowerShell.

```powershell
.\target\release\feather-standalone.exe "C:\Música\Faixa 1.mp3" "C:\Música\Faixa 2.flac"
```

No Linux, execute `./target/release/feather-standalone`. A opção antiga `--local` continua aceita e é opcional.

## Teste de áudio

Com uma saída de áudio disponível, defina `FEATHER_TEST_AUDIO` com o caminho de uma música de pelo menos cinco segundos. O teste verifica a decodificação, a pausa, a retomada e a parada com o volume do player em zero.

```powershell
$env:FEATHER_TEST_AUDIO = "C:\Música\Faixa 1.mp3"
cargo test --locked local_transport -- --ignored
```

## Histórico do protótipo

O commit `4b33528` preserva a versão experimental que combinava a biblioteca do Spotify e o player local. O aplicativo atual não consulta nem remove a credencial antiga **Feather Standalone**. Caso não use mais o protótipo, essa entrada pode ser removida pelo gerenciador de credenciais do sistema.

Os [testes experimentais de áudio e autenticação](probes/audio/) têm um manifesto Cargo separado. Eles não fazem parte do executável local. O teste `login` abre o site do Spotify somente quando executado explicitamente.
