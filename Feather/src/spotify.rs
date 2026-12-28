use crate::Result;
use serde_json::Value;

pub(crate) const ID: &str = "7a31028f17c94155b2abb445b5048090";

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
