use librespot_core::{Session, SessionConfig, authentication::Credentials};
#[path = "../../../../src/oauth.rs"]
mod oauth;
use oauth::CLIENT;
use std::time::Duration;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn main() -> Result<()> {
    let credentials = Credentials::with_access_token(oauth::authorize_scopes(&["streaming"])?.0);
    tokio::runtime::Runtime::new()?.block_on(async {
        let session = Session::new(
            SessionConfig {
                client_id: CLIENT.into(),
                ..Default::default()
            },
            None,
        );
        let result =
            tokio::time::timeout(Duration::from_secs(45), session.connect(credentials, false))
                .await;
        session.shutdown();
        result
            .map_err(|_| "Tempo esgotado na conexão")?
            .map_err(|e| format!("Conexão recusada ou indisponível: {:?}", e.kind))?;
        println!("Sessão Librespot autenticada e encerrada sem cache.");
        Ok(())
    })
}
