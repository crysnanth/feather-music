use crate::{
    FeatherWindow, Result, Track,
    playback::{Queue, Song},
    session,
};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

fn parse_tracks(data: &Value) -> Result<Vec<Song>> {
    let items = data["items"]
        .as_array()
        .ok_or("Resposta inesperada do Spotify.")?;
    Ok(items
        .iter()
        .filter_map(|row| {
            let track = row.get("item").or_else(|| row.get("track")).unwrap_or(row);
            Song::from_spotify(track)
        })
        .collect())
}

const LIMIT: usize = 10;

#[derive(Clone, Debug)]
enum View {
    Liked,
    Playlists,
    Playlist(String, String),
    Search(String),
}

fn valid_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl View {
    fn url(&self, offset: usize) -> Result<url::Url> {
        let path = match self {
            Self::Liked => "me/tracks".to_owned(),
            Self::Playlists => "me/playlists".to_owned(),
            Self::Playlist(id, _) if valid_id(id) => format!("playlists/{id}/items"),
            Self::Playlist(..) => return Err("Playlist inválida.".into()),
            Self::Search(q) if q.trim().is_empty() => {
                return Err("Digite o nome da música ou artista.".into());
            }
            Self::Search(_) if offset > 1000 - LIMIT => return Err("Fim dos resultados.".into()),
            Self::Search(_) => "search".to_owned(),
        };
        let mut url = url::Url::parse(&format!("https://api.spotify.com/v1/{path}"))?;
        url.query_pairs_mut()
            .append_pair("limit", &LIMIT.to_string())
            .append_pair("offset", &offset.to_string());
        if let Self::Search(q) = self {
            url.query_pairs_mut()
                .append_pair("type", "track")
                .append_pair("q", q.trim());
        }
        Ok(url)
    }

    fn title(&self) -> String {
        match self {
            Self::Liked => "Músicas curtidas".into(),
            Self::Playlists => "Minhas playlists".into(),
            Self::Playlist(_, name) => name.clone(),
            Self::Search(q) => format!("Busca por “{q}”"),
        }
    }
}

struct Page {
    rows: Vec<Song>,
    next: bool,
}

fn parse(view: &View, offset: usize, data: &Value) -> Result<Page> {
    let data = if matches!(view, View::Search(_)) {
        &data["tracks"]
    } else {
        data
    };
    let rows = if matches!(view, View::Playlists) {
        data["items"]
            .as_array()
            .ok_or("Lista inválida.")?
            .iter()
            .filter_map(|p| {
                let id = p["id"].as_str().filter(|id| valid_id(id))?;
                Some(Song {
                    title: p["name"].as_str()?.to_owned(),
                    artist: p["owner"]["display_name"]
                        .as_str()
                        .unwrap_or("Playlist")
                        .to_owned(),
                    spotify_id: Some(id.to_owned()),
                })
            })
            .collect()
    } else {
        parse_tracks(data)?
    };
    let next =
        data["next"].is_string() && (!matches!(view, View::Search(_)) || offset + LIMIT < 1000);
    Ok(Page { rows, next })
}

fn fetch(shared: &session::Shared, view: &View, offset: usize) -> Result<Page> {
    let url = view.url(offset)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .into();
    for attempt in 0..2 {
        let access = shared
            .lock()
            .unwrap()
            .as_ref()
            .ok_or("Entre no Spotify para consultar sua biblioteca.")?
            .access
            .clone();
        let mut response = agent
            .get(url.as_str())
            .header("Authorization", format!("Bearer {access}"))
            .call()
            .map_err(|_| "Não foi possível acessar o Spotify.")?;
        match response.status().as_u16() {
            200 => return parse(view, offset, &response.body_mut().read_json()?),
            401 if attempt == 0 => {
                let new = session::refresh_access()?;
                shared
                    .lock()
                    .unwrap()
                    .as_mut()
                    .ok_or("Sessão encerrada.")?
                    .access = new;
            }
            401 => return Err("Autorização expirada. Entre novamente.".into()),
            403 | 404 if matches!(view, View::Playlist(..)) => {
                return Err("O Spotify não liberou o conteúdo desta playlist.".into());
            }
            403 => {
                return Err(
                    "Sem permissão de leitura. Saia e entre novamente para autorizar.".into(),
                );
            }
            429 => {
                return Err(
                    "Limite de consultas atingido. Aguarde antes de tentar novamente.".into(),
                );
            }
            status => return Err(format!("Consulta recusada pelo Spotify (HTTP {status}).").into()),
        }
    }
    unreachable!()
}

#[derive(Default)]
struct Library {
    view: Option<View>,
    offset: usize,
    list_offset: usize,
    playlists: Vec<(String, String)>,
    queue: Queue,
}

fn load(
    ui: &FeatherWindow,
    shared: session::Shared,
    state: Arc<Mutex<Library>>,
    view: View,
    offset: usize,
) {
    if ui.get_busy() || ui.get_checking() {
        return;
    }
    ui.set_busy(true);
    ui.set_message("Consultando o Spotify…".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = fetch(&shared, &view, offset);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_busy(false);
            let page = match result {
                Ok(page) => page,
                Err(e) => {
                    ui.set_message(e.to_string().into());
                    return;
                }
            };
            let mut state = state.lock().unwrap();
            let list = matches!(view, View::Playlists);
            let tracks = page
                .rows
                .iter()
                .map(|song| Track {
                    title: song.title.as_str().into(),
                    artist: song.artist.as_str().into(),
                    available: song.spotify_id.is_some(),
                })
                .collect::<Vec<_>>();
            if list {
                state.list_offset = offset;
                state.playlists = page
                    .rows
                    .iter()
                    .filter_map(|p| Some((p.spotify_id.clone()?, p.title.clone())))
                    .collect();
                state.queue.replace(Vec::new());
            } else {
                state.queue.replace(page.rows);
            }
            ui.set_message(format!("{}  ·  Página {}", view.title(), offset / LIMIT + 1).into());
            ui.set_is_list(list);
            ui.set_inside_playlist(matches!(view, View::Playlist(..)));
            ui.set_has_previous(offset > 0);
            ui.set_has_next(page.next);
            ui.set_selected(-1);
            ui.set_queue_size(0);
            ui.set_tracks(ModelRc::new(slint::VecModel::from(tracks)));
            state.view = Some(view);
            state.offset = offset;
        });
    });
}

pub fn attach(window: &FeatherWindow, shared: session::Shared) {
    let state = Arc::new(Mutex::new(Library::default()));
    let weak = window.as_weak();
    let reset = state.clone();
    window.on_clear_library(move || {
        *reset.lock().unwrap() = Library::default();
        if let Some(ui) = weak.upgrade() {
            ui.set_tracks(ModelRc::default());
            ui.set_queue_size(0);
            ui.set_has_next(false);
            ui.set_has_previous(false);
            ui.set_inside_playlist(false);
            ui.set_query("".into());
            ui.set_message("Entre para consultar sua biblioteca.".into());
        }
    });
    let weak = window.as_weak();
    let nav = state.clone();
    let account = shared.clone();
    window.on_browse(move |command| {
        let Some(ui) = weak.upgrade() else { return };
        let s = nav.lock().unwrap();
        let (view, offset) = match command.as_str() {
            "liked" => (View::Liked, 0),
            "lists" => (
                View::Playlists,
                if ui.get_inside_playlist() {
                    s.list_offset
                } else {
                    0
                },
            ),
            "search" => (View::Search(ui.get_query().trim().to_owned()), 0),
            "prev" | "next" => {
                let Some(v) = s.view.clone() else { return };
                (
                    v,
                    if command == "prev" {
                        s.offset.saturating_sub(LIMIT)
                    } else {
                        s.offset + LIMIT
                    },
                )
            }
            _ => return,
        };
        drop(s);
        load(&ui, account.clone(), nav.clone(), view, offset);
    });
    let weak = window.as_weak();
    window.on_choose(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(i) = usize::try_from(index) else {
            return;
        };
        let mut s = state.lock().unwrap();
        if ui.get_is_list() {
            let Some((id, name)) = s.playlists.get(i).cloned() else {
                return;
            };
            drop(s);
            load(
                &ui,
                shared.clone(),
                state.clone(),
                View::Playlist(id, name),
                0,
            );
        } else if s.queue.select(i).is_some() {
            ui.set_selected(index);
            ui.set_queue_size(s.queue.upcoming().count() as i32);
        }
    });
}

#[test]
fn search_query_and_paging() {
    let view = View::Search("  Canção & rock + jazz  ".into());
    let url = view.url(10).unwrap();
    let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(params["q"], "Canção & rock + jazz");
    assert_eq!(params["offset"], "10");
    assert_eq!(params["type"], "track");
    assert!(view.url(1000).is_err());
    assert!(View::Search(" ".into()).url(0).is_err());
    let json = serde_json::json!({"tracks":{"next":"next","items":[
        {"type":"track","name":"A","artists":[{"name":"B"}]}
    ]}});
    let page = parse(&view, 0, &json).unwrap();
    assert!(page.next);
    assert_eq!(page.rows[0].title, "A");
    assert!(!parse(&view, 990, &json).unwrap().next);
}

#[test]
fn playlists_skip_bad_ids_and_support_private_owners() {
    let json = serde_json::json!({"items":[null,{"name":"bad","id":"../bad"},{"name":"Mix","id":"a".repeat(22)}]});
    let page = parse(&View::Playlists, 0, &json).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].title, "Mix");
    assert!(
        View::Playlist("../bad".into(), String::new())
            .url(0)
            .is_err()
    );
}

#[test]
#[ignore = "consulta somente metadados na conta autorizada"]
fn live_library() -> Result<()> {
    let shared = Arc::new(Mutex::new(session::connect(false)?));
    for view in [View::Liked, View::Playlists, View::Search("piano".into())] {
        let page = fetch(&shared, &view, 0)?;
        println!("{}: {} registros", view.title(), page.rows.len());
        if page.next {
            let next = fetch(&shared, &view, LIMIT)?;
            assert!(next.rows.len() <= LIMIT);
            println!("Segunda página: {} registros", next.rows.len());
        }
        if matches!(view, View::Playlists)
            && let Some(p) = page.rows.first()
        {
            let list = View::Playlist(p.spotify_id.clone().unwrap(), String::new());
            println!(
                "Itens da playlist: {}",
                fetch(&shared, &list, 0)?.rows.len()
            );
        }
    }
    Ok(())
}

#[test]
fn reads_both_spotify_formats_and_skips_unavailable_tracks() {
    let data = serde_json::json!({"items":[{"track":null},
        {"track":{"type":"track","name":"A","artists":[{"name":"X"},{"name":"Y"}]}},
        {"item":{"type":"track","name":"B","artists":[{"name":"Z"}]}}]});
    assert_eq!(
        parse_tracks(&data)
            .unwrap()
            .into_iter()
            .map(|s| (s.title, s.artist))
            .collect::<Vec<_>>(),
        [("A".into(), "X, Y".into()), ("B".into(), "Z".into())]
    );
}

#[test]
fn distinguishes_empty_library_from_invalid_response() {
    assert!(
        parse_tracks(&serde_json::json!({"items":[]}))
            .unwrap()
            .is_empty()
    );
    assert!(parse_tracks(&Value::Null).is_err());
}
