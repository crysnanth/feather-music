//! Processo do Spotify Soloist e a conversa com ele por WebSocket local.
use crate::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const EXE: &str = if cfg!(windows) {
    "soloist.exe"
} else {
    "soloist"
};

/// Nome na lista de aparelhos do Spotify.
pub const NAME: &str = "Feather Music";

#[derive(Clone, Default)]
pub struct Remote {
    stream: Arc<Mutex<Option<TcpStream>>>,
    active: Arc<AtomicBool>,
}

impl Remote {
    pub fn send(&self, command: &str, fields: Value) {
        let mut message = json!({"type":"command","command":command});
        if let (Some(all), Value::Object(fields)) = (message.as_object_mut(), fields) {
            all.extend(fields);
        }
        self.write(1, message.to_string().as_bytes());
    }
    fn write(&self, opcode: u8, body: &[u8]) {
        let mut mask = [0; 4];
        let _ = getrandom::fill(&mut mask);
        let mut stream = self.stream.lock().unwrap();
        if let Some(open) = stream.as_mut()
            && open.write_all(&frame(opcode, body, mask)).is_err()
        {
            *stream = None;
        }
    }
    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Release);
    }
    /// Torna o Soloist o aparelho em uso. Sem isso, a música iria para o celular.
    pub fn activate(&self) -> bool {
        if self.active.load(Ordering::Acquire) {
            return true;
        }
        self.send("activate", Value::Null);
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            if self.active.load(Ordering::Acquire) {
                return true;
            }
        }
        false
    }
}

pub enum Event {
    Message(Value),
    /// O Soloist parou. O código existe se o processo terminou sozinho.
    Stopped(Option<i32>),
}

pub struct Soloist {
    child: Arc<Mutex<Child>>,
    remote: Remote,
    #[cfg(windows)]
    job: isize,
}

impl Soloist {
    /// `event` recebe cada mensagem e, se a conexão cair, um último aviso.
    pub fn start(
        volume: u64,
        remote: Remote,
        event: impl Fn(Event) + Send + 'static,
    ) -> Result<Self> {
        let folder = folder().ok_or("Pasta do Soloist indisponível")?;
        let exe = program(&folder).ok_or("O Spotify Soloist não foi baixado.")?;
        let data = folder.join("dados");
        let port = data.join("ws.port");
        // Um arquivo deixado por outra execução apontaria para a porta errada.
        let _ = std::fs::remove_file(&port);
        let mut command = Command::new(exe);
        command
            .args(["--device-name", NAME, "--ws", "127.0.0.1:0"])
            .args([
                "--cache-size",
                "512",
                "--initial-volume",
                &volume.to_string(),
            ])
            .arg("--data-dir")
            .arg(&data)
            .arg("--cache-dir")
            .arg(folder.join("cache"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(if cfg!(feature = "demo") {
                Stdio::inherit()
            } else {
                Stdio::null()
            });
        let child = quiet(&mut command).spawn()?;
        #[cfg(windows)]
        let job = job(&child);
        let child = Arc::new(Mutex::new(child));
        let (process, link) = (child.clone(), remote.clone());
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                if let Err(e) = listen(&port, &process, &link, &event) {
                    eprintln!("Soloist: {e}");
                }
                *link.stream.lock().unwrap() = None;
                link.set_active(false);
                let status = process.lock().unwrap().try_wait().ok().flatten();
                event(Event::Stopped(status.and_then(|status| status.code())));
            })?;
        Ok(Self {
            child,
            remote,
            #[cfg(windows)]
            job,
        })
    }
}

#[cfg(windows)]
impl Soloist {
    /// Mostra o Feather na lista de aparelhos do celular.
    pub fn announce(&self) -> crate::announce::Announcement {
        crate::announce::Announcement::start(NAME, self.job)
    }
}

impl Drop for Soloist {
    fn drop(&mut self) {
        self.remote.send("pause", Value::Null);
        std::thread::sleep(Duration::from_millis(200));
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job as _);
        }
    }
}

/// O Windows encerra o Soloist junto com o Feather, mesmo se este falhar.
#[cfg(windows)]
fn job(child: &Child) -> isize {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        );
        AssignProcessToJobObject(job, child.as_raw_handle() as _);
        job as isize
    }
}

/// Programa, chave e conexão do Soloist. A pasta do teste, se existir, já está conectada.
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("FEATHER_SOLOIST") {
        return Some(folder.into());
    }
    #[cfg(windows)]
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(not(windows))]
    let local = PathBuf::from(std::env::var_os("HOME")?).join(".local/share");
    let test = local.join("FeatherTesteSoloist");
    Some(if program(&test).is_some() {
        test
    } else {
        local.join(crate::DATA.0).join("Soloist")
    })
}
pub fn program(folder: &Path) -> Option<PathBuf> {
    [folder.join("programa").join(EXE), folder.join(EXE)]
        .into_iter()
        .find(|path| path.is_file())
}
/// Evita que o Soloist abra uma janela de terminal.
pub fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000); // CREATE_NO_WINDOW
    command
}

fn listen(
    port: &Path,
    child: &Mutex<Child>,
    remote: &Remote,
    event: &impl Fn(Event),
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let stream = loop {
        if child.lock().unwrap().try_wait()?.is_some() {
            return Err("fechou ao abrir".into());
        }
        if let Some(number) = std::fs::read_to_string(port)
            .ok()
            .and_then(|text| text.trim().parse::<u16>().ok())
            && let Ok(stream) = TcpStream::connect(("127.0.0.1", number))
        {
            break stream;
        }
        if Instant::now() > deadline {
            return Err("o Soloist não respondeu".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    stream.set_nodelay(true)?;
    let mut key = [0; 16];
    getrandom::fill(&mut key).map_err(|_| "Falha ao gerar valor aleatório")?;
    let mut writer = stream.try_clone()?;
    write!(
        writer,
        "GET / HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
        stream.peer_addr()?,
        STANDARD.encode(key)
    )?;
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        reader.read_exact(&mut byte)?;
        head.push(byte[0]);
        if head.len() > 8192 {
            return Err("resposta inesperada do Soloist".into());
        }
    }
    if !head.starts_with(b"HTTP/1.1 101") {
        return Err("o Soloist recusou a conexão".into());
    }
    *remote.stream.lock().unwrap() = Some(writer);
    let mut message = Vec::new();
    loop {
        let (end, opcode, body) = read(&mut reader)?;
        match opcode {
            0 | 1 => {
                message.extend(body);
                if end {
                    if let Ok(value) = serde_json::from_slice(&message) {
                        event(Event::Message(value));
                    }
                    message.clear();
                }
            }
            8 => return Ok(()),
            9 => remote.write(10, &body),
            _ => (),
        }
    }
}

fn frame(opcode: u8, body: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match body.len() {
        n @ 0..=125 => out.push(0x80 | n as u8),
        n @ 126..=0xffff => {
            out.push(0x80 | 126);
            out.extend((n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend((n as u64).to_be_bytes());
        }
    }
    out.extend(mask);
    out.extend(body.iter().zip(mask.iter().cycle()).map(|(a, b)| a ^ b));
    out
}

// O servidor nunca mascara os quadros.
fn read(reader: &mut impl Read) -> Result<(bool, u8, Vec<u8>)> {
    let mut head = [0; 2];
    reader.read_exact(&mut head)?;
    let size = match head[1] & 0x7f {
        126 => {
            let mut size = [0; 2];
            reader.read_exact(&mut size)?;
            u64::from(u16::from_be_bytes(size))
        }
        127 => {
            let mut size = [0; 8];
            reader.read_exact(&mut size)?;
            u64::from_be_bytes(size)
        }
        n => n.into(),
    };
    if size > 4 << 20 || head[1] & 0x80 != 0 {
        return Err("mensagem inesperada do Soloist".into());
    }
    let mut body = vec![0; size as usize];
    reader.read_exact(&mut body)?;
    Ok((head[0] & 0x80 != 0, head[0] & 0x0f, body))
}

#[test]
fn frames() {
    // Exemplos da RFC 6455, seção 5.7.
    assert_eq!(
        frame(1, b"Hello", [0x37, 0xfa, 0x21, 0x3d]),
        [
            0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58
        ]
    );
    let hello = [0x81, 0x05, 0x48, 0x65, 0x6c, 0x6c, 0x6f];
    assert_eq!(read(&mut &hello[..]).unwrap(), (true, 1, b"Hello".to_vec()));
    let mut long = vec![0x82, 0x7e, 0x01, 0x00];
    long.extend([7; 256]);
    assert_eq!(read(&mut &long[..]).unwrap().2.len(), 256);
    assert!(read(&mut &hello[..4]).is_err());
}
