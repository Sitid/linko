//! Lo que se le pregunta a Windows: placas de red, estado del link, Npcap, carpeta Documentos, hora local,
//! área de trabajo de la pantalla y la marca de «ya hay otra copia abierta».

use std::ffi::c_void;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, ERROR_BUFFER_OVERFLOW, NO_ERROR, RECT};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetIfEntry2, GAA_FLAG_INCLUDE_ALL_INTERFACES, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN};
use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, SHGetFolderPathW};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, SystemParametersInfoW, MB_ICONWARNING, MB_OK, SPI_GETWORKAREA};

fn ancho(texto: &str) -> Vec<u16> {
    texto.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn de_ancho(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut largo = 0;
    while unsafe { *p.add(largo) } != 0 {
        largo += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, largo) })
}

/// Una placa de red, con lo que muestra la lista de la ventana.
#[derive(Clone, Debug, PartialEq)]
pub struct Placa {
    /// «Ethernet», «Ethernet 2»: el nombre que se ve en Windows
    pub nombre: String,
    pub descripcion: String,
    pub mac: String,
    pub ip: String,
    /// «\Device\NPF_{GUID}»: con este nombre la abre Npcap
    pub dispositivo: String,
    pub luid: u64,
    pub secundaria: bool,
}

impl Placa {
    pub fn texto(&self) -> String {
        format!("{} — {} — {}{}", self.nombre, self.descripcion, self.mac,
                if self.ip.is_empty() { " — sin IP".to_string() } else { format!(" — IP {}", self.ip) })
    }
}

/// Las placas con MAC que Npcap puede abrir: primero las cableadas, después las virtuales y el wifi.
pub fn placas(dispositivos_npcap: &[String]) -> Vec<Placa> {
    let mut tamano: u32 = 16 * 1024;
    let mut memoria: Vec<u8>;
    loop {
        memoria = vec![0u8; tamano as usize];
        let r = unsafe {
            GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_INCLUDE_ALL_INTERFACES, std::ptr::null(),
                                 memoria.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH, &mut tamano)
        };
        if r == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if r != NO_ERROR {
            return vec![];
        }
        break;
    }
    let mut lista = Vec::new();
    let mut p = memoria.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !p.is_null() {
        let a = unsafe { &*p };
        p = a.Next;
        let guid = unsafe { std::ffi::CStr::from_ptr(a.AdapterName as *const _) }.to_string_lossy().into_owned();
        let dispositivo = format!("\\Device\\NPF_{guid}");
        if !dispositivos_npcap.iter().any(|d| d.eq_ignore_ascii_case(&dispositivo)) {
            continue;
        }
        let bytes = &a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)];
        if bytes.len() != 6 || bytes.iter().all(|b| *b == 0) {
            continue;
        }
        let mac = bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
        let descripcion = unsafe { de_ancho(a.Description) };
        let minusculas = descripcion.to_lowercase();
        if minusculas.contains("loopback") || minusculas.contains("miniport") {
            continue;
        }
        let mut ip = String::new();
        let mut u = a.FirstUnicastAddress;
        while !u.is_null() && ip.is_empty() {
            let unicast = unsafe { &*u };
            let sock = unicast.Address.lpSockaddr;
            if !sock.is_null() && unsafe { (*sock).sa_family } == AF_INET {
                let v4 = unsafe { &*(sock as *const SOCKADDR_IN) };
                let o = unsafe { v4.sin_addr.S_un.S_addr }.to_ne_bytes();
                ip = format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3]);
            }
            u = unicast.Next;
        }
        let secundaria = ["virtual", "vmware", "hyper-v", "vpn", "tap-", "wi-fi", "wireless", "802.11", "bluetooth"]
            .iter().any(|x| minusculas.contains(x));
        lista.push(Placa { nombre: unsafe { de_ancho(a.FriendlyName) }, descripcion, mac, ip, dispositivo,
                           luid: unsafe { a.Luid.Value }, secundaria });
    }
    lista.sort_by(|a, b| (a.secundaria, a.texto()).cmp(&(b.secundaria, b.texto())));
    lista
}

/// (¿tiene link?, velocidad en Mbps): None si no se pudo leer.
pub fn estado_enlace(placa: &Placa) -> (Option<bool>, Option<u64>) {
    let mut fila: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    fila.InterfaceLuid.Value = placa.luid;
    if unsafe { GetIfEntry2(&mut fila) } != NO_ERROR {
        return (None, None);
    }
    match fila.MediaConnectState {
        1 => (Some(true), Some(fila.ReceiveLinkSpeed / 1_000_000).filter(|v| *v > 0)),
        2 => (Some(false), None),
        _ => (None, None),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EstadoNpcap {
    Ok,
    Falta,
    SoloAdministradores,
}

fn abrir_clave(ruta: &str) -> Option<HKEY> {
    let mut clave: HKEY = std::ptr::null_mut();
    let r = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, ancho(ruta).as_ptr(), 0, KEY_READ, &mut clave) };
    (r == 0).then_some(clave)
}

/// Si falta Npcap, o si está instalado solo para administradores y el programa corre sin permisos.
pub fn estado_npcap() -> EstadoNpcap {
    let ruta = r"SYSTEM\CurrentControlSet\Services\npcap";
    let Some(clave) = abrir_clave(ruta) else { return EstadoNpcap::Falta };
    unsafe { RegCloseKey(clave) };
    let mut solo_admin = false;
    if let Some(clave) = abrir_clave(&format!(r"{ruta}\Parameters")) {
        let mut valor: u32 = 0;
        let mut largo: u32 = 4;
        let r = unsafe {
            RegQueryValueExW(clave, ancho("AdminOnly").as_ptr(), std::ptr::null(), std::ptr::null_mut(),
                             &mut valor as *mut u32 as *mut u8, &mut largo)
        };
        solo_admin = r == 0 && valor == 1;
        unsafe { RegCloseKey(clave) };
    }
    if solo_admin && unsafe { IsUserAnAdmin() } == 0 { EstadoNpcap::SoloAdministradores } else { EstadoNpcap::Ok }
}

/// La carpeta Documentos del usuario, aunque esté movida (OneDrive).
pub fn documentos() -> PathBuf {
    let mut ruta = [0u16; 260];
    let r = unsafe { SHGetFolderPathW(std::ptr::null_mut(), 5, std::ptr::null_mut(), 0, ruta.as_mut_ptr()) };
    if r == 0 {
        return PathBuf::from(unsafe { de_ancho(ruta.as_ptr()) });
    }
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Documents")
}

/// La hora local, con el formato de `time.strftime`: %Y %m %d %H %M %S.
pub fn hora_local(formato: &str) -> String {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    formato
        .replace("%Y", &format!("{:04}", t.wYear))
        .replace("%m", &format!("{:02}", t.wMonth))
        .replace("%d", &format!("{:02}", t.wDay))
        .replace("%H", &format!("{:02}", t.wHour))
        .replace("%M", &format!("{:02}", t.wMinute))
        .replace("%S", &format!("{:02}", t.wSecond))
}

/// (x, y, ancho, alto) de la pantalla principal sin la barra de tareas.
pub fn area_de_trabajo() -> Option<(f32, f32, f32, f32)> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut c_void, 0) };
    (ok != 0).then(|| (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32))
}

/// Marca con nombre de Windows: si ya existía, hay otra copia del programa abierta. Se queda abierta hasta salir.
pub fn primera_copia() -> bool {
    let nombre = ancho("Local\\IdentificarEquipo-InventarioRack");
    let marca = unsafe { CreateMutexW(std::ptr::null(), 0, nombre.as_ptr()) };
    !(marca.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS)
}

/// Un cartel de Windows (para antes de que exista la ventana).
pub fn cartel(titulo: &str, texto: &str) {
    unsafe { MessageBoxW(std::ptr::null_mut(), ancho(texto).as_ptr(), ancho(titulo).as_ptr(), MB_OK | MB_ICONWARNING) };
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn hora_con_formato() {
        let h = super::hora_local("%Y-%m-%d %H:%M");
        assert_eq!(h.len(), 16);
        assert_eq!(&h[4..5], "-");
    }
}
