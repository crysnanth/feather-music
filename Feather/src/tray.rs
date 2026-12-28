//! Ícone na área de notificação do Windows, visível enquanto o Feather está aberto.
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

/// Título que connect.html define na sessão online. A janela dedicada mostra só esse texto.
const PAGE_TITLE: &str = "Feather Music · Spotify Connect";
const EVENT: u32 = WM_APP + 1;
const OPEN: usize = 1;
const QUIT: usize = 2;
// O Explorer envia esta mensagem ao reiniciar, quando os ícones precisam ser recriados.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub struct Tray {
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// Devolve None se o Windows recusar a janela oculta que recebe os cliques.
    pub fn new() -> Option<Self> {
        let (sender, receiver) = mpsc::channel();
        let thread = std::thread::spawn(move || unsafe { run(sender) });
        let window = receiver.recv().ok()?;
        Some(Self {
            window,
            thread: Some(thread),
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // A janela remove o ícone ao ser destruída. Sem isso, ele ficaria visível após a saída.
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

unsafe fn run(sender: mpsc::Sender<isize>) {
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = w!("FeatherTray");
        let definition = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class,
            ..std::mem::zeroed()
        };
        RegisterClassW(&definition);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        // Janela comum e invisível: as exclusivas de mensagens não recebem TaskbarCreated.
        let window = CreateWindowExW(
            0,
            class,
            w!("Feather"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if window.is_null() {
            return;
        }
        notify(window, NIM_ADD);
        let _ = sender.send(window as isize);
        let mut message = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

unsafe fn notify(window: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = EVENT;
        // LR_SHARED deixa o sistema cuidar da liberação do ícone, que é o recurso 1 do executável.
        data.hIcon = LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        for (target, unit) in data.szTip.iter_mut().zip("Feather Music".encode_utf16()) {
            *target = unit;
        }
        Shell_NotifyIconW(action, &data) != 0
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match message {
            EVENT => {
                match lparam as u32 {
                    WM_LBUTTONUP => open(),
                    WM_RBUTTONUP => menu(window),
                    _ => (),
                }
                0
            }
            WM_COMMAND => {
                match wparam & 0xffff {
                    OPEN => open(),
                    QUIT => quit(window),
                    _ => (),
                }
                0
            }
            WM_DESTROY => {
                notify(window, NIM_DELETE);
                PostQuitMessage(0);
                0
            }
            _ if message != 0 && message == TASKBAR_CREATED.load(Ordering::Relaxed) => {
                notify(window, NIM_ADD);
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

unsafe fn menu(window: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, OPEN, w!("Abrir Feather Music"));
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, QUIT, w!("Sair"));
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Sem o primeiro plano, o menu não fecha ao clicar fora dele.
        SetForegroundWindow(window);
        TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            window,
            std::ptr::null(),
        );
        DestroyMenu(menu);
    }
}

unsafe fn open() {
    unsafe {
        let page = page_window();
        if !page.is_null() {
            if IsIconic(page) != 0 {
                ShowWindow(page, SW_RESTORE);
            }
            SetForegroundWindow(page);
        }
    }
}

unsafe fn quit(window: HWND) {
    unsafe {
        let page = page_window();
        if page.is_null() {
            // Sem a página para encerrar a sessão, sai direto.
            notify(window, NIM_DELETE);
            std::process::exit(0);
        }
        // Equivale ao × da janela: a página desconecta o player e avisa o Feather.
        PostMessageW(page, WM_CLOSE, 0, 0);
    }
}

unsafe fn page_window() -> HWND {
    unsafe extern "system" fn check(window: HWND, found: LPARAM) -> i32 {
        unsafe {
            let mut title = [0u16; 128];
            let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            if IsWindowVisible(window) != 0
                && String::from_utf16_lossy(&title[..length.max(0) as usize]) == PAGE_TITLE
            {
                *(found as *mut HWND) = window;
                return 0;
            }
            1
        }
    }
    let mut found: HWND = std::ptr::null_mut();
    unsafe { EnumWindows(Some(check), &raw mut found as LPARAM) };
    found
}

#[test]
fn page_title_matches() {
    assert!(include_str!("connect.html").contains(&format!("document.title='{PAGE_TITLE}'")));
}

#[test]
#[ignore = "requer a área de notificação do Windows"]
fn tray_lifecycle() {
    unsafe {
        let title: Vec<u16> = PAGE_TITLE.encode_utf16().chain([0]).collect();
        let page = CreateWindowExW(
            0,
            w!("STATIC"),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            0,
            0,
            200,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert_eq!(page_window(), page);
        let tray = Tray::new().unwrap();
        let window = tray.window as HWND;
        // NIM_MODIFY só funciona se o ícone existe.
        assert!(notify(window, NIM_MODIFY));
        ShowWindow(page, SW_MINIMIZE);
        assert!(IsIconic(page) != 0);
        open();
        assert!(IsIconic(page) == 0);
        drop(tray);
        assert!(IsWindow(window) == 0);
        DestroyWindow(page);
    }
}
