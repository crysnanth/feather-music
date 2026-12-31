//! Anuncia o Soloist ao celular pelo próprio Windows. Sozinho, ele não consegue abrir a porta
//! 5353 quando outro programa já a usa.
use crate::Result;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::mpsc;
use std::time::Duration;
use windows_sys::Win32::Foundation::DNS_REQUEST_PENDING;
use windows_sys::Win32::NetworkManagement::Dns::*;
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::core::PCWSTR;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Enquanto existir, o aparelho aparece na lista do Spotify no celular.
pub struct Announcement(Option<mpsc::Sender<()>>);

impl Announcement {
    pub fn start(name: &str, job: isize) -> Self {
        let (stop, stopped) = mpsc::channel::<()>();
        let name = name.to_owned();
        std::thread::spawn(move || {
            let mut current = None;
            loop {
                // A porta e o endereço mudam se o Soloist reabrir ou a rede trocar.
                let found = port(job).zip(address());
                if found != current {
                    if let Some((port, ip)) = current.take()
                        && let Err(e) = register(&name, ip, port, false)
                    {
                        eprintln!("Anúncio: {e}");
                    }
                    if let Some((port, ip)) = found {
                        match register(&name, ip, port, true) {
                            Ok(()) => current = found,
                            Err(e) => eprintln!("Anúncio: {e}"),
                        }
                    }
                }
                if stopped.recv_timeout(Duration::from_secs(2))
                    != Err(mpsc::RecvTimeoutError::Timeout)
                {
                    break;
                }
            }
            if let Some((port, ip)) = current {
                let _ = register(&name, ip, port, false);
            }
        });
        Self(Some(stop))
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        self.0.take();
    }
}

/// Endereço usado para chegar à internet. Conectar um UDP não envia nada.
fn address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:53").ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(address) => Some(*address.ip()),
        SocketAddr::V6(_) => None,
    }
}

/// Porta de pareamento: a que o Soloist abre para a rede. A da API fica só em 127.0.0.1.
fn port(job: isize) -> Option<u16> {
    unsafe {
        // JOBOBJECT_BASIC_PROCESS_ID_LIST: dois contadores de 32 bits e os números dos processos.
        let mut list = [0_usize; 33];
        if QueryInformationJobObject(
            job as _,
            JobObjectBasicProcessIdList,
            list.as_mut_ptr().cast(),
            size_of_val(&list) as u32,
            std::ptr::null_mut(),
        ) == 0
        {
            return None;
        }
        let count = (list[0] >> 32).min(32);
        let family = 2; // AF_INET
        let mut size = 0;
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        // Folga para conexões que surjam entre as duas chamadas.
        size += 4096;
        let mut table = vec![0_u32; size as usize / 4];
        if GetExtendedTcpTable(
            table.as_mut_ptr().cast(),
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        ) != 0
        {
            return None;
        }
        // Cada linha: estado, endereço e porta locais, endereço e porta remotos, processo.
        table[1..]
            .chunks_exact(6)
            .take(table[0] as usize)
            .find(|row| row[1] == 0 && list[1..=count].contains(&(row[5] as usize)))
            .map(|row| u16::from_be(row[2] as u16))
    }
}

unsafe extern "system" fn finished(
    status: u32,
    context: *const std::ffi::c_void,
    instance: *const DNS_SERVICE_INSTANCE,
) {
    unsafe {
        if !instance.is_null() {
            DnsServiceFreeInstance(instance);
        }
        let sender = Box::from_raw(context.cast_mut().cast::<mpsc::Sender<u32>>());
        let _ = sender.send(status);
    }
}

fn register(name: &str, ip: Ipv4Addr, port: u16, add: bool) -> Result<()> {
    let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "feather".into());
    let service = wide(&format!("{name}._spotify-connect._tcp.local"));
    let host = wide(&format!("{computer}.local"));
    let keys = ["CPath", "VERSION", "Stack"].map(wide);
    let values = ["/zc", "1.0", "SP"].map(wide);
    let keys: [PCWSTR; 3] = std::array::from_fn(|i| keys[i].as_ptr());
    let values: [PCWSTR; 3] = std::array::from_fn(|i| values[i].as_ptr());
    let address = u32::from(ip);
    unsafe {
        let mut interface = 0;
        GetBestInterface(address.to_be(), &mut interface);
        let instance = DnsServiceConstructInstance(
            service.as_ptr(),
            host.as_ptr(),
            &address,
            std::ptr::null(),
            port,
            0,
            0,
            3,
            keys.as_ptr(),
            values.as_ptr(),
        );
        if instance.is_null() {
            return Err("o Windows não montou o anúncio".into());
        }
        let (sender, receiver) = mpsc::channel::<u32>();
        let context = Box::into_raw(Box::new(sender));
        // O Windows pode ler o pedido até responder. São poucos bytes, então ele fica na memória.
        let mut request: DNS_SERVICE_REGISTER_REQUEST = std::mem::zeroed();
        request.Version = DNS_QUERY_REQUEST_VERSION1;
        request.InterfaceIndex = interface;
        request.pServiceInstance = instance;
        request.pRegisterCompletionCallback = Some(finished);
        request.pQueryContext = context.cast();
        let request = Box::leak(Box::new(request));
        let status = if add {
            DnsServiceRegister(request, std::ptr::null_mut())
        } else {
            DnsServiceDeRegister(request, std::ptr::null_mut())
        };
        if status != DNS_REQUEST_PENDING as u32 {
            drop(Box::from_raw(context));
            return Err(format!("o Windows recusou o anúncio (código {status})").into());
        }
        match receiver.recv_timeout(Duration::from_secs(15)) {
            Ok(0) => Ok(()),
            Ok(status) => Err(format!("o Windows recusou o anúncio (código {status})").into()),
            Err(_) => Err("o Windows não respondeu ao anúncio".into()),
        }
    }
}
