use crate::auth::{ID, liked_entry, session};
use crate::{Result, ask};
use serde_json::Value;
#[cfg(test)]
use std::time::Duration;
use url::Url;

fn track(row: &Value) -> Option<String> {
    let t = row.get("item").or_else(|| row.get("track")).unwrap_or(row);
    let id = t["id"].as_str()?;
    if t["type"] != "track" || id.len() != 22 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let artists = t["artists"]
        .as_array()?
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let name = t["name"].as_str()?;
    Some(
        format!("{name} — {artists}  https://open.spotify.com/track/{id}")
            .replace(char::is_control, " "),
    )
}
pub(crate) fn tracks(
    agent: &ureq::Agent,
    token: &str,
    path: &str,
    query: Option<&str>,
) -> Result<()> {
    let mut offset = 0;
    loop {
        let mut request = agent
            .get(format!("https://api.spotify.com/v1/{path}"))
            .query("offset", offset.to_string())
            .query("limit", "10");
        if let Some(q) = query {
            request = request.query("type", "track").query("q", q);
        }
        let data: Value = request
            .header("Authorization", format!("Bearer {token}"))
            .call()?
            .body_mut()
            .read_json()?;
        let page = if query.is_some() {
            &data["tracks"]
        } else {
            &data
        };
        let rows = page["items"]
            .as_array()
            .ok_or("Resposta de músicas inesperada")?;
        let mut count = 0;
        for line in rows.iter().filter_map(track) {
            println!("{line}");
            count += 1
        }
        if count == 0 {
            println!("Nenhuma música disponível nesta página.")
        }
        offset += rows.len();
        if rows.is_empty()
            || page["next"].is_null()
            || ask("Digite + para ver mais ou Enter para voltar")? != "+"
        {
            break;
        }
    }
    Ok(())
}

fn playable(view: &str, track: &Value) -> bool {
    view != "list"
        && track["type"] == "track"
        && track["is_playable"] != false
        && track["is_local"] != true
        && track["restrictions"].is_null()
}

// A busca aceita no máximo 10 resultados por consulta. As demais listas aceitam 50.
fn page_limit(view: &str) -> &'static str {
    if view == "search" { "10" } else { "50" }
}

// A última imagem é a menor, suficiente para a miniatura.
fn image(item: &Value) -> Option<&str> {
    let images = item["album"]["images"]
        .as_array()
        .or_else(|| item["images"].as_array())?;
    images.last()?["url"]
        .as_str()
        .filter(|url| url.starts_with("https://"))
}

/// Atualiza as faixas que a página pode tocar: playlists e sugestões não alteram a fila,
/// a primeira página a substitui e as seguintes a completam.
pub(crate) fn update_queue(allowed: &mut Vec<String>, url: &str, page: &str) -> Result<()> {
    let parsed = Url::parse(&format!("http://localhost{url}"))?;
    let args: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
    if args.contains_key("suggest") || args.get("view").is_some_and(|view| view == "list") {
        return Ok(());
    }
    let data: Value = serde_json::from_str(page)?;
    let items = data["items"].as_array().ok_or("items")?;
    if args.get("offset").is_some_and(|offset| offset == "0") {
        allowed.clear();
    }
    allowed.extend(
        items
            .iter()
            .filter(|item| item["playable"] == true)
            .filter_map(|item| item["id"].as_str().map(str::to_owned)),
    );
    Ok(())
}

fn library_path(view: &str) -> Option<String> {
    match view {
        "list" => Some("me/playlists".into()),
        "liked" => Some("me/tracks".into()),
        "search" => Some("search".into()),
        id if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            Some(format!("playlists/{id}/items"))
        }
        _ => None,
    }
}
pub(crate) fn library_page(
    agent: &ureq::Agent,
    cache: &mut [Option<String>; 2],
    url: &str,
) -> Result<String> {
    let parsed = Url::parse(&format!("http://localhost{url}"))?;
    let args: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
    let view = args.get("view").ok_or("view")?.as_ref();
    let cache = &mut cache[usize::from(view == "liked")];
    let path = library_path(view).ok_or("view")?;
    let offset = args.get("offset").ok_or("offset")?.parse::<u32>()?;
    for _ in 0..2 {
        if cache.is_none() && view == "liked" {
            let entry = liked_entry()?;
            // Na abertura automática, não pede uma segunda autorização sem um clique.
            if args.contains_key("auto") && entry.get_password().is_err() {
                return Err("login".into());
            }
            *cache = Some(session(agent, &entry, "user-library-read")?.0);
        } else if cache.is_none() {
            let entry = keyring::Entry::new("Feather Music", ID)?;
            *cache = Some(session(agent, &entry, "playlist-read-private")?.0);
        }
        let token = cache.as_deref().ok_or("login")?;
        let mut request = agent
            .get(format!("https://api.spotify.com/v1/{path}"))
            .query("limit", page_limit(view))
            .query("offset", offset.to_string());
        if view == "search" {
            request = request
                .query("type", "track")
                .query("q", args.get("q").ok_or("q")?.as_ref());
        }
        match request
            .header("Authorization", format!("Bearer {token}"))
            .call()
        {
            Ok(mut response) => {
                let data: Value = response.body_mut().read_json()?;
                let page = if view == "search" {
                    &data["tracks"]
                } else {
                    &data
                };
                let rows = page["items"].as_array().ok_or("items")?;
                let mut items = Vec::new();
                for row in rows {
                    let t = row.get("item").or_else(|| row.get("track")).unwrap_or(row);
                    if view != "list" && t["type"] != "track" {
                        continue;
                    }
                    if let (Some(id), Some(name)) = (t["id"].as_str(), t["name"].as_str()) {
                        if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                            let artists = t["artists"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|a| a["name"].as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            items.push(serde_json::json!({"name":name,"id":id,"artists":artists,"explicit":t["explicit"],"duration":t["duration_ms"],"playable":playable(view,t),"image":image(t)}));
                        }
                    }
                }
                let next = (!rows.is_empty() && !page["next"].is_null())
                    .then(|| offset as usize + rows.len());
                return Ok(serde_json::json!({"items":items,"next":next}).to_string());
            }
            Err(ureq::Error::StatusCode(401)) => *cache = None,
            Err(e) => return Err(e.into()),
        }
    }
    Err("login".into())
}

#[test]
fn sdk_track_sources() {
    use serde_json::json;
    let track = json!({"type":"track"});
    for view in ["search", "liked", "aaaaaaaaaaaaaaaaaaaaaa"] {
        assert!(playable(view, &track));
        assert!(!playable(
            view,
            &json!({"type":"track","is_playable":false})
        ));
        assert!(!playable(view, &json!({"type":"track","is_local":true})));
        assert!(!playable(
            view,
            &json!({"type":"track","restrictions":{"reason":"market"}})
        ));
    }
    assert!(!playable("list", &track));
}

#[test]
fn fila_por_pagina() {
    let page = |id: &str| {
        serde_json::json!({"items":[{"id":id,"playable":true},{"id":"x","playable":false}]})
            .to_string()
    };
    let mut queue = vec!["antiga".to_owned()];
    update_queue(&mut queue, "/library?view=liked&offset=0", &page("a")).unwrap();
    update_queue(&mut queue, "/library?view=liked&offset=50", &page("b")).unwrap();
    assert_eq!(queue, ["a", "b"]);
    update_queue(&mut queue, "/library?view=list&offset=0", &page("c")).unwrap();
    update_queue(
        &mut queue,
        "/library?view=search&q=z&offset=0&suggest=1",
        &page("c"),
    )
    .unwrap();
    assert_eq!(queue, ["a", "b"]);
    update_queue(&mut queue, "/library?view=search&q=z&offset=0", &page("d")).unwrap();
    assert_eq!(queue, ["d"]);
}

#[test]
fn miniaturas() {
    use serde_json::json;
    let images = json!([{"url":"https://i.scdn.co/640"},{"url":"https://i.scdn.co/64"}]);
    assert_eq!(
        image(&json!({"album":{"images":images}})),
        Some("https://i.scdn.co/64")
    );
    assert_eq!(
        image(&json!({"images":images})),
        Some("https://i.scdn.co/64")
    );
    assert_eq!(image(&json!({"images":null})), None);
    assert_eq!(image(&json!({"images":[{"url":"http://exemplo"}]})), None);
}

#[test]
fn faixas() {
    use serde_json::json;
    let t = json!({"id":"a".repeat(22),"type":"track","name":"A\nB","artists":[{"name":"C"},{"name":"D"}]});
    assert!(track(&t).unwrap().starts_with("A B — C, D"));
    assert_eq!(track(&json!({"item":t})), track(&t));
    assert_eq!(track(&json!({"track":t})), track(&t));
    assert_eq!(track(&json!({"item":null})), None);
    assert_eq!(track(&json!({"type":"episode"})), None);
}

#[test]
fn rotas() {
    assert_eq!(library_path("liked").unwrap(), "me/tracks");
    assert!(library_path("../me").is_none());
    assert_eq!(library_path("list").unwrap(), "me/playlists");
    assert_eq!(
        library_path(&"a".repeat(22)).unwrap(),
        format!("playlists/{}/items", "a".repeat(22))
    );
}
#[test]
#[ignore = "consulta a conta local com autorização salva"]
fn biblioteca_real() -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut cache = [None, None];
    let page = |url: &str, cache: &mut [Option<String>; 2]| -> Result<Value> {
        Ok(serde_json::from_str(&library_page(&agent, cache, url)?)?)
    };
    let list = page("/library?view=list&offset=0", &mut cache)?;
    if let Some(id) = list["items"][0]["id"].as_str() {
        assert!(page(&format!("/library?view={id}&offset=0"), &mut cache)?["items"].is_array());
    }
    assert!(page("/library?view=search&q=jazz&offset=0", &mut cache)?["items"].is_array());
    Ok(())
}
