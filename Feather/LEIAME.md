# Feather Music 0.16 · Debian x86-64

Execute os comandos no diretório do programa. Se o ZIP perder as permissões, use `chmod +x feather Iniciar.sh`.

- `./feather` abre a biblioteca. Digite o número de uma playlist ou / seguido da busca. Enter fecha o menu. O comando sair apaga as credenciais locais.
- `./feather --connect` registra o dispositivo temporariamente e o desconecta ao receber a confirmação.
- `./feather --online` mantém o Spotify Connect disponível até você clicar em Desconectar. Mantenha o terminal e a aba abertos. O Feather só solicita reprodução após um clique em uma música.
- `./feather --medir PID` mede um processo Feather existente por três intervalos de dez segundos no Linux. Consulte os identificadores com `ps -C feather -o pid,etime,args`.
- `./feather --logout` apaga os logins locais. Feche sessões abertas antes.

No modo online, o Debian mostra métricas na aba e no terminal a cada sinal de presença (aproximadamente 30 segundos, sujeito às restrições do navegador). A memória PSS distribui páginas compartilhadas entre os processos. A CPU é calculada pela variação dos tempos de execução no intervalo. 100% representa um núcleo lógico. Quando processos mudam, a CPU parcial inclui apenas aqueles presentes nas duas amostras. A variação do Brave soma todas as abas e extensões e pode ser negativa. A primeira amostra começa antes de abrir a aba do Connect. O modo --medir começa na abertura do medidor.

As credenciais são opcionais e ficam no cofre do sistema. Nunca compartilhe tokens, códigos ou URLs de autenticação. A biblioteca e o Connect usam permissões separadas. Para compilar com Rust e Cargo, use `cargo build --release --locked`. O executável incluído é para Debian x86-64. Para Windows, consulte Windows.txt.

Na aba online, a faixa, a capa e o artista aparecem quando o SDK informa uma música ativa neste dispositivo. Pausar fica disponível durante a reprodução permitida. O volume afeta apenas o dispositivo Feather. O volume e a última música, com a posição e a fila, ficam em `~/.local/state/feather-music/estado.json` (no Windows, `%LOCALAPPDATA%\Feather Music\estado.json`) e voltam na próxima abertura, sem tocar até você clicar em Retomar. `--logout` apaga esse arquivo. Clicar em uma música toca a faixa nesta janela. O teste rápido --connect continua independente.

Na aba online, as playlists aparecem à esquerda e as músicas no centro assim que o Feather conecta. O Feather abre as curtidas, se o acesso já estiver salvo, ou a primeira playlist disponível. Digite na busca para ver sugestões e clique em uma para tocar, ou use Buscar para ver todos os resultados. A lista carrega mais músicas conforme você rola. Autorize a leitura quando solicitado. Para tocar, clique em uma música. A chave de acesso à biblioteca permanece no processo Rust.

## Janela dedicada no Debian

No menu de aplicativos, procure Feather Music. O atalho abre o Brave em modo aplicativo com o perfil padrão. O Brave precisa estar instalado. A autorização inicial continua no navegador e a opção de salvar o acesso aparece em uma caixa de diálogo do Zenity. Clique em Desconectar antes de fechar a janela. A proteção contra abertura duplicada se aplica somente ao modo --desktop.

O atalho instalado aponta para a pasta atual do projeto. Se mover a pasta, ajuste Exec e Icon em Feather.desktop e copie o arquivo para ~/.local/share/applications/feather-music.desktop. Para remover o atalho, exclua somente essa cópia. O modo --online continua disponível no terminal.

## Músicas curtidas e progresso

Clique em Músicas curtidas para permitir a leitura da biblioteca salva (user-library-read). Essa autorização é separada e opcional. A lista não altera suas curtidas. A duração aparece ao lado dos artistas quando disponível. Arraste a barra ou use as setas para mudar de trecho. Aleatório alterna a ordem de reprodução. Repetir alterna entre fila, faixa e desligado. Clique em Desempenho local para expandir as métricas.

Abra uma playlist ou Músicas curtidas e clique em uma música. Na primeira solicitação, aprove o controle de reprodução no Spotify e escolha se deseja salvar essa autorização. O Spotify pode interromper a reprodução em outro aparelho da mesma conta. Cada clique envia a faixa selecionada e as seguintes já carregadas na lista (até cem). Use Anterior, Pausar ou Retomar e Próxima. A seguir mostra as próximas faixas informadas pelo Spotify.

## Debian 13 e GNOME 48

Ao minimizar a janela dedicada com o botão – aparece um ícone de áudio na barra superior. Clique nele para restaurar a janela. O botão × encerra a sessão. O indicador complementa o dock. A extensão Feather Music está em painel/ e pode ser desativada pelo aplicativo Extensões. Após a instalação inicial, saia da sessão do GNOME e entre novamente para carregar o indicador no Wayland.

As teclas de reprodução, pausa, próxima e anterior usam a sessão de mídia do Brave enquanto o Feather tem uma faixa ativa. O sistema pode priorizar outra aba que esteja tocando áudio. Os atalhos globais do sistema não são alterados.

## Pacote Debian 13 (amd64)

Com o Brave instalado, abra o terminal na pasta do arquivo .deb e execute `sudo apt install ./feather-music_0.17.1-1_amd64.deb`. O comando instalado é `feather-music` no lugar de `./feather`. O menu abre o modo gráfico. Se já usava o atalho portátil, ele tem prioridade. Use o script Instalar.sh fornecido junto ao pacote para guardar uma cópia do atalho original após a instalação. Os logins continuam no cofre do usuário. A extensão do painel é opcional no GNOME 48 e pode ser ativada em Extensões após iniciar uma nova sessão.

Para remover o pacote use `sudo apt remove feather-music`. Isso preserva as credenciais. Para apagá-las, use `feather-music --logout` antes de desinstalar. Para restaurar o atalho portátil após a remoção, renomeie o arquivo feather-music.desktop.portatil na pasta de aplicativos do usuário para feather-music.desktop.
