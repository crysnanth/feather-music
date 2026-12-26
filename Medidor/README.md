# Medidor local para Spotify e Firefox

No Debian x86-64, execute `./medidor` no terminal. Para compilar com Rust e Cargo, entre na pasta que contém Cargo.toml e execute `cargo build --locked --release`. No Windows, rode `.\target\release\medidor.exe` no PowerShell. O Windows ainda não foi testado.

Abra apenas um aplicativo por rodada e aguarde um minuto antes de medir. No Firefox, feche as outras abas e janelas, pois todas entram na soma. Para comparar a reprodução, use a mesma faixa e o mesmo trecho nas duas rodadas. Inicie a música manualmente. O medidor não controla o áudio e não precisa de credenciais.

O programa tira dez amostras com pausas de um segundo e encerra. Se o resultado mostrar menos de 10/10, repita com o aplicativo já aberto. Compare a média PSS no Linux, que divide as páginas compartilhadas entre processos. A soma RSS pode contar a mesma memória mais de uma vez. O programa só mostra PSS se conseguir ler todos os processos. No Windows, mostra apenas a memória residente e a CPU. CPU de 100% corresponde a um núcleo lógico. O resultado exclui memória movida para swap.

Os processos são identificados pelo nome e pela relação entre processos pai e filho. Não há telemetria nem gravação das medições em disco.
