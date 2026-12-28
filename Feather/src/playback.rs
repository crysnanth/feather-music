use crate::Result;
use serde_json::Value;

pub(crate) fn command(allowed: &[String], id: &str, device: &str) -> Result<Value> {
    let (index, id) = id.split_once('/').ok_or("Posição ausente")?;
    let index = index.parse::<usize>()?;
    if device.is_empty() || allowed.get(index).map(String::as_str) != Some(id) {
        return Err("Faixa ou dispositivo indisponível".into());
    }
    let uris: Vec<_> = allowed[index..]
        .iter()
        .take(100)
        .map(|id| format!("spotify:track:{id}"))
        .collect();
    Ok(serde_json::json!({"uris":uris}))
}
#[test]
fn playback_target() {
    let ids = vec!["a".repeat(22), "b".repeat(22), "a".repeat(22)];
    let start = format!("1/{}", ids[1]);
    assert!(command(&ids, &start, "").is_err());
    assert!(command(&ids, "0/unknown", "device").is_err());
    assert!(command(&ids, "99/invalid", "device").is_err());
    assert_eq!(
        command(&ids, &start, "device").unwrap()["uris"],
        serde_json::json!([
            format!("spotify:track:{}", ids[1]),
            format!("spotify:track:{}", ids[2])
        ])
    );
    assert_eq!(
        command(&ids, &format!("2/{}", ids[2]), "device").unwrap()["uris"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

pub(crate) fn mode_params(path: &str) -> Option<(&str, &str)> {
    let pair = path.strip_prefix('/')?.split_once('/')?;
    match pair {
        ("shuffle", "true" | "false") | ("repeat", "off" | "context" | "track") => Some(pair),
        _ => None,
    }
}
#[test]
fn queue_is_capped() {
    let ids = vec!["a".repeat(22); 250];
    let target = format!("50/{}", ids[0]);
    let body = command(&ids, &target, "device").unwrap();
    assert_eq!(body["uris"].as_array().unwrap().len(), 100);
}

#[test]
fn playback_modes() {
    assert_eq!(mode_params("/repeat/context"), Some(("repeat", "context")));
    assert_eq!(mode_params("/shuffle/false"), Some(("shuffle", "false")));
    for path in [
        "/repeat/true",
        "/shuffle/track",
        "/repeat/off&device_id=x",
        "/play/other",
    ] {
        assert!(mode_params(path).is_none())
    }
}
