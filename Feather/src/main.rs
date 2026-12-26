#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod windows;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tiny_http::{Response, Server};
use url::Url;
#[cfg(windows)]
use windows::dialog;
const ID: &str = "7a31028f17c94155b2abb445b5048090";
const REDIRECT: &str = "http://127.0.0.1:8888/callback";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn nonce() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Falha ao gerar valor aleatório")?;
    Ok(B64.encode(bytes))
}
fn authorize(scope: &str, state: &str, verifier: &str) -> Url {
    let mut u = Url::parse("https://accounts.spotify.com/authorize").unwrap();
    u.query_pairs_mut().extend_pairs([
        ("client_id", ID),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT),
        ("scope", scope),
        ("state", state),
        ("code_challenge_method", "S256"),
        ("code_challenge", &B64.encode(Sha256::digest(verifier))),
    ]);
    u
}
fn callback(path: &str, state: &str) -> Option<Result<String>> {
    let ("/callback", query) = path.split_once('?')? else {
        return None;
    };
    let mut valid = false;
    let mut code = None;
    let mut denied = false;
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        match k.as_ref() {
            "state" if valid || v != state => return None,
            "state" => valid = true,
            "error" => denied = true,
            "code" if code.is_some() || v.is_empty() => return None,
            "code" => code = Some(v.into_owned()),
            _ => (),
        }
    }
    if !valid {
        return None;
    }
    if denied {
        return Some(Err("Autorização recusada pelo Spotify".into()));
    }
    code.map(Ok)
}
fn login(scope: &str) -> Result<(String, String)> {
    let server = Server::http("127.0.0.1:8888")?;
    let state = nonce()?;
    let verifier = nonce()?;
    println!("Confira as permissões ({scope}) no navegador. Aguardo até 5 minutos.");
    webbrowser::open(authorize(scope, &state, &verifier).as_str())?;
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let Some(req) = server.recv_timeout(deadline.saturating_duration_since(Instant::now()))?
        else {
            break;
        };
        if req.method() == &tiny_http::Method::Get
            && req
                .headers()
                .iter()
                .any(|h| h.field.equiv("Host") && h.value.as_str() == "127.0.0.1:8888")
            && let Some(result) = callback(req.url(), &state)
        {
            let _ = req.respond(Response::from_string(
                "Resposta recebida. Pode fechar esta aba e voltar ao Feather.",
            ));
            return Ok((result?, verifier));
        }
        let _ = req.respond(Response::empty(400));
    }
    Err("Tempo esgotado. Abra o Feather novamente.".into())
}
#[cfg(target_os = "linux")]
mod metrics;
fn desktop() -> bool {
    cfg!(windows) || std::env::args().nth(1).as_deref() == Some("--desktop")
}
#[cfg(not(windows))]
fn dialog(kind: &str, text: &str) -> bool {
    std::process::Command::new("zenity")
        .args([kind, "--title=Feather Music", "--no-markup", "--text", text])
        .status()
        .is_ok_and(|s| s.success())
}
fn run() -> Result<()> {
    if desktop() {
        #[cfg(windows)]
        let folder = "LOCALAPPDATA";
        #[cfg(not(windows))]
        let folder = "XDG_RUNTIME_DIR";
        let path = std::path::PathBuf::from(
            std::env::var_os(folder).ok_or("Sessão gráfica indisponível")?,
        )
        .join("feather-music.lock");
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        if lock.try_lock().is_err() {
            dialog(
                "--info",
                "O Feather Music já está aberto. Confira as janelas abertas.",
            );
            return Ok(());
        }
        return launch();
    }
    launch()
}
fn launch() -> Result<()> {
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--medir") {
        let pid = std::env::args().nth(2).ok_or("Use --medir PID")?.parse()?;
        let mut monitor = metrics::Monitor::new(pid)?;
        for _ in 0..3 {
            std::thread::sleep(Duration::from_secs(10));
            println!("{}", monitor.report()?)
        }
        return Ok(());
    }
    let entry = keyring::Entry::new("Feather Music", ID)?;
    if std::env::args().nth(1).as_deref() == Some("--logout") {
        forget(&entry)?;
        forget(&sdk_entry()?)?;
        forget(&liked_entry()?)?;
        forget(&control_entry()?)?;
        println!("Login local removido.");
        #[cfg(windows)]
        dialog("--info", "Logins locais removidos.");
        return Ok(());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    if std::env::args().nth(1).as_deref() == Some("--connect") {
        return connect(&agent, false);
    }
    if desktop() || std::env::args().nth(1).as_deref() == Some("--online") {
        return connect(&agent, true);
    }
    let (token, _, _) = session(&agent, &entry, "playlist-read-private")?;
    let mut ids = Vec::new();
    let mut offset = 0;
    loop {
        let page: Value = agent
            .get("https://api.spotify.com/v1/me/playlists")
            .query("limit", "50")
            .query("offset", offset.to_string())
            .header("Authorization", format!("Bearer {token}"))
            .call()?
            .body_mut()
            .read_json()?;
        let items = page["items"]
            .as_array()
            .ok_or("Resposta de playlists inesperada")?;
        if offset == 0 {
            println!("Minhas playlists no Spotify")
        }
        for item in items {
            if let (Some(name), Some(id)) = (item["name"].as_str(), item["id"].as_str())
                && id.len() == 22
                && id.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                ids.push(id.to_owned());
                println!(
                    "{}. {}  https://open.spotify.com/playlist/{id}",
                    ids.len(),
                    name.replace(char::is_control, " ")
                );
            }
        }
        offset += items.len();
        if items.is_empty() || page["next"].is_null() {
            break;
        }
    }
    loop {
        let input = ask(
            "Número da playlist, online para manter a conexão, conectar para teste rápido, /busca (ex. /jazz), Enter para fechar ou sair para apagar o login",
        )?;
        if input == "conectar" || input == "online" {
            if let Err(e) = connect(&agent, input == "online") {
                eprintln!("Diagnóstico: {e}")
            }
            continue;
        }
        if input == "sair" {
            forget(&entry)?;
            forget(&sdk_entry()?)?;
            forget(&liked_entry()?)?;
            forget(&control_entry()?)?;
            println!("Login local removido.");
            break;
        }
        if input.is_empty() {
            break;
        }
        let (path, query) = if let Some(q) = input
            .strip_prefix('/')
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            ("search".to_string(), Some(q))
        } else if let Some(id) = input
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| ids.get(i))
        {
            (format!("playlists/{id}/items"), None)
        } else {
            println!("Opção inválida.");
            continue;
        };
        if let Err(e) = tracks(&agent, &token, &path, query) {
            match e.downcast_ref::<ureq::Error>() {
                Some(ureq::Error::StatusCode(401)) => {
                    return Err("Sessão expirada. Abra o Feather novamente.".into());
                }
                Some(ureq::Error::StatusCode(403 | 404)) => {
                    println!("Conteúdo indisponível para esta conta ou aplicativo.")
                }
                Some(ureq::Error::StatusCode(429)) => {
                    println!("Limite temporário de consultas. Aguarde antes de tentar novamente.")
                }
                _ => eprintln!("Falha na consulta: {e}"),
            }
        }
    }
    Ok(())
}
fn ask(prompt: &str) -> Result<String> {
    println!("{prompt}");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}
fn track(row: &Value) -> Option<String> {
    let t = row.get("item").or_else(|| row.get("track")).unwrap_or(row);
    let id = t["id"].as_str()?;
    if t["type"] != "track" || id.len() != 22 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let artists = t["artists"]
        .as_array()?
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let name = t["name"].as_str()?;
    Some(
        format!("{name} — {artists}  https://open.spotify.com/track/{id}")
            .replace(char::is_control, " "),
    )
}
fn tracks(agent: &ureq::Agent, token: &str, path: &str, query: Option<&str>) -> Result<()> {
    let mut offset = 0;
    loop {
        let mut request = agent
            .get(format!("https://api.spotify.com/v1/{path}"))
            .query("offset", offset.to_string())
            .query("limit", "10");
        if let Some(q) = query {
            request = request.query("type", "track").query("q", q);
        }
        let data: Value = request
            .header("Authorization", format!("Bearer {token}"))
            .call()?
            .body_mut()
            .read_json()?;
        let page = if query.is_some() {
            &data["tracks"]
        } else {
            &data
        };
        let rows = page["items"]
            .as_array()
            .ok_or("Resposta de músicas inesperada")?;
        let mut count = 0;
        for line in rows.iter().filter_map(track) {
            println!("{line}");
            count += 1
        }
        if count == 0 {
            println!("Nenhuma música disponível nesta página.")
        }
        offset += rows.len();
        if rows.is_empty()
            || page["next"].is_null()
            || ask("Digite + para ver mais ou Enter para voltar")? != "+"
        {
            break;
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Feather: {e}");
        if desktop() {
            dialog(
                "--error",
                &format!("Não foi possível manter a conexão. {e}"),
            );
        }
        std::process::exit(1)
    }
}
#[test]
fn verifica_retorno() {
    assert_eq!(
        callback("/callback?state=abc&code=a%2Bb", "abc")
            .unwrap()
            .unwrap(),
        "a+b"
    );
    for path in [
        "/callback?code=falso",
        "/callback?state=x&code=a",
        "/callback?state=abc&state=x&code=a",
        "/outro?state=abc&code=a",
    ] {
        assert!(callback(path, "abc").is_none())
    }
    assert!(
        callback("/callback?state=abc&error=access_denied", "abc")
            .unwrap()
            .is_err()
    );
}
#[test]
fn pkce_rfc7636() {
    let u = authorize(
        "playlist-read-private",
        "xyz",
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
    );
    assert!(
        u.query_pairs()
            .any(|(k, v)| k == "code_challenge"
                && v == "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
    );
    assert_eq!(nonce().unwrap().len(), 43);
}
#[test]
fn faixas() {
    use serde_json::json;
    let t = json!({"id":"a".repeat(22),"type":"track","name":"A\nB","artists":[{"name":"C"},{"name":"D"}]});
    assert!(track(&t).unwrap().starts_with("A B — C, D"));
    assert_eq!(track(&json!({"item":t})), track(&t));
    assert_eq!(track(&json!({"track":t})), track(&t));
    assert_eq!(track(&json!({"item":null})), None);
    assert_eq!(track(&json!({"type":"episode"})), None);
}
fn forget(entry: &keyring::Entry) -> Result<()> {
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn control_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Playback", ID)?)
}
fn liked_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Curtidas", ID)?)
}
fn sdk_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Connect", ID)?)
}
fn session(
    agent: &ureq::Agent,
    entry: &keyring::Entry,
    scope: &str,
) -> Result<(String, Option<String>, bool)> {
    let mut remember = false;
    let mut available = true;
    let saved = match entry.get_password() {
        Ok(value) => Some(value),
        Err(keyring::Error::NoEntry) => None,
        Err(_) => {
            available = false;
            println!("Cofre indisponível. O login valerá apenas nesta execução.");
            None
        }
    };
    if let Some(refresh) = saved {
        if let Some(data) = renew(agent, &refresh)? {
            return Ok((
                credentials(entry, &data, true)?,
                data["refresh_token"]
                    .as_str()
                    .map(str::to_owned)
                    .or(Some(refresh)),
                true,
            ));
        }
        forget(entry)?;
        println!("Autorização expirada ou revogada. Faça login novamente.");
        remember = true;
    }
    let data = exchange(agent, scope)?;
    if available && !remember && data["refresh_token"].is_string() {
        remember = if desktop() {
            dialog(
                "--question",
                if scope == "user-modify-playback-state" {
                    "Salvar a autorização de controle da reprodução no cofre do sistema?"
                } else if scope == "playlist-read-private" {
                    "Salvar o login da biblioteca no cofre do sistema?"
                } else if scope == "user-library-read" {
                    "Salvar o acesso de leitura às músicas curtidas no cofre do sistema?"
                } else {
                    "Lembrar o login do Spotify Connect no cofre do sistema?"
                },
            )
        } else {
            ask("Lembrar o login no cofre do sistema? [s/N]")?.eq_ignore_ascii_case("s")
        };
    }
    Ok((
        credentials(entry, &data, remember)?,
        data["refresh_token"].as_str().map(str::to_owned),
        remember,
    ))
}
fn credentials(entry: &keyring::Entry, data: &Value, remember: bool) -> Result<String> {
    let token = data["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Token ausente")?;
    if remember && let Some(new) = data["refresh_token"].as_str().filter(|s| !s.is_empty()) {
        if entry.set_password(new).is_err() {
            println!("Não foi possível salvar no cofre. Pode ser necessário entrar novamente.")
        } else {
            println!("Login salvo no cofre. Para removê-lo, digite sair no menu.")
        }
    }
    Ok(token.to_owned())
}
#[test]
#[ignore = "usa uma entrada temporária no cofre local"]
fn cofre() -> Result<()> {
    use serde_json::json;
    let entry = keyring::Entry::new("Feather Test", &nonce()?)?;
    let result = (|| -> Result<()> {
        credentials(
            &entry,
            &json!({"access_token":"a","refresh_token":"um"}),
            false,
        )?;
        assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
        credentials(
            &entry,
            &json!({"access_token":"a","refresh_token":"um"}),
            true,
        )?;
        credentials(&entry, &json!({"access_token":"b"}), true)?;
        assert_eq!(entry.get_password()?, "um");
        credentials(
            &entry,
            &json!({"access_token":"c","refresh_token":"dois"}),
            true,
        )?;
        assert_eq!(entry.get_password()?, "dois");
        Ok(())
    })();
    forget(&entry)?;
    assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
    result
}

fn exchange(agent: &ureq::Agent, scope: &str) -> Result<Value> {
    let (code, verifier) = login(scope)?;
    let data: Value = agent
        .post("https://accounts.spotify.com/api/token")
        .send_form([
            ("client_id", ID),
            ("grant_type", "authorization_code"),
            ("redirect_uri", REDIRECT),
            ("code", &code),
            ("code_verifier", &verifier),
        ])?
        .body_mut()
        .read_json()?;
    Ok(data)
}
const SDK_SCOPE: &str = "streaming user-read-email user-read-private";
fn connect(agent: &ureq::Agent, online: bool) -> Result<()> {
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
    let server = Server::http("127.0.0.1:0")?;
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
    if desktop() {
        #[cfg(windows)]
        let browser =
            windows::browser().ok_or("Instale o Brave, Edge ou Chrome para abrir o Feather.")?;
        #[cfg(not(windows))]
        let browser = "brave-browser";
        let mut child = std::process::Command::new(browser)
            .arg(format!("--app={address}"))
            .spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    } else {
        webbrowser::open(&address)?;
    }
    let mut connected = false;
    let library = std::sync::Arc::new(std::sync::Mutex::new((
        [None, None],
        None::<String>,
        Vec::<String>::new(),
    )));
    let mut device = String::new();
    let mut deadline = Instant::now() + Duration::from_secs(65);
    let mut issued = false;
    while Instant::now() < deadline {
        let Some(req) = server.recv_timeout(deadline.saturating_duration_since(Instant::now()))?
        else {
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
                || req.url() == "/control")
        {
            let target = device.clone();
            let cache = library.clone();
            let client = agent.clone();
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
                    if path.starts_with("/play/") || mode.is_some() {
                        let endpoint = mode.map_or("play", |(name, _)| name);
                        let request = client
                            .put(format!("https://api.spotify.com/v1/me/player/{endpoint}"))
                            .query("device_id", &target)
                            .header(
                                "Authorization",
                                format!("Bearer {}", control.as_deref().ok_or("login")?),
                            );
                        let response = if let Some((_, state)) = mode {
                            request.query("state", state).send_empty()
                        } else {
                            request.send_json(command(allowed, &path[6..], &target)?)
                        };
                        if matches!(response, Err(ureq::Error::StatusCode(401))) {
                            *control = None;
                        }
                        if !response?.status().is_success() {
                            return Err("play".into());
                        }
                        return Ok("{}".into());
                    }
                    let page = library_page(&client, pages, &path)?;
                    let data: Value = serde_json::from_str(&page)?;
                    *allowed = data["items"]
                        .as_array()
                        .ok_or("items")?
                        .iter()
                        .filter_map(|v| {
                            v["playable"]
                                .as_bool()?
                                .then(|| v["id"].as_str().map(str::to_owned))?
                        })
                        .collect();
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
        let (content, mime) = if valid
            && req.method() == &tiny_http::Method::Get
            && req.url() == "/"
        {
            (include_str!("connect.html"), "text/html; charset=utf-8")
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
#[test]
fn permissao_connect() {
    let u = authorize(SDK_SCOPE, "abc", "xyz");
    assert!(
        u.query_pairs()
            .any(|(k, v)| k == "scope" && v == "streaming user-read-email user-read-private")
    );
}
fn renew(agent: &ureq::Agent, refresh: &str) -> Result<Option<Value>> {
    let request = || {
        agent
            .post("https://accounts.spotify.com/api/token")
            .config()
            .http_status_as_error(false)
            .build()
    };
    let mut response = request().send_form([
        ("client_id", ID),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
    ])?;
    let status = response.status();
    let data: Value = response.body_mut().read_json()?;
    if status.is_success() {
        return Ok(Some(data));
    }
    if status.as_u16() != 400 || data["error"] != "invalid_grant" {
        return Err(
            format!("Falha ao renovar a sessão ({status}). Tente novamente mais tarde.").into(),
        );
    }
    Ok(None)
}

#[cfg(target_os = "linux")]
fn pss(pid: &str) -> Option<f64> {
    let content = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    let kb = content
        .lines()
        .find_map(|line| line.strip_prefix("Pss:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    Some(kb as f64 / 1024.)
}
#[cfg(target_os = "linux")]
#[test]
fn memoria() {
    assert!(pss("self").unwrap() > 0.);
}

fn library_path(view: &str) -> Option<String> {
    match view {
        "list" => Some("me/playlists".into()),
        "liked" => Some("me/tracks".into()),
        "search" => Some("search".into()),
        id if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            Some(format!("playlists/{id}/items"))
        }
        _ => None,
    }
}
fn library_page(agent: &ureq::Agent, cache: &mut [Option<String>; 2], url: &str) -> Result<String> {
    let parsed = Url::parse(&format!("http://localhost{url}"))?;
    let args: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
    let view = args.get("view").ok_or("view")?.as_ref();
    let cache = &mut cache[usize::from(view == "liked")];
    let path = library_path(view).ok_or("view")?;
    let offset = args.get("offset").ok_or("offset")?.parse::<u32>()?;
    for _ in 0..2 {
        if cache.is_none() && view == "liked" {
            *cache = Some(session(agent, &liked_entry()?, "user-library-read")?.0);
        } else if cache.is_none() {
            let entry = keyring::Entry::new("Feather Music", ID)?;
            *cache = Some(session(agent, &entry, "playlist-read-private")?.0);
        }
        let token = cache.as_deref().ok_or("login")?;
        let mut request = agent
            .get(format!("https://api.spotify.com/v1/{path}"))
            .query("limit", "10")
            .query("offset", offset.to_string());
        if view == "search" {
            request = request
                .query("type", "track")
                .query("q", args.get("q").ok_or("q")?.as_ref());
        }
        match request
            .header("Authorization", format!("Bearer {token}"))
            .call()
        {
            Ok(mut response) => {
                let data: Value = response.body_mut().read_json()?;
                let page = if view == "search" {
                    &data["tracks"]
                } else {
                    &data
                };
                let rows = page["items"].as_array().ok_or("items")?;
                let mut items = Vec::new();
                for row in rows {
                    let t = row.get("item").or_else(|| row.get("track")).unwrap_or(row);
                    if view != "list" && t["type"] != "track" {
                        continue;
                    }
                    if let (Some(id), Some(name)) = (t["id"].as_str(), t["name"].as_str()) {
                        if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                            let artists = t["artists"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|a| a["name"].as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            items.push(serde_json::json!({"name":name,"id":id,"artists":artists,"explicit":t["explicit"],"duration":t["duration_ms"],"playable":view!="search" && view!="list" && t["is_playable"]!=false && t["is_local"]!=true}));
                        }
                    }
                }
                return Ok(serde_json::json!({"items":items,"more":!rows.is_empty()&&!page["next"].is_null()}).to_string());
            }
            Err(ureq::Error::StatusCode(401)) => *cache = None,
            Err(e) => return Err(e.into()),
        }
    }
    Err("login".into())
}
#[test]
fn rotas() {
    assert_eq!(library_path("liked").unwrap(), "me/tracks");
    assert!(library_path("../me").is_none());
    assert_eq!(library_path("list").unwrap(), "me/playlists");
    assert_eq!(
        library_path(&"a".repeat(22)).unwrap(),
        format!("playlists/{}/items", "a".repeat(22))
    );
}
#[test]
#[ignore = "consulta a conta local com autorização salva"]
fn biblioteca_real() -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut cache = [None, None];
    let page = |url: &str, cache: &mut [Option<String>; 2]| -> Result<Value> {
        Ok(serde_json::from_str(&library_page(&agent, cache, url)?)?)
    };
    let list = page("/library?view=list&offset=0", &mut cache)?;
    if let Some(id) = list["items"][0]["id"].as_str() {
        assert!(page(&format!("/library?view={id}&offset=0"), &mut cache)?["items"].is_array());
    }
    assert!(page("/library?view=search&q=jazz&offset=0", &mut cache)?["items"].is_array());
    Ok(())
}

fn command(allowed: &[String], id: &str, device: &str) -> Result<Value> {
    let (index, id) = id.split_once('/').ok_or("Posição ausente")?;
    let index = index.parse::<usize>()?;
    if device.is_empty() || allowed.get(index).map(String::as_str) != Some(id) {
        return Err("Faixa ou dispositivo indisponível".into());
    }
    let uris: Vec<_> = allowed[index..]
        .iter()
        .map(|id| format!("spotify:track:{id}"))
        .collect();
    Ok(serde_json::json!({"uris":uris}))
}
#[test]
fn playback_target() {
    let ids = vec!["a".repeat(22), "b".repeat(22), "a".repeat(22)];
    let start = format!("1/{}", ids[1]);
    assert!(command(&ids, &start, "").is_err());
    assert!(command(&ids, "0/unknown", "device").is_err());
    assert!(command(&ids, "99/invalid", "device").is_err());
    assert_eq!(
        command(&ids, &start, "device").unwrap()["uris"],
        serde_json::json!([
            format!("spotify:track:{}", ids[1]),
            format!("spotify:track:{}", ids[2])
        ])
    );
    assert_eq!(
        command(&ids, &format!("2/{}", ids[2]), "device").unwrap()["uris"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn mode_params(path: &str) -> Option<(&str, &str)> {
    let pair = path.strip_prefix('/')?.split_once('/')?;
    match pair {
        ("shuffle", "true" | "false") | ("repeat", "off" | "context" | "track") => Some(pair),
        _ => None,
    }
}
#[test]
fn playback_modes() {
    assert_eq!(mode_params("/repeat/context"), Some(("repeat", "context")));
    assert_eq!(mode_params("/shuffle/false"), Some(("shuffle", "false")));
    for path in [
        "/repeat/true",
        "/shuffle/track",
        "/repeat/off&device_id=x",
        "/play/other",
    ] {
        assert!(mode_params(path).is_none())
    }
}
