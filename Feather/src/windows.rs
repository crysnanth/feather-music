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
