//! Identificador da janela, usado pelo ícone da bandeja.
use std::sync::atomic::{AtomicIsize, Ordering};

static HANDLE: AtomicIsize = AtomicIsize::new(0);

#[cfg_attr(not(windows), allow(dead_code))]
pub fn handle() -> isize {
    HANDLE.load(Ordering::Acquire)
}

pub fn remember(window: &slint::Window) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = window.window_handle().window_handle()
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            HANDLE.store(handle.hwnd.get(), Ordering::Release);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, &HANDLE);
}
