//! Login do Spotify: uma só permissão no navegador vale para as playlists, as curtidas e o controle.
use crate::Result;
use crate::auth::{ID, control_entry, credentials, exchange, forget, liked_entry};
use crate::spotify::renew;
use keyring::Entry;

const SCOPE: &str = "playlist-read-private user-library-read user-modify-playback-state";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Access {
    Lists = 0,
    Liked = 1,
    Control = 2,
}

/// Acessos em uso. Até a 0.24, cada permissão tinha o seu login, que continua valendo se estiver salvo.
#[derive(Default)]
pub struct Logins {
    all: Option<String>,
    old: [Option<String>; 3],
}

pub fn entry() -> Result<Entry> {
    Ok(Entry::new("Feather Login", ID)?)
}

/// Login salvo pelas versões até a 0.24.
fn old_entry(access: Access) -> Result<Entry> {
    match access {
        Access::Lists => Ok(Entry::new("Feather Music", ID)?),
        Access::Liked => liked_entry(),
        Access::Control => control_entry(),
    }
}

/// Renova um login salvo. Sem login, ou se ele foi revogado, não devolve nada.
fn saved(agent: &ureq::Agent, entry: &Entry) -> Result<Option<String>> {
    let Ok(refresh) = entry.get_password() else {
        return Ok(None);
    };
    match renew(agent, &refresh)? {
        Some(data) => credentials(entry, &data, true).map(Some),
        None => forget(entry).map(|()| None),
    }
}

impl Logins {
    /// Com `auto`, não abre o navegador.
    pub fn token(&mut self, agent: &ureq::Agent, access: Access, auto: bool) -> Result<String> {
        self.choose(
            access,
            |old| match old {
                Some(access) => saved(agent, &old_entry(access)?),
                None => saved(agent, &entry()?),
            },
            || {
                if auto {
                    return Err("login".into());
                }
                credentials(&entry()?, &exchange(agent, SCOPE)?, true)
            },
        )
    }

    /// Ordem: acesso em uso, login único salvo, login antigo salvo e, por último, o navegador.
    fn choose(
        &mut self,
        access: Access,
        mut saved: impl FnMut(Option<Access>) -> Result<Option<String>>,
        ask: impl FnOnce() -> Result<String>,
    ) -> Result<String> {
        let old = &mut self.old[access as usize];
        if let Some(token) = self.all.as_ref().or(old.as_ref()) {
            return Ok(token.clone());
        }
        let token = if let Some(token) = saved(None)? {
            token
        } else if let Some(token) = saved(Some(access))? {
            *old = Some(token.clone());
            return Ok(token);
        } else {
            ask()?
        };
        self.all = Some(token.clone());
        Ok(token)
    }

    /// Descarta o acesso recusado pelo Spotify. Informa se havia um.
    pub fn expire(&mut self, access: Access) -> bool {
        self.all
            .take()
            .or_else(|| self.old[access as usize].take())
            .is_some()
    }
}

#[cfg(test)]
const ALL: [Access; 3] = [Access::Lists, Access::Liked, Access::Control];

/// Idas ao navegador para usar tudo, com estes logins antigos salvos.
#[cfg(test)]
fn visits(old: &[Access]) -> u32 {
    let mut logins = Logins::default();
    let mut visits = 0;
    for access in ALL {
        let saved = |entry: Option<Access>| {
            let found = entry.is_some_and(|access| old.contains(&access));
            Ok(found.then(|| "antigo".to_owned()))
        };
        let ask = || {
            visits += 1;
            Ok("novo".to_owned())
        };
        logins.choose(access, saved, ask).unwrap();
    }
    visits
}

#[test]
fn one_permission_is_enough() {
    assert_eq!(visits(&[]), 1);
    for access in ALL {
        assert_eq!(visits(&[access]), 1);
    }
    // Quem já salvou os três logins não volta ao navegador.
    assert_eq!(visits(&ALL), 0);
}

#[test]
fn saved_login_replaces_the_expired_one() {
    let mut logins = Logins::default();
    let refuse = || Err("navegador".into());
    let none = |_| Ok(None);
    assert!(logins.choose(Access::Liked, none, refuse).is_err());
    assert!(!logins.expire(Access::Liked));
    let only = |entry: Option<Access>| Ok(entry.is_none().then(|| "único".to_owned()));
    for access in ALL {
        assert_eq!(logins.choose(access, only, refuse).unwrap(), "único");
    }
    assert!(logins.expire(Access::Control));
    assert!(logins.choose(Access::Lists, none, refuse).is_err());
}
