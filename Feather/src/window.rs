//! Janela própria do Feather no Windows, desenhada pelo WebView2 do sistema.
use crate::{Result, windows::dialog};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::platform::windows::{EventLoopBuilderExtWindows, IconExtWindows, WindowExtWindows};
use tao::window::{Icon, Theme, WindowBuilder};
use tiny_http::Server;
use wry::{
    MemoryUsageLevel, NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

const DOWNLOAD: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
// Com a versão 122, o Spotify recusou as licenças das músicas. A 156 e a 159 tocaram normalmente.
const MINIMUM: u32 = 156;
static HANDLE: AtomicIsize = AtomicIsize::new(0);

pub struct Window {
    closed: Arc<AtomicBool>,
    proxy: EventLoopProxy<()>,
    thread: JoinHandle<()>,
}

impl Window {
    /// Abre a janela em uma thread própria. Ao fechar, ela acorda o servidor.
    pub fn open(address: &str, server: Arc<Server>) -> Result<Self> {
        check_runtime()?;
        let address = address.to_owned();
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        let (sender, receiver) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            if let Err(e) = run(&address, &sender) {
                let _ = sender.send(Err(e.to_string()));
            }
            HANDLE.store(0, Ordering::Release);
            flag.store(true, Ordering::Release);
            server.unblock();
        });
        let proxy = receiver
            .recv()?
            .map_err(|e| format!("Falha ao abrir a janela do WebView2: {e}"))?;
        Ok(Self {
            closed,
            proxy,
            thread,
        })
    }
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    /// Fecha a janela e espera o WebView2 gravar seus dados.
    pub fn close(self) {
        let _ = self.proxy.send_event(());
        let _ = self.thread.join();
    }
}

/// Identificador da janela para o ícone da bandeja, ou zero se ela não estiver aberta.
pub fn handle() -> isize {
    HANDLE.load(Ordering::Acquire)
}

fn major(version: &str) -> u32 {
    version
        .split('.')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn check_runtime() -> Result<()> {
    let version = wry::webview_version().ok();
    let text = match &version {
        Some(v) if major(v) >= MINIMUM => return Ok(()),
        Some(v) => format!(
            "O Microsoft WebView2 deste computador está desatualizado (versão {v}) e as músicas podem não tocar.\n\nBaixar o instalador oficial da Microsoft?"
        ),
        None => "O Feather precisa do Microsoft WebView2 para abrir.\n\nBaixar o instalador oficial da Microsoft?".into(),
    };
    if dialog("--question", &text) {
        webbrowser::open(DOWNLOAD)?;
        return Err("Execute o instalador do WebView2 e abra o Feather novamente.".into());
    }
    if version.is_none() {
        return Err("O Microsoft WebView2 não está instalado.".into());
    }
    Ok(())
}

/// A janela só mostra a página do Feather. Login e downloads usam o navegador padrão.
fn allowed(url: &str, origin: &str) -> bool {
    url == "about:blank"
        || url
            .strip_prefix(origin)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn run(
    address: &str,
    sender: &mpsc::Sender<std::result::Result<EventLoopProxy<()>, String>>,
) -> Result<()> {
    let origin = url::Url::parse(address)?.origin().ascii_serialization();
    let mut events = EventLoopBuilder::new().with_any_thread(true).build();
    let window = WindowBuilder::new()
        .with_title("Feather Music")
        .with_inner_size(LogicalSize::new(1200.0, 760.0))
        .with_min_inner_size(LogicalSize::new(420.0, 480.0))
        .with_theme(Some(Theme::Dark))
        .with_background_color((14, 23, 25, 255))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_visible(false)
        .build(&events)?;
    if let Some(monitor) = window.current_monitor() {
        let (area, start, size) = (monitor.size(), monitor.position(), window.outer_size());
        window.set_outer_position(PhysicalPosition::new(
            start.x + (area.width.saturating_sub(size.width) / 2) as i32,
            start.y + (area.height.saturating_sub(size.height) / 2) as i32,
        ));
    }
    let data = std::path::PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or("Pasta de dados indisponível")?,
    )
    .join("Feather Music");
    let mut context = WebContext::new(Some(data));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(address)
        .with_autoplay(true)
        .with_background_color((14, 23, 25, 255))
        .with_devtools(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_navigation_handler(move |url| allowed(&url, &origin))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .build(&window)?;
    window.set_visible(true);
    HANDLE.store(window.hwnd() as isize, Ordering::Release);
    let _ = sender.send(Ok(events.create_proxy()));
    let mut deadline = None;
    let mut visible = true;
    events.run_return(|event, _, flow| {
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } if deadline.is_none() => {
                // Sair da página dispara pagehide, que desconecta o player e avisa o servidor.
                window.set_visible(false);
                let _ = view.load_url("about:blank");
                deadline = Some(Instant::now() + Duration::from_millis(1000));
            }
            // Em segundo plano, o WebView2 devolve memória ao Windows. A música continua tocando.
            Event::WindowEvent {
                event: WindowEvent::Focused(focused),
                ..
            } => {
                let _ = view.set_memory_usage_level(if focused {
                    MemoryUsageLevel::Normal
                } else {
                    MemoryUsageLevel::Low
                });
            }
            // Minimizada, a janela informa tamanho zero e a página não precisa ser desenhada.
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } if deadline.is_none() => {
                let shown = size.width > 0 && size.height > 0;
                if shown != visible {
                    visible = shown;
                    let _ = view.set_visible(shown);
                }
            }
            Event::UserEvent(()) => deadline = Some(Instant::now()),
            _ => (),
        }
        *flow = match deadline {
            Some(end) if Instant::now() >= end => ControlFlow::Exit,
            Some(end) => ControlFlow::WaitUntil(end),
            None => ControlFlow::Wait,
        };
    });
    Ok(())
}

#[test]
fn navigation_stays_local() {
    let origin = "http://127.0.0.1:5000";
    assert!(allowed("http://127.0.0.1:5000/#online:k", origin));
    assert!(allowed("about:blank", origin));
    for url in [
        "https://open.spotify.com/",
        "http://127.0.0.1:50001/",
        "http://127.0.0.1:5000@exemplo.com/",
    ] {
        assert!(!allowed(url, origin));
    }
}

#[test]
fn runtime_version() {
    assert!(major("122.0.2365.106") < MINIMUM);
    assert!(major("159.0.4402.78") >= MINIMUM);
    assert_eq!(major("canary"), 0);
}
