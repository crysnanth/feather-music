use std::path::PathBuf;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn dialog(kind: &str, text: &str) -> bool {
    let style = match kind {
        "--question" => MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        "--error" => MB_OK | MB_ICONERROR,
        _ => MB_OK | MB_ICONINFORMATION,
    };
    let message: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "Feather Music".encode_utf16().chain([0]).collect();
    // Ambos os buffers UTF-16 terminam em zero e vivem até a caixa fechar.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            style | MB_SETFOREGROUND,
        ) == IDYES
    }
}
pub fn browser() -> Option<PathBuf> {
    for path in [
        r"BraveSoftware\Brave-Browser\Application\brave.exe",
        r"Microsoft\Edge\Application\msedge.exe",
        r"Google\Chrome\Application\chrome.exe",
    ] {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(dir) = std::env::var_os(var) {
                let exe = PathBuf::from(dir).join(path);
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    None
}
