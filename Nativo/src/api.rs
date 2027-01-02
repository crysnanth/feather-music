//! Consultas à Web API do Spotify, uma por vez, em uma thread própria.
use crate::library::{expired, fetch_page, update_queue};
use crate::login::{Access, Logins};
use crate::playback::command;
use crate::soloist::Remote;
use crate::state::State;
use serde_json::Value;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Job = Box<dyn FnOnce(&mut Api) + Send>;

pub struct Api {
    agent: ureq::Agent,
    logins: Logins,
    allowed: Vec<String>,
    remote: Remote,
    state: Arc<Mutex<State>>,
}

pub fn start(remote: Remote, state: Arc<Mutex<State>>) -> mpsc::Sender<Job> {
    let (sender, receiver) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        let mut api = Api {
            agent: ureq::Agent::config_builder()
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(20)))
                .build()
                .into(),
            logins: Logins::default(),
            allowed: Vec::new(),
            remote,
            state,
        };
        for job in receiver {
            job(&mut api);
        }
    });
    sender
}

/// Código HTTP da falha. 401 também indica login ausente ou recusado.
fn status(error: &Error) -> u16 {
    match error.downcast_ref::<ureq::Error>() {
        Some(ureq::Error::StatusCode(code)) => *code,
        Some(_) => 502,
        None => 401,
    }
}

impl Api {
    /// `extra` aceita `auto`, que não pede login, e `suggest`, que não muda a fila.
    pub fn load(&mut self, view: &str, offset: u64, q: &str, extra: &str) -> Result<Value, u16> {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([("view", view), ("offset", &offset.to_string()), ("q", q)])
            .extend_pairs((!extra.is_empty()).then_some((extra, "1")))
            .finish();
        let path = format!("/library?{query}");
        let page = if cfg!(feature = "demo") {
            Ok(demo(view, offset))
        } else {
            self.page(view, extra == "auto", &path)
        };
        page.and_then(|page| {
            update_queue(&mut self.allowed, &path, &page)?;
            Ok(serde_json::from_str(&page)?)
        })
        .map_err(|e| status(&e))
    }

    fn page(&mut self, view: &str, auto: bool, path: &str) -> crate::Result<String> {
        let access = if view == "liked" {
            Access::Liked
        } else {
            Access::Lists
        };
        for _ in 0..2 {
            let token = self.logins.token(&self.agent, access, auto)?;
            match fetch_page(&self.agent, &token, path) {
                Err(e) if expired(&*e) => {
                    self.logins.expire(access);
                }
                page => return page,
            }
        }
        Err("login".into())
    }

    /// Toca a faixa e as seguintes da lista carregada, que é `view`.
    pub fn play(&mut self, index: usize, id: &str, view: &str, title: &str) -> Result<(), u16> {
        let body =
            command(&self.allowed, &format!("{index}/{id}"), "soloist").map_err(|_| 404_u16)?;
        self.put(&body, Some(view))?;
        if let Err(e) = self.state.lock().unwrap().played(view, title) {
            eprintln!("Falha ao guardar a última lista: {e}");
        }
        Ok(())
    }

    /// Retoma a última música de onde parou.
    pub fn resume(&mut self) -> Result<(), u16> {
        let body = self.state.lock().unwrap().resume().map_err(|_| 404_u16)?;
        self.put(&body, None)
    }

    fn put(&mut self, body: &Value, origin: Option<&str>) -> Result<(), u16> {
        if !self.remote.activate() {
            return Err(404);
        }
        let mut result = Err(404);
        for _ in 0..4 {
            result = self.request(body);
            match result {
                Err(401) if self.logins.expire(Access::Control) => (),
                // O Spotify pode demorar a reconhecer o aparelho recém-ativado.
                Err(404) => std::thread::sleep(Duration::from_millis(700)),
                _ => break,
            }
        }
        if result.is_ok()
            && let Err(e) = self.state.lock().unwrap().queue(body, origin)
        {
            eprintln!("Falha ao guardar a fila: {e}");
        }
        result
    }

    fn request(&mut self, body: &Value) -> Result<(), u16> {
        if cfg!(feature = "demo") {
            self.remote
                .send("play", serde_json::json!({"uri":body["uris"][0]}));
            return Ok(());
        }
        let token = self
            .logins
            .token(&self.agent, Access::Control, false)
            .map_err(|e| status(&e))?;
        // Sem device_id, o comando vai para o aparelho em uso, que é o Soloist.
        self.agent
            .put("https://api.spotify.com/v1/me/player/play")
            .header("Authorization", format!("Bearer {token}"))
            .send_json(body)
            .map(drop)
            .map_err(|e| status(&e.into()))
    }
}

fn demo(view: &str, offset: u64) -> String {
    let names = if view == "list" {
        [
            "Manhã tranquila",
            "Treino",
            "Foco no trabalho",
            "Viagem de carro",
            "Rock nacional",
            "Descobertas de dezembro e janeiro",
        ]
    } else {
        [
            "Luz de janeiro",
            "Caminho do mar",
            "Vento leve",
            "Segunda pele",
            "Noite clara",
            "Rua das flores",
        ]
    };
    let artists = ["Ana Exemplo", "Banda Modelo", "Trio Amostra"];
    let total = if view == "list" { 9 } else { 50 };
    let items: Vec<_> = (offset..offset + total)
        .map(|i| {
            let n = i as usize;
            serde_json::json!({
                "id": format!("{}{n:019}", if view == "list" { "lis" } else { &view[..3] }),
                "name": names[n % names.len()],
                "artists": if view == "list" { "" } else { artists[n % 3] },
                "explicit": n % 6 == 3,
                "duration": 150_000 + i * 7000,
                "playable": n % 9 != 6,
                "image": (n % 9 != 5).then(|| format!("demo:{}", (n as u32 % 40 + 1).wrapping_mul(0x9e37_79b1))),
            })
        })
        .collect();
    let last = if view == "list" { total } else { 500 };
    let next = (offset < last).then_some(offset + total);
    serde_json::json!({"items":items,"next":next}).to_string()
}
