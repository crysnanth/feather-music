//! Atualização do Feather instalado no Windows: procura a versão nova, baixa e instala ao fechar.
use crate::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/crysnanth/feather-music/releases/latest";
const DOWNLOADS: &str = "https://github.com/crysnanth/feather-music/releases/download/";
const LIMIT: u64 = 50 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(60 * 60);
// Sem internet, procura de novo mais cedo.
const RETRY: Duration = Duration::from_secs(5 * 60);
// Um download sem receber nada por este tempo falhou.
const STALL: Duration = Duration::from_secs(20);
static READY: OnceLock<(String, PathBuf)> = OnceLock::new();
static REOPEN: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<(Status, Option<Release>)> = Mutex::new((Status::Current, None));

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Current,
    Available(String),
    /// Porcentagem baixada.
    Downloading(u8),
    Failed,
    Ready,
}

#[derive(Clone, Debug)]
struct Release {
    version: String,
    url: String,
    sha256: String,
    size: u64,
}

/// Só a cópia instalada tem o desinstalador ao lado. A portátil e a de desenvolvimento não se atualizam.
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("Desinstalar.exe").exists())
}

/// Baixa a versão nova sem perguntar. Sem internet ou com falha, tenta na próxima abertura.
pub fn start() {
    if installed() {
        std::thread::spawn(|| {
            let result = check(env!("CARGO_PKG_VERSION")).and_then(|found| match found {
                Some(release) => fetch(&release, |_| ()),
                None => Ok(()),
            });
            if let Err(e) = result {
                eprintln!("Atualização: {e}");
            }
        });
    }
}

/// Procura versões novas enquanto o programa está aberto, sem baixar nada.
pub fn watch(current: &'static str, changed: fn(Status)) {
    std::thread::spawn(move || {
        while READY.get().is_none() {
            let wait = match check(current) {
                Ok(found) => {
                    let mut state = STATE.lock().unwrap();
                    if let Some(status) = offer(&state.0, state.1.as_ref(), found.as_ref()) {
                        *state = (status.clone(), found);
                        changed(status);
                    }
                    INTERVAL
                }
                Err(e) => {
                    eprintln!("Atualização: {e}");
                    RETRY
                }
            };
            std::thread::sleep(wait);
        }
    });
}

/// O que mostrar depois de uma procura, ou None se nada muda.
fn offer(status: &Status, old: Option<&Release>, found: Option<&Release>) -> Option<Status> {
    // Um download em andamento ou pronto segue até o fim.
    if matches!(status, Status::Downloading(_) | Status::Ready)
        || old.map(|r| &r.version) == found.map(|r| &r.version)
    {
        return None;
    }
    Some(found.map_or(Status::Current, |r| Status::Available(r.version.clone())))
}

/// Baixa a versão encontrada, a pedido da pessoa.
pub fn download(changed: fn(Status)) {
    let set = move |status: Status| {
        STATE.lock().unwrap().0 = status.clone();
        changed(status);
    };
    let release = {
        let state = STATE.lock().unwrap();
        match &*state {
            (Status::Available(_) | Status::Failed, Some(release)) => release.clone(),
            _ => return,
        }
    };
    set(Status::Downloading(0));
    std::thread::spawn(move || {
        let result = fetch(&release, |percent| set(Status::Downloading(percent)));
        set(match result {
            Ok(()) => Status::Ready,
            Err(e) => {
                eprintln!("Atualização: {e}");
                Status::Failed
            }
        });
    });
}

/// Versão já baixada e conferida, que será instalada ao fechar.
pub fn ready() -> Option<&'static str> {
    READY.get().map(|(version, _)| version.as_str())
}

/// Faz o instalador abrir o programa de novo. Feche o programa em seguida.
pub fn reopen() {
    REOPEN.store(true, Ordering::Relaxed);
}

/// Chame logo antes de sair: o instalador espera este processo terminar.
pub fn install() {
    let Some((_, path)) = READY.get() else {
        return;
    };
    let reopen = REOPEN.load(Ordering::Relaxed);
    let mut installer = std::process::Command::new(path);
    installer.arg("/S");
    if reopen {
        installer.arg("/ABRIR");
    }
    if let Err(e) = installer.spawn() {
        eprintln!("Atualização: {e}");
        // A pessoa pediu para reiniciar: sem o instalador, volta a versão atual.
        if reopen && let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .user_agent("feather-music")
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into()
}

fn check(current: &str) -> Result<Option<Release>> {
    let latest: Value = agent()
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_json()?;
    Ok(newer(&latest, current))
}

fn fetch(release: &Release, progress: impl FnMut(u8)) -> Result<()> {
    let (sender, chunks) = mpsc::channel();
    let url = release.url.clone();
    // Lê em outra thread para perceber quando a internet para no meio.
    std::thread::spawn(move || {
        let read = || -> Result<()> {
            let mut body = agent().get(&url).call()?.into_body().into_reader();
            let mut buffer = [0; 32 * 1024];
            loop {
                let count = body.read(&mut buffer)?;
                if count == 0 || sender.send(Ok(buffer[..count].to_vec())).is_err() {
                    return Ok(());
                }
            }
        };
        if let Err(e) = read() {
            let _ = sender.send(Err(e));
        }
    });
    let bytes = collect(&chunks, release, STALL, progress)?;
    let path = std::env::temp_dir().join("Atualizar-Feather-Music.exe");
    let mut file = std::fs::File::create(&path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    let _ = READY.set((release.version.clone(), path));
    Ok(())
}

/// Junta os pedaços, informa a porcentagem e confere o arquivo.
fn collect(
    chunks: &mpsc::Receiver<Result<Vec<u8>>>,
    release: &Release,
    stall: Duration,
    mut progress: impl FnMut(u8),
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut last = 0;
    loop {
        match chunks.recv_timeout(stall) {
            Ok(chunk) => bytes.extend(chunk?),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => return Err("O download parou.".into()),
        }
        let count = bytes.len() as u64;
        if count > release.size {
            return Err("O arquivo baixado é maior que o publicado.".into());
        }
        let percent = (count * 100 / release.size) as u8;
        if percent != last {
            last = percent;
            progress(percent);
        }
    }
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if hash != release.sha256 {
        return Err("O arquivo baixado não confere com o publicado.".into());
    }
    Ok(bytes)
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
    let size = asset["size"].as_u64().filter(|s| (1..=LIMIT).contains(s))?;
    Some(Release {
        version: version.to_owned(),
        url: format!("{DOWNLOADS}{tag}/{name}"),
        sha256: sha256.to_owned(),
        size,
    })
}

#[test]
fn only_newer_installers() {
    let release = |tag: &str, name: &str| {
        serde_json::json!({"tag_name": tag, "assets": [
            {"name": "Instalar-Feather-Standalone-0.1.0.exe", "digest": "sha256:00"},
            {"name": name, "digest": "sha256:ab", "size": 9},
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
    let first = release("windows-1.0.0", "Instalar-Feather-Music-1.0.0.exe");
    assert_eq!(newer(&first, "0.25.0").unwrap().version, "1.0.0");
    for tag in [
        "v0.18.0",
        "windows-0.18",
        "windows-0.18.0.1",
        "windows-../0.18.0",
    ] {
        assert!(newer(&release(tag, "Instalar-Feather-Music-0.18.0.exe"), "0.17.0").is_none());
    }
    assert!(newer(&release("windows-0.18.0", "outro.exe"), "0.17.0").is_none());
    assert!(newer(&serde_json::json!({"message": "Not Found"}), "0.17.0").is_none());
}

#[test]
fn downloads_report_progress_and_are_checked() {
    let release = |size| Release {
        version: "0.18.0".into(),
        url: String::new(),
        // SHA-256 de "abcd".
        sha256: "88d4266fd4e6338d13b845fcf289579d209c897823b9217da3e161936f031589".into(),
        size,
    };
    let run = |chunks: Vec<Result<Vec<u8>>>, size| {
        let (sender, receiver) = mpsc::channel();
        chunks.into_iter().for_each(|c| sender.send(c).unwrap());
        drop(sender);
        let mut seen = Vec::new();
        let result = collect(&receiver, &release(size), STALL, |p| seen.push(p));
        (result.ok(), seen)
    };
    let whole = || vec![Ok(b"a".to_vec()), Ok(b"bcd".to_vec())];
    assert_eq!(run(whole(), 4), (Some(b"abcd".to_vec()), vec![25, 100]));
    assert_eq!(run(whole(), 3).0, None);
    assert_eq!(run(vec![Ok(b"abc".to_vec())], 4).0, None);
    assert_eq!(run(vec![Ok(b"a".to_vec()), Err("caiu".into())], 4).0, None);
    // A conexão continua aberta, mas nada chega.
    let (_sender, receiver) = mpsc::channel();
    assert!(collect(&receiver, &release(4), Duration::from_millis(10), |_| ()).is_err());
}

#[test]
fn checks_keep_what_the_person_started() {
    let release = |version: &str| Release {
        version: version.into(),
        url: String::new(),
        sha256: String::new(),
        size: 1,
    };
    let (a, b) = (release("0.18.0"), release("0.19.0"));
    let available = |v: &str| Some(Status::Available(v.into()));
    assert_eq!(offer(&Status::Current, None, None), None);
    assert_eq!(offer(&Status::Current, None, Some(&a)), available("0.18.0"));
    assert_eq!(offer(&Status::Failed, Some(&a), Some(&a)), None);
    assert_eq!(
        offer(&Status::Failed, Some(&a), Some(&b)),
        available("0.19.0")
    );
    assert_eq!(offer(&Status::Downloading(5), Some(&a), Some(&b)), None);
    assert_eq!(offer(&Status::Ready, Some(&a), Some(&b)), None);
}

#[test]
#[ignore = "baixa um instalador publicado"]
fn published_installer() {
    let release = Release {
        version: "0.23.0".into(),
        url: format!("{DOWNLOADS}windows-0.23.0/Instalar-Feather-Music-0.23.0.exe"),
        sha256: "26f224a16ae5a9c27b78e6017b27b61dc652c7e0126a343b035086a58396bb87".into(),
        size: 5_257_052,
    };
    let mut seen = Vec::new();
    fetch(&release, |percent| seen.push(percent)).unwrap();
    println!("{seen:?}");
    assert!(seen.is_sorted() && seen.len() > 5 && seen.last() == Some(&100));
    assert_eq!(ready(), Some("0.23.0"));
}
