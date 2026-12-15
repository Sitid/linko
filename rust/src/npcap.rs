//! Npcap cargado al arrancar (wpcap.dll de System32\Npcap), sin el SDK: capturar y mandar tramas por una placa.

use libloading::os::windows::{Library, Symbol, LOAD_WITH_ALTERED_SEARCH_PATH};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::OnceLock;

#[repr(C)]
struct PcapIf {
    next: *mut PcapIf,
    name: *mut c_char,
    description: *mut c_char,
    addresses: *mut c_void,
    flags: u32,
}

#[repr(C)]
struct Encabezado {
    ts_seg: i32, // en Windows, `long` es de 32 bits
    ts_useg: i32,
    caplen: u32,
    len: u32,
}

type FindAll = unsafe extern "C" fn(*mut *mut PcapIf, *mut c_char) -> c_int;
type FreeAll = unsafe extern "C" fn(*mut PcapIf);
type OpenLive = unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, *mut c_char) -> *mut c_void;
type NextEx = unsafe extern "C" fn(*mut c_void, *mut *mut Encabezado, *mut *const u8) -> c_int;
type Send = unsafe extern "C" fn(*mut c_void, *const u8, c_int) -> c_int;
type Close = unsafe extern "C" fn(*mut c_void);
type GetErr = unsafe extern "C" fn(*mut c_void) -> *const c_char;

struct Wpcap {
    _dll: Library,
    findall: Symbol<FindAll>,
    freeall: Symbol<FreeAll>,
    open_live: Symbol<OpenLive>,
    next_ex: Symbol<NextEx>,
    send: Symbol<Send>,
    close: Symbol<Close>,
    geterr: Symbol<GetErr>,
}

static WPCAP: OnceLock<Result<Wpcap, String>> = OnceLock::new();

fn wpcap() -> Result<&'static Wpcap, String> {
    WPCAP
        .get_or_init(|| unsafe {
            let sistema = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            let ruta = format!(r"{sistema}\System32\Npcap\wpcap.dll");
            let dll = Library::load_with_flags(&ruta, LOAD_WITH_ALTERED_SEARCH_PATH)
                .map_err(|e| format!("no encontré Npcap ({ruta}): {e}"))?;
            Ok(Wpcap {
                findall: dll.get(b"pcap_findalldevs\0").map_err(|e| e.to_string())?,
                freeall: dll.get(b"pcap_freealldevs\0").map_err(|e| e.to_string())?,
                open_live: dll.get(b"pcap_open_live\0").map_err(|e| e.to_string())?,
                next_ex: dll.get(b"pcap_next_ex\0").map_err(|e| e.to_string())?,
                send: dll.get(b"pcap_sendpacket\0").map_err(|e| e.to_string())?,
                close: dll.get(b"pcap_close\0").map_err(|e| e.to_string())?,
                geterr: dll.get(b"pcap_geterr\0").map_err(|e| e.to_string())?,
                _dll: dll,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Los nombres de dispositivo que ve Npcap («\Device\NPF_{GUID}»). Vacío si falta Npcap.
pub fn dispositivos() -> Vec<String> {
    let Ok(w) = wpcap() else { return vec![] };
    let mut lista: *mut PcapIf = std::ptr::null_mut();
    let mut error = [0 as c_char; 256];
    if unsafe { (w.findall)(&mut lista, error.as_mut_ptr()) } != 0 {
        return vec![];
    }
    let mut nombres = Vec::new();
    let mut p = lista;
    while !p.is_null() {
        let d = unsafe { &*p };
        if !d.name.is_null() {
            nombres.push(unsafe { CStr::from_ptr(d.name) }.to_string_lossy().into_owned());
        }
        p = d.next;
    }
    unsafe { (w.freeall)(lista) };
    nombres
}

/// Una placa abierta con Npcap. Se cierra al soltarla.
pub struct Captura {
    handle: *mut c_void,
}

// El handle se usa desde un solo hilo a la vez: el de captura, o el que manda (cada uno abre el suyo).
unsafe impl std::marker::Send for Captura {}

pub enum Paquete<'a> {
    Trama(&'a [u8], f64),
    NadaTodavia,
}

impl Captura {
    /// Abre la placa en modo promiscuo, con 100 ms de espera por lectura.
    pub fn abrir(dispositivo: &str) -> Result<Captura, String> {
        let w = wpcap()?;
        let nombre = CString::new(dispositivo).map_err(|e| e.to_string())?;
        let mut error = [0 as c_char; 256];
        let handle = unsafe { (w.open_live)(nombre.as_ptr(), 65535, 1, 100, error.as_mut_ptr()) };
        if handle.is_null() {
            let texto = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned();
            return Err(format!("no se pudo abrir la placa para capturar: {texto}"));
        }
        Ok(Captura { handle })
    }

    /// La próxima trama, o NadaTodavia si pasaron 100 ms sin nada. Err si la placa dejó de responder.
    pub fn siguiente(&mut self) -> Result<Paquete<'_>, String> {
        let w = wpcap()?;
        let mut enc: *mut Encabezado = std::ptr::null_mut();
        let mut datos: *const u8 = std::ptr::null();
        match unsafe { (w.next_ex)(self.handle, &mut enc, &mut datos) } {
            1 => {
                let e = unsafe { &*enc };
                let trama = unsafe { std::slice::from_raw_parts(datos, e.caplen as usize) };
                Ok(Paquete::Trama(trama, e.ts_seg as u32 as f64 + e.ts_useg as f64 / 1e6))
            }
            0 => Ok(Paquete::NadaTodavia),
            _ => Err(self.error()),
        }
    }

    pub fn mandar(&mut self, trama: &[u8]) -> Result<(), String> {
        let w = wpcap()?;
        if unsafe { (w.send)(self.handle, trama.as_ptr(), trama.len() as c_int) } != 0 {
            return Err(self.error());
        }
        Ok(())
    }

    fn error(&self) -> String {
        wpcap().map(|w| unsafe { CStr::from_ptr((w.geterr)(self.handle)) }.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

impl Drop for Captura {
    fn drop(&mut self) {
        if let Ok(w) = wpcap() {
            unsafe { (w.close)(self.handle) };
        }
    }
}
