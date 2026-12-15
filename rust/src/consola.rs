//! Cable de consola (USB-serie, «COM3»): un hilo es dueño del puerto, manda lo que se escribe y junta lo que llega.
//! El usuario inicia sesión él mismo; lo que escribe no se guarda en ningún lado (las claves el switch no las repite).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use windows_sys::Win32::Devices::Communication::{GetCommState, SetCommState, SetCommTimeouts, COMMTIMEOUTS, DCB, NOPARITY, ONESTOPBIT};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, OPEN_EXISTING};
use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ};

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Los puertos serie que hay ahora (COM1, COM3…), en orden.
pub fn puertos() -> Vec<String> {
    let mut v = Vec::new();
    let mut clave = std::ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, ancho(r"HARDWARE\DEVICEMAP\SERIALCOMM").as_ptr(), 0, KEY_READ, &mut clave) } != 0 {
        return v;
    }
    for i in 0u32..256 {
        let mut nombre = [0u16; 256];
        let mut largo_nombre = nombre.len() as u32;
        let mut dato = [0u16; 64];
        let mut largo_dato = (dato.len() * 2) as u32;
        let mut tipo = 0u32;
        let r = unsafe {
            RegEnumValueW(clave, i, nombre.as_mut_ptr(), &mut largo_nombre, std::ptr::null(), &mut tipo,
                          dato.as_mut_ptr() as *mut u8, &mut largo_dato)
        };
        if r != 0 {
            break;
        }
        if tipo == REG_SZ {
            let s = String::from_utf16_lossy(&dato[..(largo_dato as usize / 2).min(dato.len())]).trim_end_matches('\0').to_string();
            if !s.is_empty() {
                v.push(s);
            }
        }
    }
    unsafe { RegCloseKey(clave) };
    v.sort_by_key(|s| s.trim_start_matches("COM").parse::<u32>().unwrap_or(u32::MAX));
    v
}

pub struct Consola {
    envio: mpsc::Sender<Vec<u8>>,
    llegado: Arc<Mutex<Vec<u8>>>,
    vivo: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

impl Consola {
    /// Abre el puerto a `baudios`, 8 bits, sin paridad, 1 bit de parada, sin control de flujo (lo de las consolas).
    pub fn abrir(puerto: &str, baudios: u32) -> Result<Consola, String> {
        let ruta = ancho(&format!(r"\\.\{puerto}"));
        let h = unsafe { CreateFileW(ruta.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            return Err(format!("No se pudo abrir {puerto}: {}\n¿Lo tiene abierto PuTTY u otro programa?", std::io::Error::last_os_error()));
        }
        let mut dcb: DCB = unsafe { std::mem::zeroed() };
        dcb.DCBlength = size_of::<DCB>() as u32;
        let mut ok = unsafe { GetCommState(h, &mut dcb) } != 0;
        if ok {
            dcb.BaudRate = baudios;
            dcb.ByteSize = 8;
            dcb.Parity = NOPARITY;
            dcb.StopBits = ONESTOPBIT;
            dcb._bitfield = 1 | (1 << 4) | (1 << 12); // binario, DTR y RTS prendidos (algunos cables los piden), sin control de flujo
            ok = unsafe { SetCommState(h, &dcb) } != 0;
        }
        // leer: vuelve enseguida si hay algo, si no espera hasta 50 ms; escribir: hasta 2 s
        let tiempos = COMMTIMEOUTS { ReadIntervalTimeout: u32::MAX, ReadTotalTimeoutMultiplier: u32::MAX, ReadTotalTimeoutConstant: 50,
                                     WriteTotalTimeoutMultiplier: 0, WriteTotalTimeoutConstant: 2000 };
        if !ok || unsafe { SetCommTimeouts(h, &tiempos) } == 0 {
            let e = std::io::Error::last_os_error();
            unsafe { CloseHandle(h) };
            return Err(format!("No se pudo preparar {puerto}: {e}"));
        }
        let (envio, recibe) = mpsc::channel::<Vec<u8>>();
        let (llegado, vivo, error) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(None)));
        let (l, v, e) = (llegado.clone(), vivo.clone(), error.clone());
        let h = h as usize; // el HANDLE como número: así pasa al hilo
        std::thread::spawn(move || {
            let h = h as HANDLE;
            let mut buf = [0u8; 4096];
            let mut fallo = None;
            while v.load(Ordering::Relaxed) && fallo.is_none() {
                while let Ok(datos) = recibe.try_recv() {
                    let mut escritos = 0u32;
                    if unsafe { WriteFile(h, datos.as_ptr(), datos.len() as u32, &mut escritos, std::ptr::null_mut()) } == 0 {
                        fallo = Some(std::io::Error::last_os_error());
                        break;
                    }
                }
                let mut leidos = 0u32;
                if fallo.is_none() && unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut leidos, std::ptr::null_mut()) } == 0 {
                    fallo = Some(std::io::Error::last_os_error());
                }
                if leidos > 0 {
                    l.lock().unwrap().extend_from_slice(&buf[..leidos as usize]);
                }
            }
            if let Some(f) = fallo {
                *e.lock().unwrap() = Some(format!("Se cortó la consola: {f}"));
            }
            v.store(false, Ordering::Relaxed);
            unsafe { CloseHandle(h) };
        });
        Ok(Consola { envio, llegado, vivo, error })
    }

    pub fn mandar(&self, datos: &[u8]) {
        let _ = self.envio.send(datos.to_vec());
    }

    /// Lo que llegó desde la última vez.
    pub fn tomar(&self) -> Vec<u8> {
        std::mem::take(&mut *self.llegado.lock().unwrap())
    }

    pub fn viva(&self) -> bool {
        self.vivo.load(Ordering::Relaxed)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
}

impl Drop for Consola {
    fn drop(&mut self) {
        self.vivo.store(false, Ordering::Relaxed); // el hilo cierra el puerto en su próxima vuelta (≤ 50 ms)
    }
}

const NO_ENTENDIO: &[&str] = &["invalid input", "unrecognized command", "unknown command", "invalid command", "incomplete command",
                               "% invalid", "wrong parameter"];

/// Lo que devolvió el switch después del comando: sin el eco del comando ni el prompt del final; y si no lo entendió.
pub fn cortar_salida(texto: &str) -> (String, bool) {
    let mut lineas: Vec<&str> = texto.lines().collect();
    if lineas.first().is_some_and(|x| x.contains("running-config") || x.contains("current-configuration")) {
        lineas.remove(0);
    }
    if lineas.last().is_some_and(|x| { let x = x.trim_end(); x.len() < 80 && x.ends_with(['#', '>', ']']) }) {
        lineas.pop();
    }
    let cuerpo = lineas.join("\n");
    let bajo = cuerpo.to_lowercase();
    let no_entendio = cuerpo.lines().count() < 15 && NO_ENTENDIO.iter().any(|x| bajo.contains(x));
    (cuerpo, no_entendio)
}

/// Lo que muestra la terminal: sin los códigos de escape (colores, mover el cursor), con los borrados ya hechos.
#[derive(Default)]
pub struct Pantalla {
    pub texto: String,
    /// 0: normal, 1: después de ESC, 2: dentro de «ESC [ …»
    escape: u8,
    retorno: bool,
    /// bytes de una letra UTF-8 a medio llegar (ñ, á…)
    utf8: Vec<u8>,
}

const MAXIMO: usize = 4_000_000;

impl Pantalla {
    pub fn agregar(&mut self, datos: &[u8]) {
        for &b in datos {
            if b >= 0x80 && self.escape == 0 {
                self.utf8.push(b);
                if let Ok(s) = std::str::from_utf8(&self.utf8) {
                    self.escribir(&s.to_string());
                    self.utf8.clear();
                } else if self.utf8.len() >= 4 {
                    self.vaciar_utf8();
                }
                continue;
            }
            self.vaciar_utf8();
            match (self.escape, b) {
                (1, b'[') => self.escape = 2,
                (1, _) => self.escape = 0,
                (2, 0x40..=0x7e) => self.escape = 0,
                (2, _) => {}
                (_, 0x1b) => self.escape = 1,
                (_, b'\r') => self.retorno = true,
                (_, b'\n') => {
                    self.retorno = false;
                    self.texto.push('\n');
                }
                (_, 0x08) => {
                    if !self.texto.ends_with('\n') {
                        self.texto.pop();
                    }
                }
                (_, b'\t') => self.texto.push(' '),
                (_, 0..=0x1f) | (_, 0x7f) => {}
                (_, b) => self.escribir(&(b as char).to_string()),
            }
        }
        if self.texto.len() > MAXIMO {
            let corte = self.texto.len() - MAXIMO / 2;
            let corte = (corte..self.texto.len()).find(|i| self.texto.is_char_boundary(*i)).unwrap_or(corte);
            self.texto.drain(..corte);
        }
    }

    fn escribir(&mut self, s: &str) {
        if std::mem::take(&mut self.retorno) {
            self.borrar_linea_actual(); // volvió al principio de la línea: lo que sigue la pisa
        }
        self.texto.push_str(s);
    }

    /// Bytes sueltos que no eran UTF-8: van como Latin-1 (lo que mandan algunos switches viejos).
    fn vaciar_utf8(&mut self) {
        if !self.utf8.is_empty() {
            let s: String = std::mem::take(&mut self.utf8).iter().map(|&b| b as char).collect();
            self.escribir(&s);
        }
    }

    /// Un texto ya guardado (log de PuTTY, copia de la configuración) sin escapes ni las líneas «--More--».
    pub fn limpiar(datos: &[u8]) -> String {
        let mut p = Pantalla::default();
        p.agregar(crate::csvpy::decodificar(datos).as_bytes());
        p.vaciar_utf8();
        p.texto.lines().filter(|l| !(l.trim_start().starts_with('-') && l.to_lowercase().contains("more"))).collect::<Vec<_>>().join("\n")
    }

    /// La línea en la que está el cursor (el prompt, o «--More--»).
    pub fn linea_actual(&self) -> &str {
        &self.texto[self.texto.rfind('\n').map(|i| i + 1).unwrap_or(0)..]
    }

    pub fn borrar_linea_actual(&mut self) {
        let largo = self.texto.len() - self.linea_actual().len();
        self.texto.truncate(largo);
    }

    /// El switch frenó a mitad de la salida y espera una tecla: «--More--», «---- More ----», «-- MORE --, next page: Space».
    pub fn pide_mas(&self) -> bool {
        let l = self.linea_actual().to_lowercase();
        let l = l.trim();
        (l.contains("more") && l.starts_with('-')) || l.contains("<--- more") || l.contains("press any key")
    }

    /// Lo que parece un prompt: «SW-1#», «<SW-1>», «[SW-1]», «SW-1>».
    pub fn en_prompt(&self) -> bool {
        let l = self.linea_actual().trim_end();
        !l.is_empty() && l.len() < 80 && l.ends_with(['#', '>', ']'])
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_salida_se_corta_sin_eco_ni_prompt() {
        let (c, no) = cortar_salida("SW-1# show running-config\nhostname SW-1\ninterface 1/1/1\n    vlan access 10\nSW-1# ");
        assert_eq!((c.as_str(), no), ("hostname SW-1\ninterface 1/1/1\n    vlan access 10", false));
        let (c, _) = cortar_salida("<SW>display current-configuration\n#\n sysname SW\n#\n<SW>");
        assert_eq!(c, "#\n sysname SW\n#");
        let (_, no) = cortar_salida("SW> show running-config\n          ^\n% Invalid input detected at '^' marker.\nSW>");
        assert!(no, "en modo usuario de Cisco: hay que probar el otro comando o avisar");
    }

    #[test]
    fn la_pantalla_limpia_escapes_borrados_y_el_more() {
        let mut p = Pantalla::default();
        p.agregar(b"\x1b[1;32mhostname SW\x1b[0m\r\ninterface 1/1/1\r\n-- MORE --, next page: Space");
        assert!(p.pide_mas());
        p.borrar_linea_actual();
        p.agregar(b"\r          \r    vlan access 10\r\nSW# ab\x08\x08");
        assert_eq!(p.texto, "hostname SW\ninterface 1/1/1\n    vlan access 10\nSW# ");
        assert!(p.en_prompt() || p.linea_actual() == "SW# ");
        assert!(!p.pide_mas());
        p.agregar(b"\x1b[");
        p.agregar(b"2K<SW>");
        assert_eq!(p.linea_actual(), "SW# <SW>");
        assert!(p.en_prompt());
        p.agregar("\r\nCÁMARA ñ".as_bytes());
        p.agregar(&[b' ', 0xE9, b'x']); // Latin-1 suelto
        assert_eq!(p.linea_actual(), "CÁMARA ñ éx");
        assert_eq!(Pantalla::limpiar(b"interface 1/1/1\r\n -- MORE --\x08\x08\r\n    vlan access 5\r\n"), "interface 1/1/1\n    vlan access 5");
    }
}
