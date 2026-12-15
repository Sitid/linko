//! Escucha en vivo: una sola captura por sesión, repartida en lecturas (una por cable). Es `Escucha` y `Lectura` de
//! captura_equipo.py, con lo que transmite (la consulta SADP y el barrido ARP) y los mismos resguardos.
//!
//! Un corte de link corto (un equipo que reinicia su puerto al arrancar) no corta la lectura. Desde que se cae el link,
//! las tramas esperan hasta que hable un equipo: si es el mismo, sigue la misma lectura; si es otro, cambiaron el cable.
//! Si el corte dura más de UMBRAL_CORTE, la lectura queda pendiente: se guarda cuando habla otro equipo o pasan
//! ESPERA_PENDIENTE segundos, y si en ese tiempo vuelve el mismo equipo, sigue.

use crate::analizador::{mac, Analizador, Contador, Resultado, IPS_DE_FABRICA, SADP_PUERTO};
use crate::base::Base;
use crate::npcap::{Captura, Paquete};
use crate::pcapng;
use crate::red::Placa;
use crate::reglas::Oui;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

/// Lo que tarda en arrancar una cámara o un AP y presentarse.
pub const ESPERA: f64 = 180.0;
/// Antes de transmitir, escuchar: un switch se delata enseguida (BPDU, varias MACs).
pub const SEGUNDOS_ANTES_DE_HABLAR: f64 = 3.0;
/// Segundos sin link para tomarlo como «sacaron el cable»: un equipo que arranca corta menos.
pub const UMBRAL_CORTE: f64 = 3.0;
pub const ESPERA_PENDIENTE: f64 = 60.0;
pub const MAX_CONSULTAS_SADP: u32 = 18;
pub const CALLADO_ANTES_DE_BARRER: f64 = 5.0;
pub const ESPERA_ENTRE_BARRIDOS: f64 = 30.0;
pub const MAX_BARRIDOS_AUTO: u32 = 6;
const SADP_GRUPO: [u8; 4] = [239, 255, 255, 250];
const SADP_MAC: [u8; 6] = [0x01, 0x00, 0x5e, 0x7f, 0xff, 0xfa];

pub fn ahora() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Lo que se escuchó de un cable: su analizador y su captura .pcapng (el archivo se crea con la primera trama).
pub struct Lectura {
    pub id: u64,
    pub inicio: f64,
    pub analizador: Analizador,
    pub ruta: Option<PathBuf>,
    escritor: Option<pcapng::Escritor>,
    carpeta: Option<PathBuf>,
    consultas_sadp: u32,
    ultima_sadp: f64,
    tramas_equipo: u64,
    ultima_trama_equipo: f64,
    barridos: u32,
    ultimo_barrido: f64,
    barrido_en_curso: bool,
    pub aviso_arp: String,
    pub nota: String,
}

impl Lectura {
    fn nueva(id: u64, mac_propia: &str, oui: &Arc<Oui>, base: &Option<Arc<Base>>, carpeta: Option<PathBuf>) -> Lectura {
        let inicio = ahora();
        Lectura { id, inicio, analizador: Analizador::new(mac_propia, oui.clone(), base.clone(), Some(inicio)), ruta: None,
                  escritor: None, carpeta, consultas_sadp: 0, ultima_sadp: 0.0, tramas_equipo: 0, ultima_trama_equipo: 0.0,
                  barridos: 0, ultimo_barrido: 0.0, barrido_en_curso: false, aviso_arp: String::new(), nota: String::new() }
    }

    fn recibir(&mut self, crudo: &[u8], momento: f64) {
        if self.escritor.is_none() {
            if let Some(carpeta) = &self.carpeta {
                let ruta = ruta_captura(carpeta, &self.analizador.mac_propia);
                self.escritor = pcapng::Escritor::crear(&ruta).ok();
                self.ruta = self.escritor.as_ref().map(|_| ruta);
            }
        }
        if let Some(e) = &mut self.escritor {
            let _ = e.escribir(crudo, momento);
        }
        self.analizador.procesar(crudo, momento);
        if crudo.len() >= 14 && crudo[6] & 1 == 0 && mac(&crudo[6..12]) != self.analizador.mac_propia {
            self.tramas_equipo += 1;
            self.ultima_trama_equipo = ahora();
        }
    }

    pub fn equipos(&self) -> usize {
        self.analizador.equipos.len()
    }

    pub fn cerrar(&mut self) {
        if let Some(e) = self.escritor.take() {
            let _ = e.cerrar();
        }
    }

    /// Una lectura sin ningún equipo: no se guarda, y su captura (solo tramas de la notebook) se borra.
    pub fn descartar(&mut self) {
        self.cerrar();
        if let Some(r) = self.ruta.take() {
            let _ = std::fs::remove_file(r);
        }
    }
}

/// Archivo nuevo para la captura de un cable: <fecha>_notebook-<mac>.pcapng (con -2, -3... si ya existe).
fn ruta_captura(carpeta: &std::path::Path, mac_propia: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(carpeta);
    let nombre = format!("{}_notebook-{}", crate::red::hora_local("%Y%m%d-%H%M%S"), mac_propia.replace(':', ""));
    let mut ruta = carpeta.join(format!("{nombre}.pcapng"));
    let mut n = 2;
    while ruta.exists() {
        ruta = carpeta.join(format!("{nombre}-{n}.pcapng"));
        n += 1;
    }
    ruta
}

/// Lo que devuelve cada tic: el resultado del cable actual y lo que la ventana necesita mostrar.
pub struct Tic {
    pub r: Resultado,
    pub lectura: u64,
    pub inicio: f64,
    pub nota: String,
    pub en_espera: bool,
    /// el cable que se acaba de sacar y todavía puede volver: (resultado, id, inicio, nota)
    pub pendiente: Option<(Resultado, u64, f64, String)>,
    pub enviados: Vec<(String, u64)>,
    pub aviso_arp: String,
    /// la captura se cortó (la placa dejó de responder): hay que volver a escuchar
    pub error_captura: Option<String>,
}

pub struct Estado {
    mac_propia: String,
    oui: Arc<Oui>,
    base: Option<Arc<Base>>,
    carpeta: Option<PathBuf>,
    inicio: f64,
    pub link_arriba: bool,
    link_desde: Option<f64>,
    enviados: Contador,
    pub lectura: Lectura,
    pub pendiente: Option<Lectura>,
    pendiente_desde: f64,
    en_espera: Option<Vec<(Vec<u8>, f64)>>,
    terminadas: Vec<Lectura>,
    pub arp_automatico: bool,
    siguiente: u64,
    pub espera_pendiente: f64,
    error_captura: Option<String>,
}

impl Estado {
    fn nueva_lectura(&mut self) -> Lectura {
        self.siguiente += 1;
        Lectura::nueva(self.siguiente, &self.mac_propia, &self.oui, &self.base, self.carpeta.clone())
    }

    fn trama(&mut self, crudo: &[u8], momento: f64) {
        let Some(espera) = &mut self.en_espera else {
            self.lectura.recibir(crudo, momento);
            return;
        };
        espera.push((crudo.to_vec(), momento));
        let origen = if crudo.len() >= 14 { mac(&crudo[6..12]) } else { String::new() };
        if !origen.is_empty() && origen != self.mac_propia && crudo[6] & 1 == 0 {
            self.decidir(Some(origen));
        } else if espera.len() > 5000 {
            self.decidir(None); // solo habla la notebook: que siga la misma lectura
        }
    }

    /// Volvió el link y habló un equipo: ¿el mismo cable (un corte del propio equipo) o uno nuevo?
    fn decidir(&mut self, origen: Option<String>) {
        let en_espera = self.en_espera.take().unwrap_or_default();
        if let Some(mut pendiente) = self.pendiente.take() {
            if origen.as_deref().is_some_and(|o| pendiente.analizador.tiene(o)) {
                // el mismo equipo después de un corte largo: sigue esa lectura
                self.lectura.descartar();
                self.lectura = pendiente;
            } else {
                pendiente.cerrar();
                self.terminadas.push(pendiente);
            }
        } else if let Some(o) = &origen {
            if self.lectura.equipos() == 1 && !self.lectura.analizador.tiene(o) {
                // corte corto, pero habla otro equipo: cambiaron el cable rápido
                let nueva = self.nueva_lectura();
                let vieja = std::mem::replace(&mut self.lectura, nueva);
                self.terminadas.push(vieja);
            }
        }
        for (crudo, momento) in en_espera {
            self.lectura.recibir(&crudo, momento);
        }
    }

    /// Se cayó el link: no se transmite nada y, si decidir, hasta que hable un equipo no se sabe si es el mismo
    /// cable o uno nuevo (sin decidir, todo sigue en la misma lectura).
    pub fn link_cayo(&mut self, decidir: bool) {
        self.link_arriba = false;
        if decidir && self.en_espera.is_none() {
            self.en_espera = Some(Vec::new());
        }
    }

    /// Volvió (o ya estaba) el link: las consultas cuentan sus segundos de escucha desde acá.
    pub fn link_volvio(&mut self, desde: Option<f64>) {
        self.link_arriba = true;
        self.link_desde = Some(desde.unwrap_or_else(ahora));
    }

    /// El link estuvo caído más de UMBRAL_CORTE: la lectura queda pendiente y arranca una nueva.
    pub fn cortar(&mut self, guardar_vacia: bool) {
        if self.en_espera.is_none() {
            self.en_espera = Some(Vec::new());
        }
        if let Some(mut p) = self.pendiente.take() {
            p.cerrar();
            self.terminadas.push(p);
        }
        let nueva = self.nueva_lectura();
        let mut vieja = std::mem::replace(&mut self.lectura, nueva);
        if vieja.equipos() > 0 {
            self.pendiente_desde = ahora();
            self.pendiente = Some(vieja);
        } else if guardar_vacia {
            vieja.cerrar();
            self.terminadas.push(vieja);
        } else {
            vieja.descartar();
        }
    }

    /// Las lecturas listas para guardar. La pendiente entra si pasaron `espera_pendiente` segundos.
    pub fn retirar_terminadas(&mut self) -> Vec<Lectura> {
        if self.pendiente.is_some() && ahora() - self.pendiente_desde >= self.espera_pendiente {
            let mut p = self.pendiente.take().unwrap();
            p.cerrar();
            self.terminadas.push(p);
        }
        let mut listas = std::mem::take(&mut self.terminadas);
        for l in &mut listas {
            l.cerrar();
        }
        listas
    }

    /// Segundos de escucha con el link firme: desde que volvió el link o desde que habló el primer equipo.
    fn escuchando(&self, lectura: &Lectura) -> f64 {
        let mut desde = self.link_desde.unwrap_or(self.inicio);
        if let Some(primera) = lectura.analizador.primera {
            desde = desde.max(lectura.inicio + primera);
        }
        ahora() - desde
    }

    fn puede_transmitir(&self, transmitir: bool, r: &Resultado, lectura: &Lectura) -> bool {
        transmitir && self.link_arriba && r.puede_transmitir && self.escuchando(lectura) >= SEGUNDOS_ANTES_DE_HABLAR
    }

    /// El ARP automático sale si el equipo no dijo su IP y está callado hace CALLADO_ANTES_DE_BARRER segundos (si
    /// estuviera verificando su propia IP, una pregunta justo en ese momento podría tomarla como un conflicto).
    fn toca_barrido(&self, transmitir: bool, r: &Resultado) -> bool {
        let l = &self.lectura;
        let t = ahora();
        self.arp_automatico && self.base.as_ref().is_some_and(|b| b.len() > 0) && r.ip.is_empty() && !r.respaldo
            && !l.barrido_en_curso && l.barridos < MAX_BARRIDOS_AUTO && t - l.ultimo_barrido >= ESPERA_ENTRE_BARRIDOS
            && t - l.ultima_trama_equipo >= CALLADO_ANTES_DE_BARRER && self.puede_transmitir(transmitir, r, l)
    }

    fn buscar(&mut self, id: u64) -> Option<&mut Lectura> {
        if self.lectura.id == id {
            return Some(&mut self.lectura);
        }
        if let Some(p) = self.pendiente.as_mut().filter(|p| p.id == id) {
            return Some(p);
        }
        self.terminadas.iter_mut().find(|l| l.id == id)
    }
}

struct Interno {
    estado: Mutex<Estado>,
    placa: Placa,
    transmitir: bool,
    envio: Mutex<Option<Captura>>,
    parar: AtomicBool,
    hilo: Mutex<Option<JoinHandle<()>>>,
}

/// Escucha una placa durante toda la sesión. Se puede clonar: los clones son la misma escucha.
#[derive(Clone)]
pub struct Escucha(Arc<Interno>);

fn bloquear<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Escucha {
    /// Abre la placa con Npcap y empieza a escuchar. Las capturas van a `carpeta`.
    pub fn abrir(placa: Placa, base: Option<Arc<Base>>, oui: Arc<Oui>, carpeta: PathBuf) -> Result<Escucha, String> {
        let mut captura = Captura::abrir(&placa.dispositivo)?;
        let envio = Captura::abrir(&placa.dispositivo).ok();
        let escucha = Escucha::armar(placa, base, oui, Some(carpeta), true, envio);
        let otra = escucha.clone();
        let hilo = std::thread::spawn(move || {
            while !otra.0.parar.load(Ordering::Relaxed) {
                match captura.siguiente() {
                    Ok(Paquete::Trama(crudo, momento)) => {
                        let crudo = crudo.to_vec();
                        bloquear(&otra.0.estado).trama(&crudo, momento);
                    }
                    Ok(Paquete::NadaTodavia) => {}
                    Err(e) => {
                        bloquear(&otra.0.estado).error_captura = Some(e);
                        break;
                    }
                }
            }
        });
        *bloquear(&escucha.0.hilo) = Some(hilo);
        Ok(escucha)
    }

    /// Sin placa: para las pruebas (las tramas se pasan con `trama`, nada se transmite ni se guarda).
    pub fn sin_captura(placa: Placa, base: Option<Arc<Base>>, oui: Arc<Oui>) -> Escucha {
        Escucha::armar(placa, base, oui, None, false, None)
    }

    fn armar(placa: Placa, base: Option<Arc<Base>>, oui: Arc<Oui>, carpeta: Option<PathBuf>, transmitir: bool,
             envio: Option<Captura>) -> Escucha {
        let mac_propia = placa.mac.to_lowercase();
        let lectura = Lectura::nueva(1, &mac_propia, &oui, &base, carpeta.clone());
        let estado = Estado { mac_propia, oui, base, carpeta, inicio: ahora(), link_arriba: true, link_desde: None,
                              enviados: Contador::default(), lectura, pendiente: None, pendiente_desde: 0.0,
                              en_espera: None, terminadas: vec![], arp_automatico: true, siguiente: 1,
                              espera_pendiente: ESPERA_PENDIENTE, error_captura: None };
        Escucha(Arc::new(Interno { estado: Mutex::new(estado), placa, transmitir, envio: Mutex::new(envio),
                                   parar: AtomicBool::new(false), hilo: Mutex::new(None) }))
    }

    pub fn estado(&self) -> MutexGuard<'_, Estado> {
        bloquear(&self.0.estado)
    }

    pub fn trama(&self, crudo: &[u8], momento: f64) {
        self.estado().trama(crudo, momento);
    }

    /// El estado del cable actual. Si corresponde, manda la consulta SADP (cada 10 s mientras el Hikvision no
    /// conteste, hasta MAX_CONSULTAS_SADP) y arranca el ARP automático.
    pub fn tic(&self, consultar: bool) -> Tic {
        let mut e = self.estado();
        let r = e.lectura.analizador.resultado();
        let transmitir = self.0.transmitir;
        if consultar && r.pedir_sadp && e.puede_transmitir(transmitir, &r, &e.lectura)
            && e.lectura.consultas_sadp < MAX_CONSULTAS_SADP && ahora() - e.lectura.ultima_sadp >= 10.0
        {
            self.consultar_sadp(&mut e);
        }
        if consultar && e.toca_barrido(transmitir, &r) {
            e.lectura.barrido_en_curso = true;
            let (otra, id) = (self.clone(), e.lectura.id);
            std::thread::spawn(move || otra.barrido_automatico(id));
        }
        let pendiente = e.pendiente.as_mut().map(|p| (p.analizador.resultado(), p.id, p.inicio, p.nota.clone()));
        Tic { lectura: e.lectura.id, inicio: e.lectura.inicio, nota: e.lectura.nota.clone(), en_espera: e.en_espera.is_some(),
              pendiente, enviados: e.enviados.0.clone(), aviso_arp: e.lectura.aviso_arp.clone(),
              error_captura: e.error_captura.clone(), r }
    }

    pub fn poner_nota(&self, lectura: u64, nota: &str) {
        if let Some(l) = self.estado().buscar(lectura) {
            l.nota = nota.to_string();
        }
    }

    fn mandar(&self, tramas: &[Vec<u8>], pausa_entre: Duration) -> Result<(), String> {
        let mut envio = bloquear(&self.0.envio);
        let Some(c) = envio.as_mut() else { return Err("no se pudo abrir la placa para transmitir".into()) };
        for t in tramas {
            c.mandar(t)?;
            if !pausa_entre.is_zero() {
                std::thread::sleep(pausa_entre);
            }
        }
        Ok(())
    }

    fn consultar_sadp(&self, e: &mut Estado) {
        let ip_placa = &self.0.placa.ip;
        let origen: Ipv4Addr = if !ip_placa.is_empty() && !ip_placa.starts_with("0.") && !ip_placa.starts_with("127.")
            && !ip_placa.starts_with("169.254.")
        {
            ip_placa.parse().unwrap_or(Ipv4Addr::new(169, 254, 1, 1))
        } else {
            let azar = (ahora() * 1e6) as u64;
            Ipv4Addr::new(169, 254, (azar % 254 + 1) as u8, (azar / 254 % 254 + 1) as u8)
        };
        let consulta = consulta_sadp();
        let trama = trama_udp(&e.mac_propia, SADP_MAC, origen, Ipv4Addr::from(SADP_GRUPO), SADP_PUERTO, SADP_PUERTO, 1,
                              consulta.as_bytes());
        if self.mandar(&[trama], Duration::ZERO).is_ok() {
            e.lectura.consultas_sadp += 1;
            e.lectura.ultima_sadp = ahora();
            e.enviados.sumar("SADP", 1);
        }
    }

    /// Pregunta por ARP «¿quién tiene esta IP?», de a lote, y para en cuanto el equipo contesta. Las preguntas salen
    /// con IP de origen 0.0.0.0: la notebook no ocupa ninguna IP. Devuelve (mensaje, si contestó).
    fn barrer(&self, lectura: u64, ips: &[String], lote: usize, pausa: f64, progreso: &dyn Fn(usize, usize),
              cancelado: &dyn Fn() -> bool, automatico: bool) -> (String, bool) {
        let (antes, tramas_antes) = {
            let e = self.estado();
            (e.lectura.analizador.respuestas_arp(), e.lectura.tramas_equipo)
        };
        let mac_propia = self.estado().mac_propia.clone();
        for (n, grupo) in ips.chunks(lote).enumerate() {
            {
                let mut e = self.estado();
                if e.lectura.id != lectura || cancelado() {
                    return ("barrido cancelado".into(), false);
                }
                if e.lectura.analizador.respuestas_arp() > antes {
                    return ("el equipo contestó".into(), true);
                }
                let r = e.lectura.analizador.resultado();
                if !e.puede_transmitir(self.0.transmitir, &r, &e.lectura) {
                    return ("frené: del otro lado hay más de un equipo o un switch, o se cortó el link".into(), false);
                }
                if automatico && e.lectura.tramas_equipo > tramas_antes {
                    return ("paré: el equipo empezó a hablar solo".into(), false);
                }
            }
            let tramas: Vec<Vec<u8>> = grupo.iter().filter_map(|d| d.parse().ok()).map(|d| trama_arp(&mac_propia, d)).collect();
            if let Err(error) = self.mandar(&tramas, Duration::from_millis(1)) {
                return (format!("falló ({error})"), false);
            }
            self.estado().enviados.sumar("ARP", tramas.len() as u64);
            progreso(((n + 1) * lote).min(ips.len()), ips.len());
            std::thread::sleep(Duration::from_secs_f64(pausa));
        }
        std::thread::sleep(Duration::from_millis(500));
        if self.estado().lectura.analizador.respuestas_arp() > antes {
            return ("el equipo contestó".into(), true);
        }
        (format!("nadie contestó en {} direcciones", ips.len()), false)
    }

    /// Hilo: pregunta por las IPs de la base y las de fábrica, de a 32.
    fn barrido_automatico(&self, lectura: u64) {
        let ips = {
            let mut e = self.estado();
            let mut ips = e.base.as_ref().map(|b| b.ips()).unwrap_or_default();
            for (ip, _) in IPS_DE_FABRICA {
                if !ips.iter().any(|x| x == ip) {
                    ips.push(ip.to_string());
                }
            }
            if let Some(l) = e.buscar(lectura) {
                l.aviso_arp = format!("ARP automático: preguntando por las {} IPs de la base…", ips.len());
            }
            ips
        };
        let (mensaje, contesto) = self.barrer(lectura, &ips, 32, 0.05, &|_, _| {}, &|| false, true);
        let mut e = self.estado();
        let Some(l) = e.buscar(lectura) else { return };
        l.barridos += 1;
        l.ultimo_barrido = ahora();
        l.barrido_en_curso = false;
        if contesto {
            let ip = l.analizador.resultado().ip;
            l.aviso_arp = if ip.is_empty() { "ARP automático: el equipo contestó".into() }
                          else { format!("ARP automático: el equipo contestó desde {ip}") };
        } else {
            let otra_vez = l.barridos < MAX_BARRIDOS_AUTO && !mensaje.starts_with("paré") && !mensaje.starts_with("barrido cancelado");
            l.aviso_arp = format!("ARP automático: {mensaje}{}",
                                  if otra_vez { format!(". Vuelvo a preguntar en {ESPERA_ENTRE_BARRIDOS:.0} s si sigue sin decir su IP.") }
                                  else { ".".into() });
        }
    }

    /// El botón «Buscar IP por ARP»: de a 128, primero las IPs de la base y después las de las redes.
    pub fn barrido_arp(&self, redes: &[String], progreso: &dyn Fn(usize, usize), cancelado: &dyn Fn() -> bool) -> Result<String, String> {
        let mut ips: Vec<String> = Vec::new();
        {
            let e = self.estado();
            if let Some(b) = &e.base {
                ips.extend(b.ips());
            }
        }
        for red in redes {
            for h in hosts(red)? {
                ips.push(h.to_string());
            }
            if ips.len() > 8192 * 2 {
                break;
            }
        }
        let mut vistas = std::collections::HashSet::new();
        ips.retain(|ip| vistas.insert(ip.clone()));
        if ips.len() > 8192 {
            return Err("demasiadas direcciones: usá redes de /20 o más chicas".into());
        }
        let lectura = {
            let mut e = self.estado();
            if e.lectura.barrido_en_curso {
                return Ok("Ya hay una consulta ARP en curso.".into());
            }
            e.lectura.barrido_en_curso = true;
            e.lectura.id
        };
        let (mensaje, contesto) = self.barrer(lectura, &ips, 128, 0.15, progreso, cancelado, false);
        if let Some(l) = self.estado().buscar(lectura) {
            l.barrido_en_curso = false;
        }
        Ok(if contesto {
            "El equipo respondió al barrido ARP.".into()
        } else if mensaje.starts_with("nadie") {
            format!("Nadie respondió en {} direcciones: el equipo está apagado, o su IP está en otra red.", ips.len())
        } else {
            let mut c = mensaje.chars();
            c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() + "."
        })
    }

    /// Corta la escucha. Devuelve todas las lecturas sin guardar: terminadas, pendiente y la del cable actual.
    pub fn detener(&self) -> Vec<Lectura> {
        self.0.parar.store(true, Ordering::Relaxed);
        if let Some(h) = bloquear(&self.0.hilo).take() {
            let _ = h.join();
        }
        let mut e = self.estado();
        if let Some(espera) = e.en_espera.take() {
            for (crudo, momento) in espera {
                e.lectura.recibir(&crudo, momento);
            }
        }
        let mut listas = std::mem::take(&mut e.terminadas);
        if let Some(p) = e.pendiente.take() {
            listas.push(p);
        }
        let nueva = e.nueva_lectura();
        listas.push(std::mem::replace(&mut e.lectura, nueva));
        for l in &mut listas {
            l.cerrar();
        }
        listas
    }
}

/// Los hosts de una red escrita como «10.0.10.0/23».
pub fn hosts(red: &str) -> Result<Vec<Ipv4Addr>, String> {
    let (direccion, prefijo) = red.trim().split_once('/').unwrap_or((red.trim(), "32"));
    let ip: Ipv4Addr = direccion.trim().parse().map_err(|_| format!("«{red}» no es una red (ejemplo: 10.0.10.0/23)"))?;
    let prefijo: u32 = prefijo.trim().parse().ok().filter(|p| *p <= 32).ok_or(format!("«{red}»: el /prefijo va de 0 a 32"))?;
    let mascara = if prefijo == 0 { 0 } else { u32::MAX << (32 - prefijo) };
    let red_n = u32::from(ip) & mascara;
    let cantidad = 1u64 << (32 - prefijo);
    if cantidad > 1 << 16 {
        return Err("demasiadas direcciones: usá redes de /20 o más chicas".into());
    }
    if prefijo >= 31 {
        return Ok((0..cantidad).map(|i| Ipv4Addr::from(red_n + i as u32)).collect());
    }
    Ok((1..cantidad - 1).map(|i| Ipv4Addr::from(red_n + i as u32)).collect())
}

/// Pregunta SADP «¿quién está?»: los Hikvision contestan con modelo, serie, MAC e IP, sin pedir clave.
fn consulta_sadp() -> String {
    let t = (ahora() * 1e6) as u128;
    let hex = format!("{:032X}", t.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C834));
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><Probe><Uuid>{}-{}-{}-{}-{}</Uuid><Types>inquiry</Types></Probe>",
            &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn bytes_mac(texto: &str) -> [u8; 6] {
    let mut m = [0u8; 6];
    for (i, parte) in texto.split(':').take(6).enumerate() {
        m[i] = u8::from_str_radix(parte, 16).unwrap_or(0);
    }
    m
}

fn suma(datos: &[u8], inicial: u32) -> u16 {
    let mut s = inicial;
    for par in datos.chunks(2) {
        s += u16::from_be_bytes([par[0], *par.get(1).unwrap_or(&0)]) as u32;
    }
    while s >> 16 != 0 {
        s = (s & 0xFFFF) + (s >> 16);
    }
    !(s as u16)
}

#[allow(clippy::too_many_arguments)]
fn trama_udp(mac_origen: &str, mac_destino: [u8; 6], origen: Ipv4Addr, destino: Ipv4Addr, sport: u16, dport: u16, ttl: u8,
             carga: &[u8]) -> Vec<u8> {
    let mut t = Vec::with_capacity(42 + carga.len());
    t.extend_from_slice(&mac_destino);
    t.extend_from_slice(&bytes_mac(mac_origen));
    t.extend_from_slice(&[0x08, 0x00]);
    let largo_udp = (8 + carga.len()) as u16;
    let mut ip = vec![0x45, 0, 0, 0, 0, 1, 0, 0, ttl, 17, 0, 0];
    ip[2..4].copy_from_slice(&(20 + largo_udp).to_be_bytes());
    ip.extend_from_slice(&origen.octets());
    ip.extend_from_slice(&destino.octets());
    let chequeo = suma(&ip, 0);
    ip[10..12].copy_from_slice(&chequeo.to_be_bytes());
    let mut udp = Vec::with_capacity(largo_udp as usize);
    udp.extend_from_slice(&sport.to_be_bytes());
    udp.extend_from_slice(&dport.to_be_bytes());
    udp.extend_from_slice(&largo_udp.to_be_bytes());
    udp.extend_from_slice(&[0, 0]);
    udp.extend_from_slice(carga);
    let mut pseudo = Vec::new();
    pseudo.extend_from_slice(&origen.octets());
    pseudo.extend_from_slice(&destino.octets());
    pseudo.extend_from_slice(&[0, 17]);
    pseudo.extend_from_slice(&largo_udp.to_be_bytes());
    pseudo.extend_from_slice(&udp);
    let c = match suma(&pseudo, 0) { 0 => 0xFFFF, x => x };
    udp[6..8].copy_from_slice(&c.to_be_bytes());
    t.extend_from_slice(&ip);
    t.extend_from_slice(&udp);
    t
}

/// ARP «¿quién tiene `destino`?» con IP de origen 0.0.0.0 (como las pruebas de RFC 5227).
fn trama_arp(mac_propia: &str, destino: Ipv4Addr) -> Vec<u8> {
    let propia = bytes_mac(mac_propia);
    let mut t = vec![0xFF; 6];
    t.extend_from_slice(&propia);
    t.extend_from_slice(&[0x08, 0x06, 0x00, 0x01, 0x08, 0x00, 6, 4, 0x00, 0x01]);
    t.extend_from_slice(&propia);
    t.extend_from_slice(&[0, 0, 0, 0]);
    t.extend_from_slice(&[0; 6]);
    t.extend_from_slice(&destino.octets());
    t
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn redes_y_tramas() {
        assert_eq!(hosts("10.0.0.0/30").unwrap(), vec![Ipv4Addr::new(10, 0, 0, 1), Ipv4Addr::new(10, 0, 0, 2)]);
        assert_eq!(hosts("192.168.1.0/23").unwrap().len(), 510);
        assert!(hosts("10.0.0.0/8").is_err());
        let arp = trama_arp("02:00:00:00:00:99", Ipv4Addr::new(10, 0, 0, 7));
        assert_eq!(arp.len(), 42);
        assert_eq!(&arp[38..42], &[10, 0, 0, 7]);
        let udp = trama_udp("02:00:00:00:00:99", SADP_MAC, Ipv4Addr::new(169, 254, 1, 2), Ipv4Addr::from(SADP_GRUPO),
                            37020, 37020, 1, b"hola");
        assert_eq!(suma(&udp[14..34], 0), 0, "el checksum IP cierra");
        assert!(consulta_sadp().contains("<Types>inquiry</Types>"));
    }

    fn arp_de(mac: &str, ip: &str) -> Vec<u8> {
        let m = bytes_mac(mac);
        let o: Ipv4Addr = ip.parse().unwrap();
        let mut t = vec![0xFF; 6];
        t.extend_from_slice(&m);
        t.extend_from_slice(&[0x08, 0x06, 0x00, 0x01, 0x08, 0x00, 6, 4, 0x00, 0x01]);
        t.extend_from_slice(&m);
        t.extend_from_slice(&o.octets());
        t.extend_from_slice(&[0; 6]);
        t.extend_from_slice(&o.octets());
        t
    }

    fn escucha() -> Escucha {
        let placa = Placa { nombre: "Prueba".into(), descripcion: String::new(), mac: "02:00:00:00:00:99".into(), ip: String::new(),
                            dispositivo: String::new(), luid: 0, secundaria: false };
        Escucha::sin_captura(placa, None, Arc::new(Oui::new()))
    }

    const A: &str = "00:11:22:00:00:0a";
    const B: &str = "00:11:22:00:00:0b";

    /// Las secuencias de cortes de la versión 1.1: un corte del propio equipo no corta la lectura.
    #[test]
    fn cortes_de_link() {
        // corte corto y vuelve a hablar el mismo equipo: sigue la misma lectura
        let e = escucha();
        e.trama(&arp_de(A, "10.0.0.1"), 1.0);
        let id = e.estado().lectura.id;
        e.estado().link_cayo(true);
        e.trama(&arp_de(A, "10.0.0.1"), 2.0);
        assert_eq!(e.estado().lectura.id, id);
        assert!(e.estado().retirar_terminadas().is_empty());

        // corte corto pero habla otro: cambiaron el cable rápido
        e.estado().link_cayo(true);
        e.trama(&arp_de(B, "10.0.0.2"), 3.0);
        let terminadas = e.estado().retirar_terminadas();
        assert_eq!(terminadas.len(), 1);
        assert!(terminadas[0].analizador.tiene(A) && e.estado().lectura.analizador.tiene(B));

        // corte largo y vuelve el mismo: sigue la lectura pendiente
        let id_b = e.estado().lectura.id;
        e.estado().cortar(false);
        assert!(e.estado().pendiente.is_some());
        e.trama(&arp_de(B, "10.0.0.2"), 10.0);
        assert_eq!(e.estado().lectura.id, id_b);
        assert!(e.estado().pendiente.is_none());

        // corte largo y habla otro: la pendiente se guarda
        e.estado().cortar(false);
        e.trama(&arp_de(A, "10.0.0.1"), 20.0);
        let terminadas = e.estado().retirar_terminadas();
        assert_eq!(terminadas.len(), 1);
        assert_eq!(terminadas[0].id, id_b);

        // nadie vuelve a hablar: la pendiente se guarda al vencer la espera
        e.estado().cortar(false);
        e.estado().espera_pendiente = 0.0;
        assert_eq!(e.estado().retirar_terminadas().len(), 1);

        // un cable sin ningún equipo: se descarta, salvo que haya tenido link un buen rato
        e.estado().cortar(false);
        assert!(e.estado().retirar_terminadas().is_empty());
        e.estado().cortar(true);
        assert_eq!(e.estado().retirar_terminadas().len(), 1);

        // al terminar se entregan la actual y todo lo que quedaba
        e.trama(&arp_de(B, "10.0.0.2"), 30.0);
        assert_eq!(e.detener().len(), 1);
    }

    #[test]
    fn el_tic_arma_el_resultado_y_la_pendiente() {
        let e = escucha();
        e.trama(&arp_de(A, "10.0.0.1"), 1.0);
        let t = e.tic(false);
        assert_eq!((t.r.ip.as_str(), t.r.equipos, t.pendiente.is_none()), ("10.0.0.1", 1, true));
        e.estado().cortar(false);
        let t = e.tic(false);
        assert_eq!(t.r.equipos, 0);
        assert_eq!(t.pendiente.map(|p| p.0.ip), Some("10.0.0.1".to_string()));
        e.poner_nota(t.lectura, "boca 3");
        assert_eq!(e.tic(false).nota, "boca 3");
    }
}
