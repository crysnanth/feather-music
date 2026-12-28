//! Atualização do Feather instalado no Windows: baixa a versão nova em segundo plano e a instala ao fechar.
use crate::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/crysnanth/feather-music/releases/latest";
const DOWNLOADS: &str = "https://github.com/crysnanth/feather-music/releases/download/";
const LIMIT: u64 = 50 * 1024 * 1024;
static READY: OnceLock<(String, PathBuf)> = OnceLock::new();

struct Release {
    version: String,
    url: String,
    sha256: String,
}

/// Procura uma versão nova sem atrasar a abertura. Sem internet ou com falha, tenta na próxima vez.
pub fn start() {
    // Só a cópia instalada tem o desinstalador ao lado. A portátil e a de desenvolvimento não mudam sozinhas.
    let installed = std::env::current_exe()
        .is_ok_and(|exe| exe.with_file_name("Desinstalar.exe").exists());
    if installed {
        std::thread::spawn(|| {
            if let Err(e) = download() {
                eprintln!("Atualização: {e}");
            }
        });
    }
}

/// Versão já baixada e conferida, que será instalada ao fechar.
pub fn ready() -> Option<&'static str> {
    READY.get().map(|(version, _)| version.as_str())
}

/// Chame logo antes de sair: o instalador espera este processo terminar.
pub fn install() {
    if let Some((_, path)) = READY.get()
        && let Err(e) = std::process::Command::new(path).arg("/S").spawn()
    {
        eprintln!("Atualização: {e}");
    }
}

fn download() -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .user_agent("feather-music")
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let latest: Value = agent
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_json()?;
    let Some(release) = newer(&latest, env!("CARGO_PKG_VERSION")) else {
        return Ok(());
    };
    let bytes = agent
        .get(&release.url)
        .call()?
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_vec()?;
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if hash != release.sha256 {
        return Err("O arquivo baixado não confere com o publicado.".into());
    }
    let path = std::env::temp_dir().join("Atualizar-Feather-Music.exe");
    let mut file = std::fs::File::create(&path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    let _ = READY.set((release.version, path));
    Ok(())
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|n| n.parse().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

/// Aceita somente o instalador do Feather Music publicado neste repositório, com versão maior e SHA-256.
fn newer(latest: &Value, current: &str) -> Option<Release> {
    let tag = latest["tag_name"].as_str()?;
    let version = tag.strip_prefix("windows-")?;
    if numbers(version)? <= numbers(current)? {
        return None;
    }
    let name = format!("Instalar-Feather-Music-{version}.exe");
    let asset = latest["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == name.as_str())?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    Some(Release {
        version: version.to_owned(),
        url: format!("{DOWNLOADS}{tag}/{name}"),
        sha256: sha256.to_owned(),
    })
}

#[test]
fn only_newer_installers() {
    let release = |tag: &str, name: &str| {
        serde_json::json!({"tag_name": tag, "assets": [
            {"name": "Instalar-Feather-Standalone-0.1.0.exe", "digest": "sha256:00"},
            {"name": name, "digest": "sha256:ab"},
        ]})
    };
    let latest = release("windows-0.18.0", "Instalar-Feather-Music-0.18.0.exe");
    let found = newer(&latest, "0.17.0").unwrap();
    assert_eq!(found.version, "0.18.0");
    assert_eq!(found.sha256, "ab");
    assert_eq!(
        found.url,
        "https://github.com/crysnanth/feather-music/releases/download/windows-0.18.0/Instalar-Feather-Music-0.18.0.exe"
    );
    assert!(newer(&latest, "0.9.0").is_some());
    assert!(newer(&latest, "0.18.0").is_none());
    assert!(newer(&latest, "1.0.0").is_none());
    for tag in ["v0.18.0", "windows-0.18", "windows-0.18.0.1", "windows-../0.18.0"] {
        assert!(newer(&release(tag, "Instalar-Feather-Music-0.18.0.exe"), "0.17.0").is_none());
    }
    assert!(newer(&release("windows-0.18.0", "outro.exe"), "0.17.0").is_none());
    assert!(newer(&serde_json::json!({"message": "Not Found"}), "0.17.0").is_none());
}
