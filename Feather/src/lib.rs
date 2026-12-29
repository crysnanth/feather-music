mod auth;
mod library;
#[cfg(target_os = "linux")]
mod metrics;
mod playback;
mod server;
mod spotify;
mod state;
#[cfg(windows)]
mod tray;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod update;
#[cfg(windows)]
mod window;
#[cfg(windows)]
mod windows;

use auth::{ID, control_entry, forget, liked_entry, sdk_entry, session};
use library::tracks;
use serde_json::Value;
use server::connect;
use std::time::Duration;
#[cfg(windows)]
use windows::dialog;

// Pastas do estado local no Windows e nos demais sistemas. O protótipo nativo usa outras.
const DATA: (&str, &str) = ("Feather Music", "feather-music");

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn desktop() -> bool {
    cfg!(windows) || std::env::args().nth(1).as_deref() == Some("--desktop")
}
#[cfg(not(windows))]
fn dialog(kind: &str, text: &str) -> bool {
    std::process::Command::new("zenity")
        .args([kind, "--title=Feather Music", "--no-markup", "--text", text])
        .status()
        .is_ok_and(|s| s.success())
}

fn run() -> Result<()> {
    if desktop() {
        #[cfg(windows)]
        let folder = "LOCALAPPDATA";
        #[cfg(not(windows))]
        let folder = "XDG_RUNTIME_DIR";
        let path = std::path::PathBuf::from(
            std::env::var_os(folder).ok_or("Sessão gráfica indisponível")?,
        )
        .join("feather-music.lock");
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        if lock.try_lock().is_err() {
            dialog(
                "--info",
                "O Feather Music já está aberto. Confira as janelas abertas.",
            );
            return Ok(());
        }
        return launch();
    }
    launch()
}

fn launch() -> Result<()> {
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--medir") {
        let pid = std::env::args().nth(2).ok_or("Use --medir PID")?.parse()?;
        let mut monitor = metrics::Monitor::new(pid)?;
        for _ in 0..3 {
            std::thread::sleep(Duration::from_secs(10));
            println!("{}", monitor.report()?)
        }
        return Ok(());
    }
    let entry = keyring::Entry::new("Feather Music", ID)?;
    if std::env::args().nth(1).as_deref() == Some("--logout") {
        forget(&entry)?;
        forget(&sdk_entry()?)?;
        forget(&liked_entry()?)?;
        forget(&control_entry()?)?;
        state::forget()?;
        println!("Login local removido.");
        #[cfg(windows)]
        dialog("--info", "Logins locais removidos.");
        return Ok(());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    if std::env::args().nth(1).as_deref() == Some("--connect") {
        return connect(&agent, false);
    }
    if desktop() || std::env::args().nth(1).as_deref() == Some("--online") {
        #[cfg(windows)]
        update::start();
        return connect(&agent, true);
    }
    let (token, _, _) = session(&agent, &entry, "playlist-read-private")?;
    let mut ids = Vec::new();
    let mut offset = 0;
    loop {
        let page: Value = agent
            .get("https://api.spotify.com/v1/me/playlists")
            .query("limit", "50")
            .query("offset", offset.to_string())
            .header("Authorization", format!("Bearer {token}"))
            .call()?
            .body_mut()
            .read_json()?;
        let items = page["items"]
            .as_array()
            .ok_or("Resposta de playlists inesperada")?;
        if offset == 0 {
            println!("Minhas playlists no Spotify")
        }
        for item in items {
            if let (Some(name), Some(id)) = (item["name"].as_str(), item["id"].as_str())
                && id.len() == 22
                && id.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                ids.push(id.to_owned());
                println!(
                    "{}. {}  https://open.spotify.com/playlist/{id}",
                    ids.len(),
                    name.replace(char::is_control, " ")
                );
            }
        }
        offset += items.len();
        if items.is_empty() || page["next"].is_null() {
            break;
        }
    }
    loop {
        let input = ask(
            "Número da playlist, online para manter a conexão, conectar para teste rápido, /busca (ex. /jazz), Enter para fechar ou sair para apagar o login",
        )?;
        if input == "conectar" || input == "online" {
            if let Err(e) = connect(&agent, input == "online") {
                eprintln!("Diagnóstico: {e}")
            }
            continue;
        }
        if input == "sair" {
            forget(&entry)?;
            forget(&sdk_entry()?)?;
            forget(&liked_entry()?)?;
            forget(&control_entry()?)?;
            state::forget()?;
            println!("Login local removido.");
            break;
        }
        if input.is_empty() {
            break;
        }
        let (path, query) = if let Some(q) = input
            .strip_prefix('/')
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            ("search".to_string(), Some(q))
        } else if let Some(id) = input
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| ids.get(i))
        {
            (format!("playlists/{id}/items"), None)
        } else {
            println!("Opção inválida.");
            continue;
        };
        if let Err(e) = tracks(&agent, &token, &path, query) {
            match e.downcast_ref::<ureq::Error>() {
                Some(ureq::Error::StatusCode(401)) => {
                    return Err("Sessão expirada. Abra o Feather novamente.".into());
                }
                Some(ureq::Error::StatusCode(403 | 404)) => {
                    println!("Conteúdo indisponível para esta conta ou aplicativo.")
                }
                Some(ureq::Error::StatusCode(429)) => {
                    println!("Limite temporário de consultas. Aguarde antes de tentar novamente.")
                }
                _ => eprintln!("Falha na consulta: {e}"),
            }
        }
    }
    Ok(())
}

fn ask(prompt: &str) -> Result<String> {
    println!("{prompt}");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

pub fn start() {
    if let Err(e) = run() {
        eprintln!("Feather: {e}");
        if desktop() {
            dialog(
                "--error",
                &format!("Não foi possível manter a conexão. {e}"),
            );
        }
        #[cfg(windows)]
        update::install();
        std::process::exit(1)
    }
    #[cfg(windows)]
    update::install();
}
