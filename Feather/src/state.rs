//! Último volume e última música, guardados em um arquivo local para a próxima abertura.
use crate::Result;
use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) struct State {
    path: Option<PathBuf>,
    data: Value,
}

fn file() -> Option<PathBuf> {
    #[cfg(windows)]
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(crate::DATA.0);
    #[cfg(not(windows))]
    let folder = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?
        .join(crate::DATA.1);
    Some(folder.join("estado.json"))
}

fn is_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl State {
    pub(crate) fn load() -> Self {
        Self::open(file())
    }

    // Um arquivo ausente ou danificado equivale à primeira abertura.
    pub(crate) fn open(path: Option<PathBuf>) -> Self {
        let data = path
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|text| serde_json::from_slice(&text).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        Self { path, data }
    }

    /// O que a página precisa para se restaurar, sem a fila.
    pub(crate) fn page(&self) -> String {
        json!({
            "volume": self.data["volume"],
            "track": self.data["track"],
            "position": self.data["position"],
        })
        .to_string()
    }

    /// Junta o que a página enviou ao que já estava guardado.
    pub(crate) fn update(&mut self, body: &str) -> Result<()> {
        let new: Value = serde_json::from_str(body)?;
        let mut data = self.data.clone();
        if let Some(volume) = new["volume"].as_u64().filter(|volume| *volume <= 100) {
            data["volume"] = volume.into();
        }
        if new["track"]["id"].as_str().is_some_and(is_id) {
            data["track"] = new["track"].clone();
            data["position"] = new["position"].as_u64().unwrap_or(0).into();
        }
        self.save(data)
    }

    /// Guarda a fila enviada ao Spotify, para a música voltar com as seguintes.
    /// `origin` é a lista de onde ela saiu. Retomar a mesma fila mantém a origem.
    pub(crate) fn queue(&mut self, command: &Value, origin: Option<&str>) -> Result<()> {
        let mut data = self.data.clone();
        if origin.is_some() || data["queue"] != command["uris"] {
            data["origin"] = origin.into();
        }
        data["queue"] = command["uris"].clone();
        self.save(data)
    }

    /// Guarda a última lista tocada, que volta à tela na próxima abertura. A busca não conta.
    #[allow(dead_code)]
    pub(crate) fn played(&mut self, list: &str, name: &str) -> Result<()> {
        if list != "liked" && !is_id(list) {
            return Ok(());
        }
        let mut data = self.data.clone();
        data["last"] = json!({"id":list,"name":name});
        self.save(data)
    }

    /// Última lista tocada e seu nome. Até a 0.21.0, só a origem da fila era guardada.
    #[allow(dead_code)]
    pub(crate) fn last(&self) -> Option<(&str, Option<&str>)> {
        let last = &self.data["last"];
        let id = last["id"].as_str().or(self.data["origin"].as_str())?;
        (id == "liked" || is_id(id)).then_some((id, last["name"].as_str()))
    }

    /// Comando que retoma a última música de onde parou.
    pub(crate) fn resume(&self) -> Result<Value> {
        let id = self.data["track"]["id"]
            .as_str()
            .filter(|id| is_id(id))
            .ok_or("Nenhuma música guardada")?;
        let uri = format!("spotify:track:{id}");
        let position = self.data["position"].as_u64().unwrap_or(0);
        let found = self.data["queue"]
            .as_array()
            .and_then(|queue| Some((queue, queue.iter().position(|item| *item == uri)?)));
        // Uma música iniciada em outro aparelho não está na fila e volta sozinha.
        Ok(match found {
            Some((queue, index)) => {
                json!({"uris":queue,"offset":{"position":index},"position_ms":position})
            }
            None => json!({"uris":[uri],"position_ms":position}),
        })
    }

    /// Conta uma música ouvida para a playlist de onde a fila saiu.
    #[allow(dead_code)]
    pub(crate) fn listened(&mut self, id: &str) -> Result<()> {
        let uri = format!("spotify:track:{id}");
        let queue = self.data["queue"].as_array();
        // Uma música iniciada em outro aparelho não veio desta fila.
        let known = queue.is_some_and(|queue| queue.iter().any(|item| *item == uri));
        let Some(origin) = self.data["origin"].as_str().filter(|id| known && is_id(id)) else {
            return Ok(());
        };
        let mut data = self.data.clone();
        if !data["plays"].is_object() {
            data["plays"] = json!({});
        }
        data["plays"][origin] = (self.plays(origin) + 1).into();
        self.save(data)
    }

    /// Músicas ouvidas no Feather a partir desta playlist.
    #[allow(dead_code)]
    pub(crate) fn plays(&self, list: &str) -> u64 {
        self.data["plays"][list].as_u64().unwrap_or(0)
    }

    /// Lugar da playlist entre as fixadas, na ordem em que foram fixadas.
    #[allow(dead_code)]
    pub(crate) fn pinned(&self, list: &str) -> Option<usize> {
        let pins = self.data["pins"].as_array()?;
        pins.iter().position(|id| id == list)
    }

    /// Fixa a playlist ou, se já estiver fixada, solta.
    #[allow(dead_code)]
    pub(crate) fn pin(&mut self, list: &str) -> Result<()> {
        let mut data = self.data.clone();
        let mut pins = data["pins"].as_array().cloned().unwrap_or_default();
        match self.pinned(list) {
            Some(index) => drop(pins.remove(index)),
            None => pins.push(list.into()),
        }
        data["pins"] = pins.into();
        self.save(data)
    }

    /// Última miniatura: se estava aberta, se fica por cima das janelas e o lugar na tela.
    #[allow(dead_code)]
    pub(crate) fn mini(&self) -> (bool, bool, Option<(i32, i32)>) {
        let mini = &self.data["mini"];
        let place = |key: &str| i32::try_from(mini[key].as_i64()?).ok();
        (
            mini["on"] == true,
            mini["top"] != false,
            place("x").zip(place("y")),
        )
    }

    #[allow(dead_code)]
    pub(crate) fn set_mini(
        &mut self,
        on: bool,
        top: bool,
        place: Option<(i32, i32)>,
    ) -> Result<()> {
        let (x, y) = place.unzip();
        let mut data = self.data.clone();
        data["mini"] = json!({"on":on,"top":top,"x":x,"y":y});
        self.save(data)
    }

    /// Janela completa: lugar, tamanho e se estava maximizada.
    #[allow(dead_code)]
    pub(crate) fn frame(&self) -> Option<([i32; 4], bool)> {
        let frame = &self.data["window"];
        let number = |key: &str| i32::try_from(frame[key].as_i64()?).ok();
        let bounds = [number("x")?, number("y")?, number("w")?, number("h")?];
        (bounds[2] > 0 && bounds[3] > 0).then_some((bounds, frame["max"] == true))
    }

    #[allow(dead_code)]
    pub(crate) fn set_frame(&mut self, [x, y, w, h]: [i32; 4], maximized: bool) -> Result<()> {
        let mut data = self.data.clone();
        data["window"] = json!({"x":x,"y":y,"w":w,"h":h,"max":maximized});
        self.save(data)
    }

    // A troca de nome evita um arquivo pela metade se o programa for interrompido.
    fn save(&mut self, data: Value) -> Result<()> {
        if data == self.data {
            return Ok(());
        }
        self.data = data;
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let draft = path.with_extension("tmp");
        std::fs::write(&draft, self.data.to_string())?;
        std::fs::rename(draft, path)?;
        Ok(())
    }
}

/// Apaga a última música junto com os logins.
pub(crate) fn forget() -> Result<()> {
    match file().map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[test]
fn state_survives_reopening() {
    let folder = std::env::temp_dir().join(format!("feather-estado-{}", std::process::id()));
    let path = folder.join("estado.json");
    let (a, b) = ("a".repeat(22), "b".repeat(22));
    let mut state = State::open(Some(path.clone()));
    assert!(state.resume().is_err());
    assert_eq!(
        state.page(),
        r#"{"position":null,"track":null,"volume":null}"#
    );
    let uris = [&a, &b].map(|id| format!("spotify:track:{id}"));
    state.queue(&json!({"uris":uris}), None).unwrap();
    state
        .update(&json!({"volume":35,"track":{"id":b,"name":"Teste"},"position":65000}).to_string())
        .unwrap();
    // Valores inválidos ou ausentes não apagam os anteriores.
    state
        .update(r#"{"volume":101,"track":{"id":"../x"},"position":1}"#)
        .unwrap();
    state.update("{}").unwrap();
    assert!(state.update("").is_err());

    let mut state = State::open(Some(path.clone()));
    let page: Value = serde_json::from_str(&state.page()).unwrap();
    assert_eq!(page["volume"], 35);
    assert_eq!(page["track"]["name"], "Teste");
    assert!(page.get("queue").is_none());
    assert_eq!(
        state.resume().unwrap(),
        json!({"uris":uris,"offset":{"position":1},"position_ms":65000})
    );
    let other = "c".repeat(22);
    state
        .update(&json!({"track":{"id":other},"position":5}).to_string())
        .unwrap();
    assert_eq!(
        state.resume().unwrap(),
        json!({"uris":[format!("spotify:track:{other}")],"position_ms":5})
    );
    std::fs::write(&path, "{\"volume\":").unwrap();
    assert!(State::open(Some(path)).resume().is_err());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn last_list_played() {
    let (old, list) = ("a".repeat(22), "b".repeat(22));
    let mut state = State::open(None);
    assert_eq!(state.last(), None);
    state.queue(&json!({"uris":[]}), Some("search")).unwrap();
    assert_eq!(state.last(), None);
    state.queue(&json!({"uris":[]}), Some(&old)).unwrap();
    assert_eq!(state.last(), Some((old.as_str(), None)));
    state.played(&list, "Treino").unwrap();
    state.played("search", "Busca por jazz").unwrap();
    assert_eq!(state.last(), Some((list.as_str(), Some("Treino"))));
    state.played("liked", "Músicas curtidas").unwrap();
    assert_eq!(state.last(), Some(("liked", Some("Músicas curtidas"))));
}

#[test]
fn full_window() {
    let mut state = State::open(None);
    assert_eq!(state.frame(), None);
    state.set_frame([-300, 40, 900, 600], true).unwrap();
    assert_eq!(state.frame(), Some(([-300, 40, 900, 600], true)));
    state.set_frame([0, 0, 0, 600], false).unwrap();
    assert_eq!(state.frame(), None);
}

#[test]
fn mini_player() {
    let mut state = State::open(None);
    assert_eq!(state.mini(), (false, true, None));
    // Um monitor à esquerda do principal tem coordenadas negativas.
    state.set_mini(true, false, Some((-300, 40))).unwrap();
    assert_eq!(state.mini(), (true, false, Some((-300, 40))));
    state.data["mini"] = json!({"on":1,"x":1e20,"y":5});
    assert_eq!(state.mini(), (false, true, None));
}

#[test]
fn playlists_by_use() {
    let (list, song, other) = ("l".repeat(22), "a".repeat(22), "b".repeat(22));
    let mut state = State::open(None);
    let queue = json!({"uris":[format!("spotify:track:{song}")]});
    state.queue(&queue, Some(&list)).unwrap();
    state.listened(&song).unwrap();
    state.listened(&other).unwrap();
    assert_eq!(state.plays(&list), 1);
    // Retomar a mesma fila mantém a origem. Outra fila sem origem a apaga.
    state.queue(&queue, None).unwrap();
    state.listened(&song).unwrap();
    assert_eq!(state.plays(&list), 2);
    let single = json!({"uris":[format!("spotify:track:{other}")]});
    state.queue(&single, None).unwrap();
    state.listened(&other).unwrap();
    state.queue(&single, Some("liked")).unwrap();
    state.listened(&other).unwrap();
    assert_eq!(state.plays(&list), 2);

    state.pin(&list).unwrap();
    state.pin(&other).unwrap();
    assert_eq!((state.pinned(&list), state.pinned(&other)), (Some(0), Some(1)));
    state.pin(&list).unwrap();
    assert_eq!((state.pinned(&list), state.pinned(&other)), (None, Some(0)));
}
