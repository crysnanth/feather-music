#![cfg_attr(windows, windows_subsystem = "windows")]

mod local;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

slint::slint! {
    #[edition = "1.19"]
    export { FeatherWindow } from "ui.slint";
}

fn main() -> Result<()> {
    let window = FeatherWindow::new()?;
    let files = std::env::args_os()
        .skip(1)
        .filter(|a| a != "--local")
        .map(std::path::PathBuf::from)
        .collect();
    let _audio_timer = local::attach(&window, files);
    window.run()?;
    Ok(())
}
