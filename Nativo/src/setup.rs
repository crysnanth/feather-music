//! Primeira conexão: baixa o Soloist do Spotify, guarda a chave e anuncia o Feather ao celular.
use crate::Result;
use crate::soloist::{EXE, folder, program, quiet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const DOWNLOAD: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
pub const KEYS: &str = "https://developer.spotify.com/dashboard/soloist";

/// O que falta para tocar. Os números são os da tela em feather.slint.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Done = 0,
    Download = 1,
    Key = 2,
    Pair = 3,
}

pub fn pending() -> Step {
    let Some(folder) = folder() else {
        return Step::Download;
    };
    if program(&folder).is_none() {
        Step::Download
    } else if std::fs::read_dir(folder.join("dados")).map_or(true, |mut all| all.next().is_none()) {
        Step::Key
    } else {
        Step::Done
    }
}

pub fn download() -> Result<()> {
    if !cfg!(windows) {
        return Err("O download só funciona no Windows.".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let mut response = agent.get(DOWNLOAD).call()?;
    let body = response.body_mut().with_config().limit(100 << 20);
    install(
        &body.read_to_vec()?,
        &folder().ok_or("Pasta indisponível")?.join("programa"),
    )
}

/// Só troca o programa se a assinatura digital for do Spotify.
fn install(zip: &[u8], target: &Path) -> Result<()> {
    let exe = extract(zip)?;
    std::fs::create_dir_all(target)?;
    let draft = target.join("novo.exe");
    let mut file = std::fs::File::create(&draft)?;
    file.write_all(&exe)?;
    file.sync_all()?;
    drop(file);
    let signer = signer(&draft);
    if signer.as_deref() != Some("Spotify AB") {
        let _ = std::fs::remove_file(&draft);
        return Err("A assinatura do arquivo baixado não é do Spotify.".into());
    }
    std::fs::rename(draft, target.join(EXE))?;
    Ok(())
}

fn extract(zip: &[u8]) -> Result<Vec<u8>> {
    let mut all = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    let mut exe = Vec::new();
    all.by_name("soloist.exe")?
        .take(200 << 20)
        .read_to_end(&mut exe)?;
    Ok(exe)
}

/// Entrega a chave ao Soloist pela entrada padrão, sem passar pela linha de comando.
pub fn save_key(key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Esta chave não parece completa. Copie de novo.".into());
    }
    let folder = folder().ok_or("Pasta indisponível")?;
    let data = folder.join("dados");
    std::fs::create_dir_all(&data)?;
    let mut command = Command::new(program(&folder).ok_or("Baixe o Soloist primeiro.")?);
    command
        .arg("setup-api-key")
        .arg("--data-dir")
        .arg(data)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = quiet(&mut command).spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(format!("{key}\n").as_bytes())?;
    }
    if !child.wait()?.success() {
        return Err("O Soloist não aceitou a chave.".into());
    }
    Ok(())
}

/// Apaga a chave e a conexão guardadas pelo Feather.
#[cfg(windows)]
pub fn forget() {
    if let Some(folder) = folder() {
        for name in ["dados", "cache"] {
            let _ = std::fs::remove_dir_all(folder.join(name));
        }
    }
}

#[cfg(not(windows))]
fn signer(_: &Path) -> Option<String> {
    None
}
/// Nome de quem assinou o arquivo, se o Windows confiar na assinatura.
#[cfg(windows)]
fn signer(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Security::Cryptography::{
        CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
    use windows_sys::Win32::Security::WinTrust::*;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let mut file: WINTRUST_FILE_INFO = std::mem::zeroed();
        file.cbStruct = size_of::<WINTRUST_FILE_INFO>() as u32;
        file.pcwszFilePath = name.as_ptr();
        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.fdwRevocationChecks = WTD_REVOKE_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let trusted =
            WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) == 0;
        let mut signer = None;
        if trusted {
            let state = WTHelperProvDataFromStateData(data.hWVTStateData);
            let chain = if state.is_null() {
                std::ptr::null_mut()
            } else {
                WTHelperGetProvSignerFromChain(state, 0, 0, 0)
            };
            if !chain.is_null() && (*chain).csCertChain > 0 {
                let mut text = [0_u16; 256];
                let size = CertGetNameStringW(
                    (*(*chain).pasCertChain).pCert,
                    CERT_NAME_SIMPLE_DISPLAY_TYPE,
                    0,
                    std::ptr::null(),
                    text.as_mut_ptr(),
                    text.len() as u32,
                ) as usize;
                signer = Some(String::from_utf16_lossy(&text[..size.saturating_sub(1)]));
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast());
        signer
    }
}

#[test]
fn only_the_program_is_extracted() {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, body) in [("LEIA.md", "x"), ("soloist.exe", "programa")] {
        writer.start_file(name, options).unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    let zip = writer.finish().unwrap().into_inner();
    assert_eq!(extract(&zip).unwrap(), b"programa");
    assert!(extract(b"nada").is_err());
    // Sem assinatura do Spotify, nada é instalado.
    let folder = std::env::temp_dir().join(format!("feather-soloist-{}", std::process::id()));
    assert!(install(&zip, &folder).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn incomplete_keys_are_refused() {
    for key in ["", "  ", "duas partes", "chavé"] {
        assert!(save_key(key).unwrap_err().to_string().contains("completa"));
    }
}

#[cfg(windows)]
#[test]
fn system_files_are_not_from_spotify() {
    assert_ne!(
        signer(Path::new(r"C:\Windows\explorer.exe")).as_deref(),
        Some("Spotify AB")
    );
    assert_eq!(signer(&std::env::current_exe().unwrap()), None);
}

#[cfg(windows)]
#[test]
#[ignore = "baixa o Soloist do Spotify"]
fn real_download() {
    let folder = std::env::temp_dir().join("feather-soloist-real");
    // Nenhum outro teste usa esta variável.
    unsafe { std::env::set_var("FEATHER_SOLOIST", &folder) };
    download().unwrap();
    assert!(program(&folder).is_some());
    assert_eq!(pending(), Step::Key);
    std::fs::remove_dir_all(folder).unwrap();
}
