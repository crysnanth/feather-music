use crate::{FeatherWindow, Result, oauth, spotify};
use librespot_core::{Session, SessionConfig, authentication::Credentials};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

pub struct Connection {
    pub session: Session,
    pub access: String,
    _runtime: tokio::runtime::Runtime,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.session.shutdown();
    }
}

fn vault() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("Feather Standalone", spotify::ID)?)
}

fn renew(entry: &keyring::Entry, refresh: &str) -> Result<String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let auth = spotify::renew(&agent, refresh)
        .map_err(|_| "Não foi possível renovar a sessão.")?
        .ok_or("Autorização expirada. Entre novamente.")?;
    let access = auth["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Resposta incompleta.")?;
    if let Some(next) = auth["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty() && *s != refresh)
    {
        entry
            .set_password(next)
            .map_err(|_| "Não foi possível atualizar o cofre.")?;
    }
    Ok(access.to_owned())
}

pub fn refresh_access() -> Result<String> {
    let entry = vault()?;
    renew(
        &entry,
        &entry.get_password().map_err(|_| "Entre novamente.")?,
    )
}

pub fn connect(interactive: bool) -> Result<Option<Connection>> {
    let entry = vault()?;
    let (token, save) = if interactive {
        let (access, refresh) = oauth::authorize_scopes(&[
            "streaming",
            "user-library-read",
            "playlist-read-private",
            "playlist-read-collaborative",
        ])?;
        (
            access,
            Some(
                refresh
                    .filter(|s| !s.is_empty())
                    .ok_or("Spotify não forneceu renovação.")?,
            ),
        )
    } else {
        let refresh = match entry.get_password() {
            Ok(value) => value,
            Err(keyring::Error::NoEntry) => return Ok(None),
            Err(_) => return Err("Cofre indisponível.".into()),
        };
        (renew(&entry, &refresh)?, None)
    };
    let runtime = tokio::runtime::Runtime::new()?;
    let session = runtime.block_on(async {
        let session = Session::new(
            SessionConfig {
                client_id: spotify::ID.into(),
                ..Default::default()
            },
            None,
        );
        let outcome = tokio::time::timeout(
            Duration::from_secs(30),
            session.connect(Credentials::with_access_token(token.clone()), false),
        )
        .await;
        if !matches!(outcome, Ok(Ok(()))) {
            session.shutdown();
            return Err("Falha na conexão do Librespot.");
        }
        Ok(session)
    })?;
    let connection = Connection {
        session,
        access: token,
        _runtime: runtime,
    };
    if let Some(refresh) = save {
        entry
            .set_password(&refresh)
            .map_err(|_| "Não foi possível salvar a sessão.")?;
    }
    Ok(Some(connection))
}

pub type Shared = Arc<Mutex<Option<Connection>>>;

enum Action {
    Restore,
    Login,
    Logout,
}

fn run(ui: &FeatherWindow, shared: Shared, action: Action) {
    if ui.get_checking() {
        return;
    }
    ui.set_checking(true);
    ui.set_session_status(
        match action {
            Action::Restore => "Restaurando sessão…",
            Action::Login => "Autorize no Spotify. A renovação será salva no cofre.",
            Action::Logout => "Encerrando sessão…",
        }
        .into(),
    );
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = match action {
            Action::Restore => connect(false),
            Action::Login => connect(true),
            Action::Logout => vault().and_then(|entry| match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(None),
                Err(_) => Err("Falha ao remover o login do cofre.".into()),
            }),
        };
        let message = match result {
            Ok(connection) => {
                let online = connection.is_some();
                *shared.lock().unwrap() = connection;
                if online {
                    "Spotify conectado · Librespot"
                } else {
                    "Spotify desconectado"
                }
                .to_owned()
            }
            Err(error) => error.to_string(),
        };
        let connected = shared.lock().unwrap().is_some();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_connected(connected);
            if !connected {
                ui.invoke_clear_library();
            }
            ui.set_session_status(message.into());
            ui.set_checking(false);
        });
    });
}

pub fn attach(ui: &FeatherWindow) -> (Shared, Timer) {
    let shared = Shared::default();
    run(ui, shared.clone(), Action::Restore);
    let state = shared.clone();
    let weak = ui.as_weak();
    ui.on_check_session(move || {
        if let Some(ui) = weak.upgrade() {
            let action = if ui.get_connected() {
                Action::Logout
            } else {
                Action::Login
            };
            run(&ui, state.clone(), action);
        }
    });
    let timer = Timer::default();
    let state = shared.clone();
    let weak = ui.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_secs(3), move || {
        let Some(ui) = weak.upgrade() else { return };
        if !ui.get_busy()
            && ui.get_connected()
            && !ui.get_checking()
            && state
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|c| c.session.is_invalid())
        {
            state.lock().unwrap().take();
            ui.set_connected(false);
            run(&ui, state.clone(), Action::Restore);
        }
    });
    (shared, timer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "login interativo e gravação no cofre"]
    fn login_and_save() -> Result<()> {
        let connection = connect(true)?.ok_or("Sem sessão")?;
        assert!(!connection.session.is_invalid());
        Ok(())
    }
    #[test]
    #[ignore = "requer autorização salva do usuário"]
    fn restore_without_browser() -> Result<()> {
        let connection = connect(false)?.ok_or("Sem sessão salva")?;
        std::thread::sleep(Duration::from_secs(2));
        assert!(!connection.session.is_invalid());
        Ok(())
    }
}
