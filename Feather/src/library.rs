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
pub(crate) fn tracks(agent: &ureq::Agent, token: &str, path: &str, query: Option<&str>) -> Result<()> {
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
    view != "list" && track["type"] == "track"
        && track["is_playable"] != false && track["is_local"] != true
        && track["restrictions"].is_null()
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
pub(crate) fn library_page(agent: &ureq::Agent, cache: &mut [Option<String>; 2], url: &str) -> Result<String> {
    let parsed = Url::parse(&format!("http://localhost{url}"))?;
    let args: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
    let view = args.get("view").ok_or("view")?.as_ref();
    let cache = &mut cache[usize::from(view == "liked")];
    let path = library_path(view).ok_or("view")?;
    let offset = args.get("offset").ok_or("offset")?.parse::<u32>()?;
    for _ in 0..2 {
        if cache.is_none() && view == "liked" {
            *cache = Some(session(agent, &liked_entry()?, "user-library-read")?.0);
        } else if cache.is_none() {
            let entry = keyring::Entry::new("Feather Music", ID)?;
            *cache = Some(session(agent, &entry, "playlist-read-private")?.0);
        }
        let token = cache.as_deref().ok_or("login")?;
        let mut request = agent
            .get(format!("https://api.spotify.com/v1/{path}"))
            .query("limit", "10")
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
                            items.push(serde_json::json!({"name":name,"id":id,"artists":artists,"explicit":t["explicit"],"duration":t["duration_ms"],"playable":playable(view,t)}));
                        }
                    }
                }
                return Ok(serde_json::json!({"items":items,"more":!rows.is_empty()&&!page["next"].is_null()}).to_string());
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
        assert!(!playable(view, &json!({"type":"track","is_playable":false})));
        assert!(!playable(view, &json!({"type":"track","is_local":true})));
        assert!(!playable(view, &json!({"type":"track","restrictions":{"reason":"market"}})));
    }
    assert!(!playable("list", &track));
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
