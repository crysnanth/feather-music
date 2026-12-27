use crate::{Result, ask, desktop, dialog};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tiny_http::{Response, Server};
use url::Url;

pub(crate) const ID: &str = "7a31028f17c94155b2abb445b5048090";
pub(crate) const SDK_SCOPE: &str = "streaming user-read-email user-read-private";
const REDIRECT: &str = "http://127.0.0.1:8888/callback";

pub(crate) fn nonce() -> Result<String> {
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

pub(crate) fn forget(entry: &keyring::Entry) -> Result<()> {
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn control_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Playback", ID)?)
}
pub(crate) fn liked_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Curtidas", ID)?)
}
pub(crate) fn sdk_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Connect", ID)?)
}
pub(crate) fn session(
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
pub(crate) fn credentials(entry: &keyring::Entry, data: &Value, remember: bool) -> Result<String> {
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

pub(crate) fn exchange(agent: &ureq::Agent, scope: &str) -> Result<Value> {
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

pub(crate) fn renew(agent: &ureq::Agent, refresh: &str) -> Result<Option<Value>> {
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

#[test]
fn permissao_connect() {
    let u = authorize(SDK_SCOPE, "abc", "xyz");
    assert!(
        u.query_pairs()
            .any(|(k, v)| k == "scope" && v == "streaming user-read-email user-read-private")
    );
}
