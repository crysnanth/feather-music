//! Feather sem navegador: tela nativa e reprodução pelo Spotify Soloist.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod announce;
mod api;
mod covers;
mod login;
#[cfg(windows)]
mod media;
mod setup;
mod soloist;
mod ui;
mod window;

// Login, biblioteca e estado são os mesmos arquivos do Feather atual.
#[path = "../../Feather/src/auth.rs"]
#[allow(dead_code)]
mod auth;
#[cfg(windows)]
#[path = "../../Feather/src/windows.rs"]
mod dialogs;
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
#[path = "../../Feather/src/update.rs"]
#[allow(dead_code)]
mod update;

#[cfg(windows)]
use dialogs::dialog;

slint::include_modules!();

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const DATA: (&str, &str) = ("Feather Music", "feather-nativo");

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

/// O desinstalador chama com --logout.
#[cfg(windows)]
fn logout() -> Result<()> {
    auth::forget(&keyring::Entry::new("Feather Music", auth::ID)?)?;
    for entry in [
        login::entry()?,
        auth::sdk_entry()?,
        auth::liked_entry()?,
        auth::control_entry()?,
    ] {
        auth::forget(&entry)?;
    }
    setup::forget();
    state::forget()
}

fn main() {
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--logout") {
        match logout() {
            Ok(()) => dialog("--info", "Logins locais removidos."),
            Err(e) => dialog("--error", &e.to_string()),
        };
        return;
    }
    let result = match lock() {
        Ok(Some(_lock)) => ui::run(),
        Ok(None) => Err("O Feather Music já está aberto. Confira as janelas abertas.".into()),
        Err(e) => Err(e),
    };
    if let Err(e) = result {
        dialog("--error", &e.to_string());
        std::process::exit(1);
    }
    #[cfg(windows)]
    update::install();
}
