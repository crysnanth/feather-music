use crate::auth::{SDK_SCOPE, control_entry, credentials, exchange, nonce, renew, sdk_entry, session};
use crate::library::{library_page, update_queue};
#[cfg(target_os = "linux")]
use crate::metrics;
use crate::playback::{command, mode_params};
use crate::state::State;
#[cfg(windows)]
use crate::window::Window;
use crate::Result;
#[cfg(not(windows))]
use crate::desktop;
use std::io::Read;
use std::time::{Duration, Instant};
use tiny_http::{Response, Server};

pub(crate) fn connect(agent: &ureq::Agent, online: bool) -> Result<()> {
    let entry = sdk_entry()?;
    let (mut token, mut refresh, remember) = if online {
        println!("Feather Connect · mantenha a janela aberta. Use Tocar no Feather para iniciar.");
        session(agent, &entry, SDK_SCOPE)?
    } else {
        println!("Teste temporário do Spotify Connect. Nenhuma música será iniciada.");
        let data = exchange(agent, SDK_SCOPE)?;
        if let Some(granted) = data["scope"].as_str() {
            for scope in SDK_SCOPE.split_whitespace() {
                if !granted.split_whitespace().any(|s| s == scope) {
                    println!("Permissão ausente na resposta OAuth: {scope}");
                    if scope == "streaming" {
                        return Err("O Spotify não concedeu streaming.".into());
                    }
                }
            }
        }
        (credentials(&entry, &data, false)?, None, false)
    };
    let server = std::sync::Arc::new(Server::http("127.0.0.1:0")?);
    let host = server.server_addr().to_string();
    let origin = format!("http://{host}");
    let key = nonce()?;
    #[cfg(target_os = "linux")]
    let mut monitor = if online {
        metrics::Monitor::new(std::process::id()).ok()
    } else {
        None
    };
    let mode = if online { "online" } else { "test" };
    let mut bootstrap = Some(format!("/{}", nonce()?));
    let address = format!("{origin}{}", bootstrap.as_deref().unwrap());
    #[cfg(windows)]
    let window = Window::open(&address, server.clone())?;
    #[cfg(not(windows))]
    if desktop() {
        let mut child = std::process::Command::new("brave-browser")
            .arg(format!("--app={address}"))
            .spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    } else {
        webbrowser::open(&address)?;
    }
    // O ícone existe até esta função terminar, em qualquer um dos retornos.
    #[cfg(windows)]
    let _tray = if online { crate::tray::Tray::new() } else { None };
    let mut connected = false;
    let library = std::sync::Arc::new(std::sync::Mutex::new((
        [None, None],
        None::<String>,
        Vec::<String>::new(),
    )));
    let state = std::sync::Arc::new(std::sync::Mutex::new(State::load()));
    let mut device = String::new();
    let mut deadline = Instant::now() + Duration::from_secs(65);
    let mut issued = false;
    while Instant::now() < deadline {
        let Some(mut req) = server.recv_timeout(deadline.saturating_duration_since(Instant::now()))?
        else {
            #[cfg(windows)]
            if window.closed() {
                return Ok(());
            }
            break;
        };
        let header = |name: &'static str, value: &str| {
            req.headers()
                .iter()
                .any(|h| h.field.equiv(name) && h.value.as_str() == value)
        };
        let valid = header("Host", &host);
        if valid
            && req.method() == &tiny_http::Method::Get
            && bootstrap.as_deref() == Some(req.url())
        {
            bootstrap = None;
            req.respond(
                Response::empty(303)
                    .with_header(
                        tiny_http::Header::from_bytes("Location", format!("/#{mode}:{key}"))
                            .unwrap(),
                    )
                    .with_header(
                        tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap(),
                    ),
            )?;
            continue;
        }
        let authorized = valid
            && req.method() == &tiny_http::Method::Post
            && header("Origin", &origin)
            && header("X-Feather", &key);
        // A página envia o volume e a música ao mudar, a cada ping e ao fechar.
        if authorized && online && matches!(req.url(), "/save" | "/ping" | "/stop") {
            let mut body = String::new();
            if req.as_reader().take(16384).read_to_string(&mut body).is_ok()
                && !body.is_empty()
                && let Err(e) = state.lock().unwrap().update(&body)
            {
                eprintln!("Falha ao guardar o volume e a música: {e}");
            }
            if req.url() == "/save" {
                req.respond(Response::empty(204))?;
                continue;
            }
        }
        if authorized && online && issued && !connected && req.url().starts_with("/ready/") {
            let id = &req.url()[7..];
            if id.is_empty()
                || id.len() > 128
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            {
                req.respond(Response::empty(400))?;
                continue;
            }
            device = id.to_owned();
        }
        if authorized
            && online
            && connected
            && (req.url().starts_with("/library?")
                || req.url().starts_with("/play/")
                || mode_params(req.url()).is_some()
                || matches!(req.url(), "/control" | "/resume"))
        {
            let target = device.clone();
            let cache = library.clone();
            let client = agent.clone();
            let state = state.clone();
            // O consentimento das curtidas pode demorar. Mantenha o Connect respondendo.
            std::thread::spawn(move || {
                let Ok(mut tokens) = cache.try_lock() else {
                    let _ = req.respond(Response::empty(409));
                    return;
                };
                let path = req.url().to_owned();
                let (pages, control, allowed) = &mut *tokens;
                let result = (|| -> Result<String> {
                    if path == "/control" {
                        if control.is_none() {
                            *control = Some(
                                session(&client, &control_entry()?, "user-modify-playback-state")?
                                    .0,
                            );
                        }
                        return Ok("{}".into());
                    }
                    let mode = mode_params(&path);
                    if path.starts_with("/play/") || path == "/resume" || mode.is_some() {
                        let endpoint = mode.map_or("play", |(name, _)| name);
                        let request = client
                            .put(format!("https://api.spotify.com/v1/me/player/{endpoint}"))
                            .query("device_id", &target)
                            .header(
                                "Authorization",
                                format!("Bearer {}", control.as_deref().ok_or("login")?),
                            );
                        let body = match mode {
                            Some(_) => None,
                            None if path == "/resume" => Some(state.lock().unwrap().resume()?),
                            None => Some(command(allowed, &path[6..], &target)?),
                        };
                        let response = match (&body, mode) {
                            (Some(body), _) => request.send_json(body),
                            (None, Some((_, value))) => request.query("state", value).send_empty(),
                            (None, None) => return Err("play".into()),
                        };
                        if matches!(response, Err(ureq::Error::StatusCode(401))) {
                            *control = None;
                        }
                        if !response?.status().is_success() {
                            return Err("play".into());
                        }
                        if let Some(body) = body
                            && let Err(e) = state.lock().unwrap().queue(&body, None)
                        {
                            eprintln!("Falha ao guardar a fila: {e}");
                        }
                        return Ok("{}".into());
                    }
                    let page = library_page(&client, pages, &path)?;
                    update_queue(allowed, &path, &page)?;
                    Ok(page)
                })();
                let (status, body) = match result {
                    Ok(page) => (200, page),
                    Err(e) => {
                        let code = match e.downcast_ref::<ureq::Error>() {
                            Some(ureq::Error::StatusCode(n)) => *n,
                            Some(_) => 502,
                            None => 401,
                        };
                        (code, String::new())
                    }
                };
                let _ = req.respond(
                    Response::from_string(body)
                        .with_status_code(status)
                        .with_header(
                            tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap(),
                        )
                        .with_header(
                            tiny_http::Header::from_bytes("Content-Type", "application/json")
                                .unwrap(),
                        ),
                );
            });
            continue;
        }
        let restored;
        let (content, mime) = if valid
            && req.method() == &tiny_http::Method::Get
            && req.url() == "/"
        {
            (include_str!("connect.html"), "text/html; charset=utf-8")
        } else if authorized && online && req.url() == "/state" {
            restored = state.lock().unwrap().page();
            (restored.as_str(), "application/json")
        } else if authorized && (!issued || online) && req.url() == "/token" {
            if issued {
                let old = refresh
                    .as_deref()
                    .ok_or("Reabra o Feather para renovar a sessão.")?;
                let data = renew(agent, old)?.ok_or("Autorização expirada. Reabra o Feather.")?;
                token = credentials(&entry, &data, remember)?;
                if let Some(new) = data["refresh_token"].as_str() {
                    refresh = Some(new.to_owned())
                }
            }
            issued = true;
            (token.as_str(), "text/plain")
        } else if authorized && online && req.url() == "/stop" {
            req.respond(Response::empty(204))?;
            println!("Conexão encerrada.");
            #[cfg(windows)]
            window.close();
            return Ok(());
        } else if authorized
            && online
            && issued
            && ((!device.is_empty() && req.url().starts_with("/ready/"))
                || (connected && req.url() == "/ping"))
        {
            if !connected {
                println!(
                    "Feather online. Aguarde 30 segundos para medir a RAM no Debian. Use Desconectar para encerrar."
                );
                connected = true;
            }
            deadline = Instant::now() + Duration::from_secs(180);
            #[cfg(target_os = "linux")]
            if req.url() == "/ping"
                && let Some(m) = monitor.as_mut()
                && let Ok(line) = m.report()
            {
                println!("{line}");
                req.respond(Response::from_string(line))?;
                continue;
            }
            #[cfg(windows)]
            if req.url() == "/ping"
                && let Some(version) = crate::update::ready()
            {
                req.respond(Response::from_string(version).with_status_code(202))?;
                continue;
            }
            req.respond(Response::empty(204))?;
            continue;
        } else if authorized
            && issued
            && matches!(req.url(), "/ready" | "/error" | "/scopes" | "/auth")
        {
            let result = req.url().to_owned();
            req.respond(Response::empty(204))?;
            if result == "/scopes" {
                return Err(
                    "O SDK informou Invalid token scopes. Confira as permissões do app.".into(),
                );
            }
            if result == "/auth" {
                return Err(
                    "Falha na autenticação do SDK. O login da biblioteca é separado.".into(),
                );
            }
            if result == "/ready" {
                println!("Spotify confirmou o dispositivo. Teste encerrado.");
                return Ok(());
            }
            return Err("O SDK não confirmou o dispositivo. Confira a aba do teste.".into());
        } else {
            let _ = req.respond(Response::empty(403));
            continue;
        };
        let mut reply = Response::from_string(content);
        for (k, v) in [
            ("Content-Type", mime),
            ("Cache-Control", "no-store"),
            ("Referrer-Policy", "no-referrer"),
            ("X-Frame-Options", "DENY"),
        ] {
            reply.add_header(tiny_http::Header::from_bytes(k, v).unwrap());
        }
        req.respond(reply)?;
    }
    Err("Tempo esgotado. Feche a aba do teste.".into())
}
