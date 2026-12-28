use oauth2::{
    AuthUrl, AuthorizationCode, ClientId, CsrfToken, PkceCodeChallenge, RedirectUrl, Scope,
    TokenResponse, TokenUrl, basic::BasicClient, reqwest,
};
use std::time::{Duration, Instant};
use tiny_http::{Response, Server};

pub const CLIENT: &str = "7a31028f17c94155b2abb445b5048090";
const REDIRECT: &str = "http://127.0.0.1:8888/callback";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn authorize_scopes(scopes: &[&str]) -> Result<(String, Option<String>)> {
    let server = Server::http("127.0.0.1:8888")?;
    let client = BasicClient::new(ClientId::new(CLIENT.into()))
        .set_auth_uri(AuthUrl::new(
            "https://accounts.spotify.com/authorize".into(),
        )?)
        .set_token_uri(TokenUrl::new(
            "https://accounts.spotify.com/api/token".into(),
        )?)
        .set_redirect_uri(RedirectUrl::new(REDIRECT.into())?);
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let (url, state) = client
        .authorize_url(CsrfToken::new_random)
        .add_scopes(scopes.iter().map(|scope| Scope::new((*scope).to_owned())))
        .set_pkce_challenge(challenge)
        .url();
    open::that(url.as_str()).map_err(|_| "Falha ao abrir o navegador")?;
    println!("Aguardando autorização no Spotify.");
    let end = Instant::now() + Duration::from_secs(300);
    while Instant::now() < end {
        let Some(req) = server.recv_timeout(end.saturating_duration_since(Instant::now()))? else {
            break;
        };
        let query = req
            .url()
            .strip_prefix("/callback?")
            .unwrap_or_default()
            .to_owned();
        let pairs: Vec<_> = url::form_urlencoded::parse(query.as_bytes()).collect();
        let values = |key: &str| {
            pairs
                .iter()
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.as_ref())
                .collect::<Vec<_>>()
        };
        if req.method() != &tiny_http::Method::Get
            || !req
                .headers()
                .iter()
                .any(|h| h.field.equiv("Host") && h.value.as_str() == "127.0.0.1:8888")
            || values("state") != [state.secret().as_str()]
        {
            let _ = req.respond(Response::empty(400));
            continue;
        }
        let _ = req.respond(Response::from_string(
            "Resposta recebida. Pode fechar esta aba.",
        ));
        let codes = values("code");
        if !values("error").is_empty() || codes.len() != 1 || codes[0].is_empty() {
            return Err("Autorização recusada ou incompleta".into());
        }
        let http = reqwest::blocking::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()?;
        let auth = client
            .exchange_code(AuthorizationCode::new(codes[0].into()))
            .set_pkce_verifier(verifier)
            .request(&http)
            .map_err(|_| "Falha na troca OAuth")?;
        println!("OAuth PKCE confirmado.");
        return Ok((
            auth.access_token().secret().clone(),
            auth.refresh_token().map(|t| t.secret().clone()),
        ));
    }
    Err("Autorização expirada".into())
}
