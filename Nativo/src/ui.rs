//! Liga a tela às consultas do Spotify e aos eventos do Soloist.
use crate::api::{self, Job};
use crate::covers::Covers;
use crate::setup::{self, Step};
use crate::soloist::{Event, NAME, Remote, Soloist};
use crate::state::State;
use crate::{FeatherWindow, Item, Result, Update, update};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Quanto tempo a tela de abertura fica visível.
const OPENING: Duration = Duration::from_secs(3);
// Sem volume guardado, começa baixo.
const FIRST_VOLUME: u64 = 20;
// Músicas mostradas em "A seguir". A reprodução segue pela fila inteira.
const NEXT_SHOWN: usize = 3;
// Segundos tocados para uma música contar como ouvida.
const LISTENED: u32 = 30;

thread_local!(static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) });

/// Executa na thread da tela, a partir de qualquer outra.
fn with(task: impl FnOnce(&Rc<App>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let app = APP.with_borrow(Clone::clone);
        if let Some(app) = app {
            task(&app);
        }
    });
}

#[derive(Clone)]
struct Row {
    id: String,
    name: String,
    artists: String,
    time: String,
    image: Option<String>,
    playable: bool,
    pinned: bool,
}

impl Row {
    fn new(item: &Value, list: bool) -> Self {
        let text = |key: &str| item[key].as_str().unwrap_or_default().to_owned();
        let mark = if item["explicit"] == true { " [E]" } else { "" };
        Self {
            id: text("id"),
            name: text("name") + mark,
            artists: text("artists"),
            time: item["duration"]
                .as_f64()
                .filter(|_| !list)
                .map_or(String::new(), clock),
            image: item["image"].as_str().map(str::to_owned),
            playable: list || item["playable"] == true,
            pinned: false,
        }
    }
}

/// Lista que só monta as linhas visíveis. As capas são pedidas nesse momento.
struct Rows {
    rows: RefCell<Vec<Row>>,
    active: RefCell<String>,
    covers: Rc<Covers>,
    size: Cell<u32>,
    notify: ModelNotify,
    // Chamado ao chegar perto do fim da lista.
    end: fn(),
}

impl Rows {
    fn new(covers: &Rc<Covers>, end: fn()) -> Rc<Self> {
        Rc::new(Self {
            rows: RefCell::default(),
            active: RefCell::default(),
            covers: covers.clone(),
            size: Cell::new(40),
            notify: ModelNotify::default(),
            end,
        })
    }
    fn fill(&self, items: &Value, clear: bool) {
        let new = items.as_array().into_iter().flatten();
        let mut rows = self.rows.borrow_mut();
        if clear {
            rows.clear();
        }
        let start = rows.len();
        rows.extend(new.map(|item| Row::new(item, false)));
        let count = rows.len() - start;
        drop(rows);
        if clear {
            self.notify.reset();
        } else {
            self.notify.row_added(start, count);
        }
    }
    fn set(&self, rows: Vec<Row>) {
        self.rows.replace(rows);
        self.notify.reset();
    }
    fn refresh(&self, changed: impl Fn(&Row) -> bool) {
        let found: Vec<_> = {
            let rows = self.rows.borrow();
            let each = rows.iter().enumerate();
            each.filter(|(_, row)| changed(row))
                .map(|(i, _)| i)
                .collect()
        };
        for index in found {
            self.notify.row_changed(index);
        }
    }
    fn mark(&self, id: &str) {
        let old = self.active.replace(id.to_owned());
        if old != id {
            self.refresh(|row| row.id == old || row.id == id);
        }
    }
}

impl Model for Rows {
    type Data = Item;
    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }
    fn row_data(&self, index: usize) -> Option<Item> {
        let rows = self.rows.borrow();
        let row = rows.get(index)?;
        if index + 12 >= rows.len() {
            slint::Timer::single_shot(Duration::ZERO, self.end);
        }
        let cover = row
            .image
            .as_deref()
            .and_then(|url| self.covers.get(url, self.size.get()));
        Some(Item {
            name: (&row.name).into(),
            detail: (&row.artists).into(),
            time: (&row.time).into(),
            covered: cover.is_some(),
            cover: cover.unwrap_or_default(),
            playable: row.playable,
            pinned: row.pinned,
            active: row.id == *self.active.borrow(),
        })
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

/// Sem acentos nem maiúsculas, para "manha" achar "Manhã".
fn plain(text: &str) -> String {
    let base = |c| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        _ => c,
    };
    let lower = text.chars().flat_map(char::to_lowercase);
    // Alguns nomes trazem o acento separado da letra.
    lower
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(base)
        .collect()
}

/// Playlists que combinam com a pesquisa: fixadas, depois as mais ouvidas, depois a ordem do Spotify.
fn arrange(all: &[Row], state: &State, q: &str) -> Vec<Row> {
    let q = plain(q);
    let found = |row: &&Row| {
        let name = plain(&row.name);
        q.split_whitespace().all(|word| name.contains(word))
    };
    let mut rows: Vec<_> = all.iter().filter(found).cloned().collect();
    rows.sort_by_cached_key(|row| {
        let pin = state.pinned(&row.id);
        (pin.unwrap_or(usize::MAX), Reverse(state.plays(&row.id)))
    });
    for row in &mut rows {
        row.pinned = state.pinned(&row.id).is_some();
    }
    rows
}

struct App {
    window: FeatherWindow,
    covers: Rc<Covers>,
    tracks: Rc<Rows>,
    playlists: Rc<Rows>,
    // Todas as playlists, na ordem do Spotify. `playlists` tem só as mostradas.
    lists: RefCell<Vec<Row>>,
    // Música tocando e há quantos segundos, para contar as ouvidas.
    heard: RefCell<(String, u32)>,
    suggestions: Rc<Rows>,
    api: mpsc::Sender<Job>,
    remote: Remote,
    state: Arc<Mutex<State>>,
    // Cada clique recebe um número: a resposta de um clique antigo é descartada.
    turn: Arc<AtomicU64>,
    typed: Arc<AtomicU64>,
    typing: slint::Timer,
    source: RefCell<(String, String)>,
    next: Cell<Option<u64>>,
    more: Cell<Option<u64>>,
    extending: Cell<bool>,
    player: RefCell<Player>,
    ticker: slint::Timer,
    ticks: Cell<u32>,
    soloist: RefCell<Option<Soloist>>,
    // Avisos de um Soloist já substituído são descartados.
    run: Cell<u32>,
    started: Cell<bool>,
    // O Soloist atual já respondeu alguma vez.
    connected: Cell<bool>,
    // Espera a janela parar de se mover para guardar o lugar dela.
    settling: slint::Timer,
    #[cfg(windows)]
    announcement: RefCell<Option<crate::announce::Announcement>>,
    #[cfg(windows)]
    media: std::cell::OnceCell<crate::media::Media>,
}

/// O que o Soloist informou por último, ou a música guardada enquanto ele não toca.
#[derive(Default)]
struct Player {
    // O Soloist é o aparelho em uso, com ou sem música.
    active: bool,
    live: bool,
    playing: bool,
    item: Value,
    saved: Value,
    anchor: f64,
    since: Option<Instant>,
    volume: Option<u64>,
}

impl Player {
    fn id(&self) -> &str {
        let uri = self.item["uri"].as_str().unwrap_or_default();
        uri.strip_prefix("spotify:track:").unwrap_or_default()
    }
    fn duration(&self) -> f64 {
        if self.live {
            self.item["decorations"]["playback"]["duration_ms"].as_f64()
        } else {
            self.saved["duration_ms"].as_f64()
        }
        .unwrap_or(0.0)
    }
    fn position(&self) -> f64 {
        let moved = self
            .since
            .map_or(0.0, |at| at.elapsed().as_secs_f64() * 1000.0);
        (self.anchor + moved).clamp(0.0, self.duration().max(0.0))
    }
    /// `old` desconta o tempo passado desde a marcação, que não é nova nesse caso.
    fn anchor(&mut self, position: &Value, old: bool) {
        let Some(at) = position["position_ms"].as_f64() else {
            return;
        };
        let moving = position["speed"].as_f64().unwrap_or(1.0) > 0.0;
        self.anchor = at;
        self.since = moving.then(Instant::now);
        if old
            && moving
            && let (Some(mark), Ok(now)) = (
                position["timestamp_ms"].as_f64(),
                SystemTime::now().duration_since(UNIX_EPOCH),
            )
        {
            let late = now.as_secs_f64() * 1000.0 - mark;
            if (0.0..self.duration()).contains(&late) {
                self.anchor += late;
            }
        }
    }
}

fn clock(ms: f64) -> String {
    let seconds = (ms / 1000.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Nome, artistas e capa de uma faixa do Soloist, no formato guardado pelo Feather.
fn track(item: &Value) -> Value {
    let data = &item["decorations"];
    let name = |entity: &Value| entity["decorations"]["identity"]["name"].clone();
    let cover = |entity: &Value| {
        let covers = entity["decorations"]["visual_identity"]["cover"].as_array()?;
        let small = covers.iter().find(|cover| cover["size"] == "small");
        let url = small.or(covers.first())?["url"].as_str()?;
        url.starts_with("https://").then(|| url.to_owned())
    };
    let artists: Vec<_> = data["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|creator| json!({"name":name(&creator["entity"])}))
        .collect();
    let explicit = data["playback"]["content_ratings"]
        .as_array()
        .is_some_and(|all| all.iter().any(|rating| rating == "explicit"));
    let uri = item["uri"].as_str().unwrap_or_default();
    let images: Vec<_> = cover(item)
        .or_else(|| cover(&data["parent"]["entity"]))
        .into_iter()
        .map(|url| json!({"url":url}))
        .collect();
    json!({
        "type": "track",
        "id": uri.strip_prefix("spotify:track:"),
        "name": name(item),
        "explicit": explicit,
        "duration_ms": data["playback"]["duration_ms"],
        "artists": artists,
        "album": {"images": images},
    })
}

fn artists(track: &Value) -> String {
    let all = track["artists"].as_array().into_iter().flatten();
    let names: Vec<_> = all.filter_map(|artist| artist["name"].as_str()).collect();
    names.join(", ")
}

fn failure(view: &str, status: u16) -> &'static str {
    match status {
        401 | 403 if view == "liked" => {
            "Acesso às curtidas não confirmado. Tente novamente e confira a autorização."
        }
        401 => "Confira a autorização do Feather no navegador e tente novamente.",
        403 => "O Spotify restringiu esta playlist.",
        404 => "Playlist indisponível.",
        429 => "Muitas consultas. Aguarde e tente novamente.",
        _ => "Não foi possível consultar o Spotify.",
    }
}
fn refusal(status: u16) -> &'static str {
    match status {
        401 => "Controle não autorizado ou expirado. Tente novamente.",
        403 => "O Spotify restringiu a reprodução.",
        404 => "O Soloist não respondeu ao Spotify. Tente novamente.",
        429 => "Aguarde antes de tentar de novo.",
        _ => "Não foi possível iniciar a faixa.",
    }
}

impl App {
    fn job(&self, task: impl FnOnce(&mut api::Api) + Send + 'static) {
        let _ = self.api.send(Box::new(task));
    }
    fn click(&self) -> u64 {
        self.turn.fetch_add(1, Ordering::AcqRel) + 1
    }
    fn say(&self, text: &str) {
        self.window.set_notice(text.into());
    }

    /// Abre com músicas na tela: a última lista tocada, as curtidas, se já autorizadas,
    /// ou a primeira playlist acessível.
    fn start(&self) {
        let (turn, now) = (self.turn.clone(), self.click());
        let state = self.state.lock().unwrap();
        let last = state
            .last()
            .map(|(id, name)| (id.to_owned(), name.unwrap_or("Playlist").to_owned()));
        drop(state);
        self.say("Carregando músicas…");
        self.job(move |api| {
            let lists = api.load("list", 0, "", "");
            let mut options = vec![("liked".to_owned(), "Músicas curtidas".to_owned())];
            let found = lists
                .as_ref()
                .ok()
                .and_then(|page| page["items"].as_array());
            let found: Vec<_> = found
                .into_iter()
                .flatten()
                .filter_map(|item| Some((item["id"].as_str()?, item["name"].as_str()?)))
                .collect();
            for (id, name) in found.iter().take(3) {
                options.push(((*id).into(), (*name).into()));
            }
            if let Some((id, mut name)) = last {
                options.retain(|(view, _)| *view != id);
                // A playlist pode ter mudado de nome.
                if let Some((_, new)) = found.iter().find(|(found, _)| *found == id) {
                    name = (*new).into();
                } else if id == "liked" {
                    name = "Músicas curtidas".into();
                }
                options.insert(0, (id, name));
            }
            with(move |app| app.show_lists(lists, 0));
            for (view, title) in options {
                if turn.load(Ordering::Acquire) != now {
                    return;
                }
                let extra = if view == "liked" { "auto" } else { "" };
                if let Ok(page) = api.load(&view, 0, "", extra) {
                    return with(move |app| app.show(&page, &view, &title, ""));
                }
            }
            with(|app| app.say("Escolha Músicas curtidas ou busque uma música para começar."));
        });
    }

    fn lists(&self, offset: u64) {
        self.window
            .set_side("Carregando… Se solicitado, autorize o Feather no navegador.".into());
        self.fetch_lists(offset);
    }
    fn fetch_lists(&self, offset: u64) {
        self.job(move |api| {
            let page = api.load("list", offset, "", "");
            with(move |app| app.show_lists(page, offset));
        });
    }
    fn show_lists(&self, page: std::result::Result<Value, u16>, offset: u64) {
        // A lista foi recarregada enquanto esta página vinha.
        if offset != 0 && self.more.get() != Some(offset) {
            return;
        }
        let error = match page {
            Ok(page) => {
                let mut lists = self.lists.borrow_mut();
                if offset == 0 {
                    lists.clear();
                }
                let new = page["items"].as_array().into_iter().flatten();
                lists.extend(new.map(|item| Row::new(item, true)));
                self.more.set(page["next"].as_u64());
                // A pesquisa e a ordem precisam de todas as playlists.
                if let Some(offset) = self.more.get() {
                    self.fetch_lists(offset);
                }
                None
            }
            Err(status) => Some(failure("list", status)),
        };
        self.arrange_lists();
        // O botão só aparece para tentar de novo o que faltou.
        self.window
            .set_more_lists(error.is_some() && self.more.get().is_some());
        if let Some(error) = error {
            self.window.set_side(error.into());
        }
    }
    fn arrange_lists(&self) {
        let q = self.window.get_list_query();
        let lists = self.lists.borrow();
        let rows = arrange(&lists, &self.state.lock().unwrap(), &q);
        let text = if lists.is_empty() {
            "Nenhuma playlist na sua conta."
        } else if rows.is_empty() {
            "Nenhuma playlist com esse nome."
        } else {
            ""
        };
        self.playlists.set(rows);
        self.window.set_side(text.into());
    }
    fn pin(&self, index: usize) {
        let id = self
            .playlists
            .rows
            .borrow()
            .get(index)
            .map(|row| row.id.clone());
        let Some(id) = id else {
            return;
        };
        if let Err(e) = self.state.lock().unwrap().pin(&id) {
            eprintln!("Falha ao guardar a playlist fixada: {e}");
        }
        self.arrange_lists();
    }

    /// Mostra uma lista. Com `play`, também toca essa faixa e as seguintes.
    fn browse(&self, view: String, title: String, q: String, play: Option<String>) {
        let (turn, now) = (self.turn.clone(), self.click());
        self.say(if view == "liked" {
            "Carregando curtidas… Se solicitado, autorize o Feather no navegador."
        } else {
            "Carregando músicas…"
        });
        self.job(move |api| {
            if turn.load(Ordering::Acquire) != now {
                return;
            }
            let page = match api.load(&view, 0, &q, "") {
                Ok(page) => page,
                Err(status) => return with(move |app| app.say(failure(&view, status))),
            };
            with(move |app| {
                app.show(&page, &view, &title, &q);
                let index = play.and_then(|id| {
                    let rows = app.tracks.rows.borrow();
                    rows.iter().position(|row| row.id == id)
                });
                if let Some(index) = index {
                    app.play(index);
                }
            });
        });
    }
    fn show(&self, page: &Value, view: &str, title: &str, q: &str) {
        self.source.replace((view.into(), q.into()));
        self.next.set(page["next"].as_u64());
        self.extending.set(false);
        self.window.invoke_scroll_top();
        self.tracks.fill(&page["items"], true);
        self.window.set_heading(title.into());
        self.window.set_liked(view == "liked");
        self.playlists.mark(view);
        let empty = self.tracks.row_count() == 0;
        self.say(if empty {
            "Nenhuma música disponível aqui."
        } else {
            ""
        });
    }
    fn extend(&self) {
        let Some(offset) = self.next.get().filter(|_| !self.extending.get()) else {
            return;
        };
        self.extending.set(true);
        let (turn, now) = (self.turn.clone(), self.turn.load(Ordering::Acquire));
        let (view, q) = self.source.borrow().clone();
        self.job(move |api| {
            // Um clique mais novo vai trocar a lista: esta página não serve mais.
            let page =
                (turn.load(Ordering::Acquire) == now).then(|| api.load(&view, offset, &q, ""));
            with(move |app| {
                if *app.source.borrow() != (view.clone(), q) || app.next.get() != Some(offset) {
                    return;
                }
                match page {
                    Some(Ok(page)) => {
                        app.next.set(page["next"].as_u64());
                        app.tracks.fill(&page["items"], false);
                    }
                    Some(Err(status)) => {
                        app.next.set(None);
                        app.say(failure(&view, status));
                    }
                    None => (),
                }
                app.extending.set(false);
            });
        });
    }

    fn play(&self, index: usize) {
        let (id, position) = {
            let rows = self.tracks.rows.borrow();
            let Some(row) = rows.get(index).filter(|row| row.playable) else {
                return;
            };
            let before = rows[..index].iter().filter(|row| row.playable).count();
            (row.id.clone(), before)
        };
        let view = self.source.borrow().0.clone();
        let title = self.window.get_heading();
        self.say("Preparando o Feather…");
        self.job(move |api| {
            let result = api.play(position, &id, &view, &title);
            with(move |app| app.say(result.err().map_or("", refusal)));
        });
    }

    fn search(&self) {
        self.close_suggestions();
        let q = self.window.get_query().trim().to_owned();
        if !q.is_empty() {
            self.browse("search".into(), format!("Busca por {q}"), q, None);
        }
    }
    fn close_suggestions(&self) {
        self.typing.stop();
        self.typed.fetch_add(1, Ordering::AcqRel);
        self.window.set_highlighted(-1);
        self.suggestions.fill(&Value::Null, true);
    }
    fn suggest(&self) {
        let q = self.window.get_query().trim().to_owned();
        if q.chars().count() < 2 {
            return self.close_suggestions();
        }
        let (typed, now) = (
            self.typed.clone(),
            self.typed.fetch_add(1, Ordering::AcqRel) + 1,
        );
        self.job(move |api| {
            if typed.load(Ordering::Acquire) != now {
                return;
            }
            let page = api.load("search", 0, &q, "suggest");
            with(move |app| {
                if app.typed.load(Ordering::Acquire) != now {
                    return;
                }
                let Ok(mut page) = page else {
                    return app.close_suggestions();
                };
                if let Some(items) = page["items"].as_array_mut() {
                    items.retain(|item| item["playable"] == true);
                    items.truncate(6);
                    for item in items {
                        item["duration"] = Value::Null;
                    }
                }
                app.window.set_highlighted(-1);
                app.suggestions.fill(&page["items"], true);
            });
        });
    }
    fn choose(&self, index: usize) {
        let found = {
            let rows = self.suggestions.rows.borrow();
            rows.get(index)
                .map(|row| (row.id.clone(), row.name.clone()))
        };
        if let Some((id, name)) = found {
            let q = self.window.get_query().trim().to_owned();
            self.close_suggestions();
            self.window.set_query(name.into());
            self.browse("search".into(), format!("Busca por {q}"), q, Some(id));
        }
    }

    /// Mostra o passo que falta na primeira conexão. A biblioteca só abre depois dela.
    fn step(&self, step: Step, error: &str) {
        if step != Step::Done {
            self.mini(false);
        }
        self.window.set_setup_busy(false);
        self.window.set_setup_error(error.into());
        self.window.set_setup(step as i32);
        #[cfg(windows)]
        {
            let soloist = self.soloist.borrow();
            let found = soloist.as_ref().filter(|_| step == Step::Pair);
            if found.is_none() || self.announcement.borrow().is_none() {
                self.announcement.replace(found.map(Soloist::announce));
            }
        }
        if step == Step::Done && !self.started.replace(true) {
            self.start();
        }
    }
    /// Abre o Soloist ou, se algo faltar, o passo correspondente.
    fn launch(&self) {
        self.stop();
        let step = setup::pending();
        if step != Step::Done {
            return self.step(step, "");
        }
        // Quem já tocou antes vê a biblioteca sem esperar o Soloist.
        if self.player.borrow().saved["id"].is_string() {
            self.step(Step::Done, "");
        }
        let run = self.run.get();
        let volume = self.player.borrow().volume.unwrap_or(FIRST_VOLUME);
        let started = Soloist::start(volume, self.remote.clone(), move |event| {
            with(move |app| {
                if app.run.get() == run {
                    match event {
                        Event::Message(event) => {
                            app.connected.set(true);
                            app.event(&event);
                        }
                        Event::Stopped(code) => app.stopped(code),
                    }
                }
            });
        });
        match started {
            Ok(soloist) => drop(self.soloist.replace(Some(soloist))),
            Err(e) => self.step(Step::Download, &format!("O Soloist não abriu: {e}")),
        }
    }
    fn stop(&self) {
        self.run.set(self.run.get() + 1);
        self.connected.set(false);
        #[cfg(windows)]
        self.announcement.take();
        self.soloist.take();
    }
    fn stopped(&self, code: Option<i32>) {
        let mut player = self.player.borrow_mut();
        player.anchor = player.position();
        player.since = None;
        (player.active, player.live) = (false, false);
        drop(player);
        self.window.set_volume_ready(false);
        self.refresh();
        match code {
            Some(10) => self.step(
                Step::Download,
                "Esta versão do Soloist venceu. Baixe a nova para continuar.",
            ),
            Some(_) if !self.connected.get() => self.step(
                Step::Key,
                "O Soloist fechou ao abrir. Confira a chave e salve de novo.",
            ),
            _ => self
                .window
                .set_warning("O Soloist parou. Feche e abra o Feather.".into()),
        }
    }
    /// Botão principal do passo atual.
    fn advance(&self, key: String) {
        let step = self.window.get_setup();
        self.window.set_setup_busy(true);
        self.window.set_setup_error("".into());
        // O Windows não troca um programa aberto.
        self.stop();
        std::thread::spawn(move || {
            let (step, result) = if step == Step::Key as i32 {
                (Step::Key, setup::save_key(&key))
            } else {
                (Step::Download, setup::download())
            };
            let error = result.err().map(|e| e.to_string());
            with(move |app| match error {
                Some(e) => app.step(step, &e),
                None => {
                    app.window.set_setup_busy(false);
                    app.launch();
                }
            });
        });
    }

    fn event(&self, event: &Value) {
        let mut player = self.player.borrow_mut();
        let id = player.id().to_owned();
        let was = (player.live, player.playing);
        if let Some(active) = event["is_active"].as_bool() {
            self.remote.set_active(active);
            if active && !player.active {
                self.remote.send("get_state", Value::Null);
            }
            player.active = active;
        }
        match event["type"].as_str().unwrap_or_default() {
            "auth_state" => {
                let paired = event["logged_in"] == true;
                self.window.set_volume_ready(paired);
                self.window.set_warning("".into());
                if paired || self.window.get_setup() != Step::Pair as i32 {
                    self.step(if paired { Step::Done } else { Step::Pair }, "");
                }
                if paired {
                    self.remote.send("get_state", Value::Null);
                }
            }
            "playback_state" | "playback_changed" | "track_changed" | "position_sync"
            | "volume_changed" | "options_changed" | "device_changed" => {
                if let Some(volume) = event["volume"].as_f64() {
                    player.volume = Some(volume.round().clamp(0.0, 100.0) as u64);
                }
                // Sem o Soloist em uso, a tela continua com a música guardada.
                if !player.active {
                    player.playing = false;
                    player.anchor = player.position();
                    player.since = None;
                } else {
                    if event["item"].is_object() {
                        player.item = event["item"].clone();
                    }
                    if let Some(status) = event["status"].as_str() {
                        let position = player.position();
                        player.playing = matches!(status, "playing" | "buffering");
                        if status != "playing" {
                            player.anchor = position;
                            player.since = None;
                        }
                    }
                    if event["position"].is_object() {
                        player.anchor(&event["position"], event["type"] == "playback_state");
                    }
                    let options = &event["options"];
                    if let Some(shuffle) = options["shuffle"].as_bool() {
                        self.window.set_shuffle(shuffle);
                    }
                    if let Some(repeat) = options["repeat"].as_str() {
                        self.window.set_repeat(match repeat {
                            "context" => 1,
                            "track" => 2,
                            _ => 0,
                        });
                    }
                }
            }
            "queue_changed" => {
                let songs: Vec<SharedString> = event["upcoming"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(NEXT_SHOWN)
                    .map(|entry| {
                        let song = track(&entry["item"]);
                        let name = song["name"].as_str().unwrap_or_default();
                        format!("{name} — {}", artists(&song)).into()
                    })
                    .collect();
                if songs.is_empty() {
                    self.window.set_queue_open(false);
                }
                self.window
                    .set_upcoming(ModelRc::new(VecModel::from(songs)));
            }
            "error" => {
                eprintln!("Soloist: {}", event["message"]);
                self.window
                    .set_warning("O Spotify não conseguiu executar o comando.".into());
            }
            "command_result" => self.window.set_warning("".into()),
            _ => (),
        }
        // Só músicas aparecem no player, como no Feather atual.
        player.live = player.active && !player.id().is_empty();
        if player.live {
            player.saved = track(&player.item);
        }
        let changed = player.id() != id || (player.live, player.playing) != was;
        if player.live && changed {
            self.remote.send("get_queue", Value::Null);
        }
        drop(player);
        self.refresh();
        #[cfg(windows)]
        if changed {
            self.show_media();
        }
        if changed || event["type"] == "volume_changed" {
            self.save();
        }
    }

    #[cfg(windows)]
    fn listen_media(&self) {
        use crate::media::{Key, Media};
        let found = Media::new(crate::window::handle(), |key| {
            with(move |app| {
                let (live, playing) = {
                    let player = app.player.borrow();
                    (player.live, player.playing)
                };
                match key {
                    Key::Play if live && !playing => app.remote.send("play", Value::Null),
                    Key::Pause if live && playing => app.remote.send("pause", Value::Null),
                    Key::Next if live => app.remote.send("skip_next", Value::Null),
                    Key::Previous if live => app.remote.send("skip_prev", Value::Null),
                    _ => (),
                }
            });
        });
        match found {
            Ok(media) => drop(self.media.set(media)),
            Err(e) => eprintln!("Teclas de mídia indisponíveis: {e}"),
        }
    }

    /// Leva a música e o estado ao painel de mídia do Windows.
    #[cfg(windows)]
    fn show_media(&self) {
        let player = self.player.borrow();
        let song = &player.saved;
        if let Some(media) = self.media.get() {
            let shown = media.status(player.live, player.playing).and_then(|()| {
                media.song(
                    song["name"].as_str().unwrap_or_default(),
                    &artists(song),
                    song["album"]["images"][0]["url"].as_str(),
                )
            });
            if let Err(e) = shown {
                eprintln!("Painel de mídia: {e}");
            }
        }
    }

    /// Passa o estado do player para a tela.
    fn refresh(&self) {
        let player = self.player.borrow();
        let window = &self.window;
        let song = &player.saved;
        let known = song["name"].is_string();
        if known {
            let url = song["album"]["images"][0]["url"].as_str();
            let size = (56.0 * window.window().scale_factor()).round() as u32;
            let cover = url.and_then(|url| self.covers.get(url, size));
            let mark = if song["explicit"] == true { " [E]" } else { "" };
            window.set_artists(artists(song).into());
            window.set_now(Item {
                name: format!("{}{mark}", song["name"].as_str().unwrap_or_default()).into(),
                detail: format!("{} · Spotify", artists(song)).into(),
                covered: cover.is_some(),
                cover: cover.unwrap_or_default(),
                playable: true,
                ..Default::default()
            });
        }
        let playing = player.live && player.playing;
        window.set_live(player.live);
        window.set_playing(playing);
        window.set_can_toggle(known);
        window.set_duration(player.duration() as f32);
        window.set_position(player.position() as f32);
        if let Some(volume) = player.volume {
            window.set_volume(volume as f32 / 100.0);
        }
        self.tracks.mark(song["id"].as_str().unwrap_or_default());
        if playing {
            if !self.ticker.running() {
                self.ticker
                    .start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
                        if let Some(app) = APP.with_borrow(Clone::clone) {
                            app.tick();
                        }
                    });
            }
        } else {
            self.ticker.stop();
        }
    }
    fn tick(&self) {
        let window = &self.window;
        // Minimizada, a tela não muda.
        if !window.window().is_minimized() {
            window.set_position(self.player.borrow().position() as f32);
        }
        self.count();
        self.ticks.set(self.ticks.get() + 1);
        if self.ticks.get().is_multiple_of(30) {
            self.save();
        }
    }
    /// Chamado a cada segundo tocado.
    fn count(&self) {
        let player = self.player.borrow();
        let mut heard = self.heard.borrow_mut();
        if heard.0 != player.id() {
            *heard = (player.id().to_owned(), 0);
        }
        heard.1 += 1;
        if heard.1 == LISTENED
            && let Err(e) = self.state.lock().unwrap().listened(&heard.0)
        {
            eprintln!("Falha ao contar a música ouvida: {e}");
        }
    }
    fn save(&self) {
        let player = self.player.borrow();
        let body = json!({
            "volume": player.volume,
            "track": player.saved,
            "position": player.position() as u64,
        });
        if let Err(e) = self.state.lock().unwrap().update(&body.to_string()) {
            eprintln!("Falha ao guardar o volume e a música: {e}");
        }
    }

    /// Troca entre a janela completa e a miniatura.
    fn mini(&self, on: bool) {
        if self.window.get_mini() == on {
            return;
        }
        let window = self.window.window();
        if on {
            self.close_suggestions();
            self.window.set_queue_open(false);
            self.save_window();
            self.window.set_mini(true);
            // Também aplica já a falta de moldura e os limites de tamanho.
            window.set_maximized(false);
            let saved = self.state.lock().unwrap().mini().2;
            crate::window::shrink(window, saved);
        } else {
            self.save_window();
            self.window.set_mini(false);
            window.set_maximized(false);
            let saved = self.state.lock().unwrap().frame();
            crate::window::grow(window, saved);
        }
        let mut state = self.state.lock().unwrap();
        let (_, top, place) = state.mini();
        if let Err(e) = state.set_mini(on, top, place) {
            eprintln!("Falha ao guardar a miniatura: {e}");
        }
    }
    /// Guarda o lugar da janela. Cada modo tem o seu.
    fn save_window(&self) {
        let Some((area, maximized)) = crate::window::area(self.window.window()) else {
            return;
        };
        let mut state = self.state.lock().unwrap();
        let result = if self.window.get_mini() {
            state.set_mini(true, self.window.get_on_top(), Some((area[0], area[1])))
        } else if maximized {
            // Ao deixar de ser maximizada, a janela volta ao tamanho de antes.
            let before = state.frame().map_or(area, |(area, _)| area);
            state.set_frame(before, true)
        } else {
            state.set_frame(area, false)
        };
        if let Err(e) = result {
            eprintln!("Falha ao guardar o lugar da janela: {e}");
        }
    }

    fn toggle(&self) {
        let player = self.player.borrow();
        if player.live {
            let command = if player.playing { "pause" } else { "play" };
            return self.remote.send(command, Value::Null);
        }
        // A música guardada ainda não está no Soloist: o Spotify a inicia de onde parou.
        self.say("Preparando o Feather…");
        self.job(|api| {
            let result = api.resume();
            with(move |app| app.say(result.err().map_or("", refusal)));
        });
    }
    fn cycle_repeat(&self) {
        let (first, second) = match self.window.get_repeat() {
            0 => (("set_repeat_track", false), ("set_repeat_context", true)),
            1 => (("set_repeat_context", false), ("set_repeat_track", true)),
            _ => (("set_repeat_track", false), ("set_repeat_context", false)),
        };
        for (command, enabled) in [first, second] {
            self.remote.send(command, json!({"enabled":enabled}));
        }
    }

    fn connect(self: &Rc<Self>) {
        // Cada ação da tela recebe o aplicativo, sem criar um ciclo de referências.
        macro_rules! on {
            ($event:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = Rc::downgrade(self);
                self.window.$event(move |$($arg),*| {
                    if let Some($app) = weak.upgrade() { $body; }
                });
            }};
        }
        self.window.on_clock(|ms| clock(ms.into()).into());
        on!(on_open_liked, |app| app.browse(
            "liked".into(),
            "Músicas curtidas".into(),
            String::new(),
            None
        ));
        on!(on_open_playlist, |app, index| {
            let found = {
                let rows = app.playlists.rows.borrow();
                rows.get(index as usize)
                    .map(|row| (row.id.clone(), row.name.clone()))
            };
            if let Some((id, name)) = found {
                app.browse(id, name, String::new(), None);
            }
        });
        on!(on_pin_playlist, |app, index| app.pin(index as usize));
        on!(on_filter_lists, |app| {
            // Sem playlists, a mensagem de carregamento ou de erro continua.
            if !app.lists.borrow().is_empty() {
                app.arrange_lists();
            }
        });
        on!(on_reload_lists, |app| app.lists(0));
        on!(
            on_load_more_lists,
            |app| if let Some(offset) = app.more.get() {
                app.lists(offset)
            }
        );
        on!(on_play, |app, index| app.play(index as usize));
        on!(on_search, |app| app.search());
        on!(on_choose, |app, index| app.choose(index as usize));
        on!(on_close_suggestions, |app| app.close_suggestions());
        on!(on_typed, |app| app.typing.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(300),
            || if let Some(app) = APP.with_borrow(Clone::clone) {
                app.suggest()
            }
        ));
        on!(on_toggle, |app| app.toggle());
        on!(on_previous, |app| app.remote.send("skip_prev", Value::Null));
        on!(on_next, |app| app.remote.send("skip_next", Value::Null));
        on!(on_toggle_shuffle, |app| app.remote.send(
            "set_shuffle",
            json!({"enabled":!app.window.get_shuffle()})
        ));
        on!(on_cycle_repeat, |app| app.cycle_repeat());
        on!(on_seek, |app, value| {
            let mut player = app.player.borrow_mut();
            let target = (f64::from(value) * player.duration() - 1.0).max(0.0) as u64;
            // A barra fica no lugar escolhido enquanto o Soloist não responde.
            player.anchor = target as f64;
            player.since = player.playing.then(Instant::now);
            drop(player);
            app.window.set_position(target as f32);
            app.remote.send("seek", json!({"position_ms":target}));
        });
        on!(on_set_volume, |app, value| {
            let volume = (value * 100.0).round() as u64;
            app.player.borrow_mut().volume = Some(volume);
            app.window.set_volume(volume as f32 / 100.0);
            app.remote.send("set_volume", json!({"volume":volume}));
            app.save();
        });
        on!(on_setup_main, |app, key| app.advance(key.into()));
        on!(on_setup_link, |_app| drop(webbrowser::open(setup::KEYS)));
        on!(on_setup_skip, |app| {
            app.step(Step::Done, "");
            app.window
                .set_warning("Conexão pendente: as músicas ainda não tocam.".into());
        });
        on!(on_set_mini_mode, |app, on| app.mini(on));
        on!(on_toggle_on_top, |app| {
            app.window.set_on_top(!app.window.get_on_top());
            app.save_window();
        });
        on!(on_download_update, |_app| if cfg!(feature = "demo") {
            demo_download();
        } else {
            update::download(updated);
        });
        on!(on_restart, |app| {
            update::reopen();
            app.save_window();
            drop(slint::quit_event_loop());
        });
        on!(on_disconnect, |app| {
            app.save_window();
            drop(slint::quit_event_loop());
        });
        let weak = Rc::downgrade(self);
        self.window.window().on_close_requested(move || {
            if let Some(app) = weak.upgrade() {
                app.save_window();
            }
            slint::CloseRequestResponse::HideWindow
        });
        let weak = Rc::downgrade(self);
        crate::window::on_change(self.window.window(), move || {
            if let Some(app) = weak.upgrade() {
                app.settling.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(500),
                    || {
                        if let Some(app) = APP.with_borrow(Clone::clone) {
                            app.save_window();
                        }
                    },
                );
            }
        });
    }
}

/// Mostra a etapa da atualização ao lado da versão.
fn updated(status: update::Status) {
    with(move |app| {
        let window = &app.window;
        window.set_update(match status {
            update::Status::Current => Update::None,
            update::Status::Available(version) => {
                window.set_new_version(version.into());
                Update::Available
            }
            update::Status::Downloading(percent) => {
                let size = (20.0 * window.window().scale_factor()).round() as u32;
                window.set_update_percent(percent.into());
                window.set_update_ring(ring(percent, size));
                Update::Downloading
            }
            update::Status::Failed => Update::Failed,
            update::Status::Ready => Update::Ready,
        });
    });
}

/// Sem internet: o primeiro download falha no meio e o segundo termina.
fn demo_download() {
    static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let end = if FAILED.fetch_xor(true, Ordering::Relaxed) {
        (100, update::Status::Ready)
    } else {
        (40, update::Status::Failed)
    };
    std::thread::spawn(move || {
        for percent in 0..=end.0 {
            updated(update::Status::Downloading(percent));
            std::thread::sleep(Duration::from_millis(40));
        }
        updated(end.1);
    });
}

/// Círculo de progresso, que começa no topo e segue o relógio. O `Path` do Slint pediria mais bibliotecas.
fn ring(percent: u8, size: u32) -> slint::Image {
    let mut pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
    let middle = size as f32 / 2.0;
    let (radius, half) = (middle * 0.78, middle * 0.13);
    for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = (i as u32 % size) as f32 + 0.5 - middle;
        let y = (i as u32 / size) as f32 + 0.5 - middle;
        let edge = (half + 0.5 - (x.hypot(y) - radius).abs()).clamp(0.0, 1.0);
        let turn = (x.atan2(-y) / std::f32::consts::TAU).rem_euclid(1.0);
        let [r, g, b] = if turn * 100.0 < percent.into() {
            [0xa2, 0xe7, 0xc9]
        } else {
            [0x35, 0x49, 0x4d]
        };
        *pixel = slint::Rgba8Pixel::new(r, g, b, (edge * 255.0) as u8);
    }
    slint::Image::from_rgba8(pixels)
}

/// Com a janela aberta, confere se o lugar guardado ainda está em um monitor.
fn restore_window() {
    let Some(app) = APP.with_borrow(Clone::clone) else {
        return;
    };
    let window = app.window.window();
    if !crate::window::opened(window) {
        return slint::Timer::single_shot(Duration::from_millis(20), restore_window);
    }
    let (place, frame) = {
        let state = app.state.lock().unwrap();
        (state.mini().2, state.frame())
    };
    if app.window.get_mini() {
        crate::window::shrink(window, place);
    } else if let Some(frame) = frame {
        crate::window::rescue(window, frame);
    }
}

pub fn run() -> Result<()> {
    let window = FeatherWindow::new()?;
    let covers = Rc::new(Covers::new(|key, pixels| {
        with(move |app| {
            let url = key.0.clone();
            app.covers.insert(key, pixels);
            for rows in [&app.tracks, &app.playlists, &app.suggestions] {
                rows.refresh(|row| row.image.as_ref() == Some(&url));
            }
            app.refresh();
        });
    }));
    let state = Arc::new(Mutex::new(State::load()));
    let remote = Remote::default();
    let saved: Value = serde_json::from_str(&state.lock().unwrap().page())?;
    let volume = saved["volume"].as_u64().unwrap_or(FIRST_VOLUME);
    let app = Rc::new(App {
        tracks: Rows::new(&covers, || {
            if let Some(app) = APP.with_borrow(Clone::clone) {
                app.extend();
            }
        }),
        playlists: Rows::new(&covers, || ()),
        lists: RefCell::default(),
        heard: RefCell::default(),
        suggestions: Rows::new(&covers, || ()),
        covers,
        api: api::start(remote.clone(), state.clone()),
        remote,
        state,
        turn: Arc::default(),
        typed: Arc::default(),
        typing: slint::Timer::default(),
        source: RefCell::default(),
        next: Cell::default(),
        more: Cell::default(),
        extending: Cell::default(),
        player: RefCell::new(Player {
            saved: saved["track"].clone(),
            anchor: saved["position"].as_f64().unwrap_or(0.0),
            volume: Some(volume),
            ..Default::default()
        }),
        ticker: slint::Timer::default(),
        ticks: Cell::default(),
        soloist: RefCell::default(),
        run: Cell::default(),
        started: Cell::default(),
        connected: Cell::default(),
        settling: slint::Timer::default(),
        #[cfg(windows)]
        announcement: RefCell::default(),
        #[cfg(windows)]
        media: std::cell::OnceCell::new(),
        window,
    });
    app.window.set_tracks(ModelRc::from(
        app.tracks.clone() as Rc<dyn Model<Data = Item>>
    ));
    app.window.set_playlists(ModelRc::from(
        app.playlists.clone() as Rc<dyn Model<Data = Item>>
    ));
    app.window.set_suggestions(ModelRc::from(
        app.suggestions.clone() as Rc<dyn Model<Data = Item>>
    ));
    app.connect();
    APP.set(Some(app.clone()));
    let (mini, on_top, place) = app.state.lock().unwrap().mini();
    let frame = app.state.lock().unwrap().frame();
    app.window.set_on_top(on_top);
    // A primeira conexão precisa da janela completa.
    if mini && setup::pending() == Step::Done {
        app.window.set_mini(true);
        crate::window::shrink(app.window.window(), place);
    } else if frame.is_some() {
        crate::window::grow(app.window.window(), frame);
    }
    app.window.set_device(NAME.into());
    app.window.set_version(env!("CARGO_PKG_VERSION").into());
    if cfg!(feature = "demo") {
        updated(update::Status::Available("9.9.9".into()));
    } else if update::installed() {
        update::watch(env!("CARGO_PKG_VERSION"), updated);
    }
    #[cfg(windows)]
    let tray = crate::tray::Tray::new();
    slint::Timer::single_shot(Duration::from_millis(1), || {
        if let Some(app) = APP.with_borrow(Clone::clone) {
            // A escala da tela e o identificador só existem com a janela aberta.
            let size = (40.0 * app.window.window().scale_factor()).round() as u32;
            for rows in [&app.tracks, &app.playlists, &app.suggestions] {
                rows.size.set(size);
            }
            crate::window::remember(app.window.window());
            restore_window();
            #[cfg(windows)]
            app.listen_media();
            // A abertura fica visível para dar tempo de ler a versão. A biblioteca carrega por trás.
            slint::Timer::single_shot(OPENING, || {
                if let Some(app) = APP.with_borrow(Clone::clone) {
                    app.window.set_ready(true);
                }
            });
            app.refresh();
            app.launch();
        }
    });
    app.window.run()?;
    app.save();
    #[cfg(windows)]
    drop(tray);
    app.stop();
    APP.set(None);
    Ok(())
}

#[test]
fn soloist_track() {
    let cover =
        json!([{"url":"https://i/large","size":"large"},{"url":"https://i/small","size":"small"}]);
    let item = json!({"uri":"spotify:track:abc","entity_type":"track","decorations":{
        "identity":{"name":"Vento"},
        "parent":{"entity":{"decorations":{"visual_identity":{"cover":cover}}}},
        "creators":[{"entity":{"decorations":{"identity":{"name":"Ana"}}}},{"entity":{"decorations":{"identity":{"name":"Trio"}}}}],
        "playback":{"duration_ms":65000,"content_ratings":["explicit"]}}});
    let song = track(&item);
    assert_eq!(
        (&song["id"], &song["name"]),
        (&json!("abc"), &json!("Vento"))
    );
    assert_eq!(song["album"]["images"][0]["url"], "https://i/small");
    assert_eq!(artists(&song), "Ana, Trio");
    assert_eq!(
        (&song["explicit"], &song["duration_ms"]),
        (&json!(true), &json!(65000))
    );
    assert_eq!(clock(65_999.0), "1:05");
}

#[test]
fn position_follows_the_anchor() {
    let mut player = Player {
        live: true,
        item: json!({"uri":"spotify:track:abc","decorations":{"playback":{"duration_ms":60000}}}),
        ..Default::default()
    };
    player.anchor(&json!({"position_ms":30000,"speed":0.0}), true);
    assert_eq!(player.position(), 30000.0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    player.anchor(
        &json!({"position_ms":1000,"timestamp_ms":now - 5000,"speed":1.0}),
        true,
    );
    assert!((6000.0..7000.0).contains(&player.position()));
    // Um relógio muito diferente não pode levar a música ao fim.
    player.anchor(
        &json!({"position_ms":1000,"timestamp_ms":1,"speed":1.0}),
        true,
    );
    assert!(player.position() < 2000.0);
}

#[test]
fn playlists_in_order() {
    let id = |letter: &str| letter.repeat(22);
    let all: Vec<_> = [
        ("a", "Treino"),
        ("b", "Manhã tranquila"),
        ("c", "Rock"),
        ("d", "MANHA\u{303} DE AÇÃO"),
    ]
    .iter()
    .map(|(letter, name)| Row::new(&json!({"id":id(letter),"name":name}), true))
    .collect();
    let mut state = State::open(None);
    let names = |state: &State, q: &str| -> String {
        let rows = arrange(&all, state, q);
        rows.iter().map(|row| &row.id[..1]).collect()
    };
    assert_eq!(names(&state, ""), "abcd");
    assert_eq!(names(&state, " manha "), "bd");
    assert_eq!(names(&state, "acao manhã"), "d");
    assert_eq!(names(&state, "jazz"), "");
    let song = id("z");
    let queue = json!({"uris":[format!("spotify:track:{song}")]});
    for (list, times) in [("c", 2), ("b", 1), ("d", 1)] {
        state.queue(&queue, Some(&id(list))).unwrap();
        for _ in 0..times {
            state.listened(&song).unwrap();
        }
    }
    assert_eq!(names(&state, ""), "cbda");
    // Fixadas vêm primeiro, mesmo menos ouvidas.
    state.pin(&id("a")).unwrap();
    assert_eq!(names(&state, ""), "acbd");
    state.pin(&id("a")).unwrap();
    assert_eq!(names(&state, ""), "cbda");
}
