//! Protótipo do Feather sem navegador: tela nativa e reprodução pelo Spotify Soloist.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod api;
mod covers;
#[cfg(windows)]
mod media;
mod soloist;
mod ui;
mod window;

// Login, biblioteca e estado são os mesmos arquivos do Feather atual.
#[path = "../../Feather/src/auth.rs"]
#[allow(dead_code)]
mod auth;
#[path = "../../Feather/src/library.rs"]
#[allow(dead_code)]
mod library;
#[path = "../../Feather/src/playback.rs"]
#[allow(dead_code)]
mod playback;
#[path = "../../Feather/src/spotify.rs"]
mod spotify;
#[path = "../../Feather/src/state.rs"]
#[allow(dead_code)]
mod state;
#[cfg(windows)]
#[path = "../../Feather/src/tray.rs"]
mod tray;
#[cfg(windows)]
#[path = "../../Feather/src/windows.rs"]
mod dialogs;

#[cfg(windows)]
use dialogs::dialog;

slint::include_modules!();

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const DATA: (&str, &str) = ("Feather Nativo", "feather-nativo");

#[cfg(not(windows))]
fn dialog(_: &str, text: &str) -> bool {
    eprintln!("{text}");
    false
}
fn desktop() -> bool {
    true
}
fn ask(_: &str) -> Result<String> {
    Err("Sem terminal".into())
}

/// Impede duas cópias, que disputariam o mesmo Soloist.
fn lock() -> Result<Option<std::fs::File>> {
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(std::env::temp_dir().join("feather-nativo.lock"))?;
    Ok(file.try_lock().is_ok().then_some(file))
}

fn main() {
    let result = match lock() {
        Ok(Some(_lock)) => ui::run(),
        Ok(None) => Err("O protótipo do Feather já está aberto.".into()),
        Err(e) => Err(e),
    };
    if let Err(e) = result {
        dialog("--error", &e.to_string());
        std::process::exit(1);
    }
}
