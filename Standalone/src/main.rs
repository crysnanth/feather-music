#![cfg_attr(windows, windows_subsystem = "windows")]

mod library;
mod local;
mod native;
mod oauth;
mod playback;
mod session;
#[path = "../../Feather/src/spotify.rs"]
mod spotify;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

slint::slint! {
    #[edition = "1.19"]
    export { FeatherWindow, Track } from "ui.slint";
}

fn main() -> Result<()> {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("--local")) {
        feather::start();
        return Ok(());
    }
    let window = FeatherWindow::new()?;
    let (session, _session_timer) = session::attach(&window);
    library::attach(&window, session.clone());
    let _audio_timer = local::attach(&window, session);
    window.run()?;
    Ok(())
}
