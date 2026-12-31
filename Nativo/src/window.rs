//! Identificador da janela, usado pelo ícone da bandeja.
use slint::winit_030::WinitWindowAccessor;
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

/// Tamanho da miniatura, igual ao de `feather.slint`.
const MINI: slint::LogicalSize = slint::LogicalSize::new(420.0, 90.0);
const FULL: slint::LogicalSize = slint::LogicalSize::new(1200.0, 760.0);

/// Esquerda, topo, largura e altura, em pixels.
pub type Area = [i32; 4];

/// Os monitores, com o atual primeiro. Vazio enquanto a janela não abre.
fn monitors(window: &slint::Window) -> Vec<Area> {
    let all = window.with_winit_window(|window| {
        let all = window.current_monitor().into_iter();
        all.chain(window.available_monitors())
            .map(|monitor| {
                let (at, size) = (monitor.position(), monitor.size());
                [at.x, at.y, size.width as i32, size.height as i32]
            })
            .collect()
    });
    all.unwrap_or_default()
}

fn visible(areas: &[Area], x: i32, y: i32) -> bool {
    areas
        .iter()
        .any(|&[left, top, w, h]| (left..left + w).contains(&x) && (top..top + h).contains(&y))
}

/// Lugar da miniatura: o guardado, se o centro dela ainda está em um monitor, ou o canto
/// inferior direito, acima da barra de tarefas.
fn corner(saved: Option<(i32, i32)>, areas: &[Area], scale: f32) -> Option<(i32, i32)> {
    let pixels = |size: f32| (size * scale).round() as i32;
    let (width, height) = (pixels(MINI.width), pixels(MINI.height));
    let inside = |&(x, y): &(i32, i32)| {
        visible(
            areas,
            x.saturating_add(width / 2),
            y.saturating_add(height / 2),
        )
    };
    saved.filter(inside).or_else(|| {
        let &[left, top, w, h] = areas.first()?;
        Some((
            left + w - width - pixels(24.0),
            top + h - height - pixels(72.0),
        ))
    })
}

/// A barra de título precisa estar em um monitor para a pessoa poder arrastar a janela.
fn reachable([x, y, w, _]: Area, areas: &[Area]) -> bool {
    visible(areas, x.saturating_add(w / 2), y.saturating_add(16))
}

/// Cantos arredondados do Windows 11, que as janelas sem moldura não têm por padrão.
fn round(window: &slint::Window, on: bool) {
    #[cfg(windows)]
    window.with_winit_window(|window| {
        use slint::winit_030::winit::platform::windows::{CornerPreference, WindowExtWindows};
        window.set_corner_preference(if on {
            CornerPreference::Round
        } else {
            CornerPreference::Default
        });
    });
    #[cfg(not(windows))]
    let _ = (window, on);
}

/// Lugar e tamanho atuais, e se está maximizada. Minimizada, a janela não tem um lugar.
pub fn area(window: &slint::Window) -> Option<(Area, bool)> {
    let maximized = window.with_winit_window(|window| {
        (window.is_minimized() != Some(true)).then(|| window.is_maximized())
    })??;
    let (at, size) = (window.position(), window.size());
    Some((
        [at.x, at.y, size.width as i32, size.height as i32],
        maximized,
    ))
}

/// A janela já foi criada pelo sistema, o que pode levar um instante.
pub fn opened(window: &slint::Window) -> bool {
    window.with_winit_window(|_| ()).is_some()
}

/// Avisa quando a janela muda de lugar ou de tamanho.
pub fn on_change(window: &slint::Window, changed: impl Fn() + 'static) {
    use slint::winit_030::{EventResult, winit::event::WindowEvent};
    window.on_winit_window_event(move |_, event| {
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
            changed();
        }
        EventResult::Propagate
    });
}

/// Leva a janela, já no modo miniatura, ao tamanho e ao lugar dela.
pub fn shrink(window: &slint::Window, saved: Option<(i32, i32)>) {
    window.set_size(MINI);
    let areas = monitors(window);
    // Antes de abrir não há monitores para conferir: isso é refeito com a janela aberta.
    let found = if areas.is_empty() {
        saved
    } else {
        corner(saved, &areas, window.scale_factor())
    };
    if let Some((x, y)) = found {
        window.set_position(slint::PhysicalPosition::new(x, y));
    }
    round(window, true);
}

/// Devolve a janela completa ao lugar guardado. Sem um, ou fora dos monitores, vai ao centro.
pub fn grow(window: &slint::Window, saved: Option<(Area, bool)>) {
    round(window, false);
    let areas = monitors(window);
    let found = saved.filter(|(area, _)| areas.is_empty() || reachable(*area, &areas));
    match found {
        Some(([x, y, w, h], _)) => {
            window.set_size(slint::PhysicalSize::new(w as u32, h as u32));
            window.set_position(slint::PhysicalPosition::new(x, y));
        }
        None => center(window, &areas),
    }
    // Antes de abrir, o pedido se perde: `rescue` o faz com a janela aberta.
    if !areas.is_empty() && saved.is_some_and(|(_, maximized)| maximized) {
        window.set_maximized(true);
    }
}

fn center(window: &slint::Window, areas: &[Area]) {
    window.set_size(FULL);
    if let Some(&[left, top, w, h]) = areas.first() {
        let size = FULL.to_physical(window.scale_factor());
        let (x, y) = (w - size.width as i32, h - size.height as i32);
        window.set_position(slint::PhysicalPosition::new(
            left + (x / 2).max(0),
            top + (y / 3).max(0),
        ));
    }
}

/// Com a janela completa já aberta, maximiza ou traz de volta a que ficou em um monitor desligado.
pub fn rescue(window: &slint::Window, (area, maximized): (Area, bool)) {
    let areas = monitors(window);
    if !areas.is_empty() && !reachable(area, &areas) {
        center(window, &areas);
    }
    if maximized {
        window.set_maximized(true);
    }
}

#[test]
fn windows_stay_on_a_monitor() {
    let areas = [[0, 0, 1920, 1080], [-1280, 0, 1280, 1024]];
    let corner = |saved| corner(saved, &areas, 1.0);
    assert_eq!(corner(None), Some((1476, 918)));
    assert_eq!(corner(Some((-900, 10))), Some((-900, 10)));
    // O monitor da direita foi desligado.
    assert_eq!(corner(Some((2500, 10))), Some((1476, 918)));
    assert_eq!(corner(Some((i32::MAX, 0))), Some((1476, 918)));

    // No Windows, a janela encostada na borda começa alguns pixels antes dela.
    assert!(reachable([-8, 0, 960, 1040], &areas));
    assert!(reachable([-1200, 100, 1200, 760], &areas));
    assert!(!reachable([2000, 100, 1200, 760], &areas));
    assert!(!reachable([100, -400, 1200, 760], &areas));
}

/// Percorre os dois modos em uma janela de verdade.
#[test]
#[ignore = "requer uma tela"]
fn mini_and_back() {
    use crate::FeatherWindow;
    use slint::{ComponentHandle, winit_030::winit};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;
    let mut builder = winit::event_loop::EventLoop::with_user_event();
    #[cfg(windows)]
    winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut builder, true);
    #[cfg(target_os = "linux")]
    winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
    slint::BackendSelector::new()
        .with_winit_event_loop_builder(builder)
        .select()
        .unwrap();
    let app = FeatherWindow::new().unwrap();
    let full = [90, 70, 800, 560];
    grow(app.window(), Some((full, false)));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (weak, log) = (app.as_weak(), seen.clone());
    let step = std::cell::Cell::new(0);
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(700),
        move || {
            let app = weak.unwrap();
            let window = app.window();
            #[cfg(windows)]
            let top = unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                remember(window);
                GetWindowLongW(handle() as _, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
            };
            #[cfg(not(windows))]
            let top = app.get_mini();
            let decorated = window.with_winit_window(|window| window.is_decorated());
            log.borrow_mut().push((area(window), decorated, top));
            let mini = |on| {
                app.set_mini(on);
                window.set_maximized(false);
            };
            match step.replace(step.get() + 1) {
                0 | 3 => {
                    mini(true);
                    shrink(window, Some((200, 150)));
                }
                1 => {
                    mini(false);
                    grow(window, Some((full, false)));
                }
                2 => window.set_maximized(true),
                4 => {
                    mini(false);
                    grow(window, Some((full, true)));
                }
                5 => window.set_maximized(false),
                _ => drop(slint::quit_event_loop()),
            }
        },
    );
    app.run().unwrap();
    let seen = seen.borrow();
    for state in seen.iter() {
        println!("{state:?}");
    }
    let scale = app.window().scale_factor();
    let small = MINI.to_physical(scale);
    let mini = Some(([200, 150, small.width as i32, small.height as i32], false));
    let normal = |at: usize| assert_eq!(seen[at], (Some((full, false)), Some(true), false));
    normal(0);
    assert_eq!(seen[1], (mini, Some(false), true));
    normal(2);
    assert!(seen[3].0.unwrap().1);
    assert_eq!(seen[4], (mini, Some(false), true));
    assert!(seen[5].0.unwrap().1);
    assert!(!seen[6].0.unwrap().1);
}
