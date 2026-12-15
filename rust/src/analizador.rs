//! Análisis de tramas: junta, por MAC de origen, todo lo que el equipo dice de sí mismo (ARP, DHCP, LLDP, CDP,
//! NetBIOS, mDNS, SSDP, SADP, ONVIF) y arma el resultado. Es la clase `Analizador` de captura_equipo.py.

use crate::base::Base;
use crate::reglas::{self, *};
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::{Arc, LazyLock};

pub const STP: &str = "01:80:c2:00:00:00";
pub const CDP: &str = "01:00:0c:cc:cc:cc";
pub const SADP_PUERTO: u16 = 37020;
/// Lo buscan los cargadores de arranque de Hikvision: la IP con que preguntan es provisoria.
pub const SERVIDORES_TFTP: [&str; 3] = ["192.0.0.128", "172.9.18.80", "192.168.1.128"];
/// IPs de fábrica. Ubiquiti: la usa un UniFi cuando pide DHCP y nadie le contesta.
pub const IPS_DE_FABRICA: [(&str, &str); 4] = [
    ("192.168.1.64", "Hikvision"),
    ("192.0.0.64", "Hikvision (firmware viejo)"),
    ("192.168.1.108", "Dahua"),
    ("192.168.1.20", "Ubiquiti"),
];
const ORDEN_FUENTES_IP: &[&str] = &["SADP", "ARP", "LLDP", "CDP", "ONVIF", "mDNS", "NetBIOS", "SSDP", "tráfico IP",
                                     "DHCP (IP actual)", "DHCP (pide", "arranque"];
const ORDEN_FUENTES_NOMBRE: &[&str] = &["LLDP", "CDP", "DHCP", "NetBIOS", "mDNS", "ONVIF"];
const PARECIDOS: [[&str; 2]; 2] = [[CAMARA, NVR], [PC, SERVIDOR]];

pub fn de_fabrica(ip: &str) -> Option<&'static str> {
    IPS_DE_FABRICA.iter().find(|(i, _)| *i == ip).map(|(_, m)| *m)
}

static MODELOS_HIKVISION: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (Regex::new(r"(?i)^(I?DS-2C|DS-2D|DS-2T|DS-2X|IPC|CS-)").unwrap(), CAMARA), // CS-: cámaras EZVIZ
        (Regex::new(r"(?i)^(I?DS-7|DS-8|DS-9|I?DS-96)").unwrap(), NVR),
        (Regex::new(r"(?i)^DS-K").unwrap(), RELOJ),
        (Regex::new(r"(?i)^DS-3E").unwrap(), SWITCH),
    ]
});
static SCOPES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(?:\w+:)?Scopes[^>]*>([^<]*)<").unwrap());
static XADDRS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(?:\w+:)?XAddrs[^>]*>([^<]*)<").unwrap());

pub fn rango(fuente: &str, orden: &[&str]) -> usize {
    orden.iter().position(|p| fuente.starts_with(p)).unwrap_or(orden.len())
}

pub fn mac(b: &[u8]) -> String {
    b.iter().take(6).map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(":")
}

pub fn ip(b: &[u8]) -> String {
    b.iter().take(4).map(|x| x.to_string()).collect::<Vec<_>>().join(".")
}

/// Texto legible de un campo binario: sin ceros ni caracteres de control (como `str.isprintable()`).
pub fn texto(b: &[u8]) -> String {
    String::from_utf8_lossy(b).chars().filter(|c| imprimible(*c)).collect::<String>().trim().to_string()
}

fn imprimible(c: char) -> bool {
    if c == ' ' {
        return true;
    }
    if c.is_control() || c.is_whitespace() {
        return false;
    }
    !matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
        | '\u{E000}'..='\u{F8FF}')
}

/// (nombre, sufijo) de un nombre NetBIOS codificado (32 letras de la A a la P).
pub fn nombre_netbios(b: &[u8]) -> Option<(String, u8)> {
    if b.len() < 33 || b[0] != 32 || b[1..33].iter().any(|x| !(0x41..=0x50).contains(x)) {
        return None;
    }
    let crudo: Vec<u8> = (1..33).step_by(2).map(|i| ((b[i] - 0x41) << 4) | (b[i + 1] - 0x41)).collect();
    let nombre: String = crudo[..15].iter().map(|&c| if c.is_ascii() { c as char } else { '\u{FFFD}' }).collect();
    Some((nombre.trim().to_string(), crudo[15]))
}

/// Error de trama corta o mal armada (en Python: struct.error / IndexError / ValueError).
struct Malformada;
type R<T> = Result<T, Malformada>;

fn byte(c: &[u8], i: usize) -> R<u8> {
    c.get(i).copied().ok_or(Malformada)
}
fn u16_en(c: &[u8], i: usize) -> R<u16> {
    Ok(u16::from_be_bytes([byte(c, i)?, byte(c, i + 1)?]))
}
fn u32_en(c: &[u8], i: usize) -> R<u32> {
    Ok(u32::from_be_bytes([byte(c, i)?, byte(c, i + 1)?, byte(c, i + 2)?, byte(c, i + 3)?]))
}
/// `c[a:b]` de Python: nunca falla, se recorta.
fn tramo(c: &[u8], a: usize, b: usize) -> &[u8] {
    let fin = b.min(c.len());
    if a >= fin { &[] } else { &c[a..fin] }
}
fn desde(c: &[u8], a: usize) -> &[u8] {
    tramo(c, a, c.len())
}

/// Contador que recuerda el orden de llegada (como `collections.Counter`).
#[derive(Default, Clone, Debug)]
pub struct Contador(pub Vec<(String, u64)>);

impl Contador {
    pub fn sumar(&mut self, clave: &str, n: u64) {
        match self.0.iter_mut().find(|(k, _)| k == clave) {
            Some(par) => par.1 += n,
            None => self.0.push((clave.to_string(), n)),
        }
    }
    pub fn get(&self, clave: &str) -> u64 {
        self.0.iter().find(|(k, _)| k == clave).map(|(_, n)| *n).unwrap_or(0)
    }
    /// De mayor a menor; a igual cantidad, en el orden de llegada.
    pub fn mas_comunes(&self) -> Vec<(String, u64)> {
        let mut v = self.0.clone();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v
    }
}

#[derive(Clone, Debug)]
pub struct VistaIp {
    pub fuente: String,
    pub primera: f64,
    pub ultima: f64,
}

/// Lo que se escuchó de una MAC.
/// Lo que un switch dice por LLDP/CDP del puerto donde está el cable: conectando la notebook a cualquier boca se ve
/// cuál es, su VLAN, la velocidad y el PoE. No entra en el resultado de la identificación (no cambia la lectura).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InfoPuerto {
    /// «LLDP» o «CDP»; vacío si ese equipo no se presentó como switch
    pub protocolo: String,
    pub switch: String,
    pub ip: String,
    pub puerto: String,
    pub descripcion: String,
    pub vlan: Option<u16>,
    pub vlans: Vec<(u16, String)>,
    pub voz: Option<u16>,
    pub enlace: String,
    pub poe: String,
    pub modelo: String,
}

/// El tipo de enlace (dot3MauType, RFC 4836) de los que se ven en una red de oficina.
fn mau(n: u16) -> String {
    match n {
        10 => "10 Mbps half".into(),
        11 => "10 Mbps full".into(),
        15 => "100 Mbps half".into(),
        16 => "100 Mbps full".into(),
        21 | 23 | 25 | 27 | 29 => "1000 Mbps half".into(),
        22 | 24 | 26 | 28 | 30 => "1000 Mbps full".into(),
        31..=39 => "10 Gbps".into(),
        n => format!("tipo {n}"),
    }
}

#[derive(Clone, Debug)]
pub struct Equipo {
    pub mac: String,
    pub fabricante: String,
    pub tramas: u64,
    pub ips: Vec<(String, VistaIp)>,
    pub nombres: Vec<(String, String)>,
    pub datos: Vec<(String, String)>,
    pub protocolos: Contador,
    pub capacidades: Vec<&'static str>,
    pub switch: Vec<String>,
    pub vlans: BTreeSet<u16>,
    pub pregunta_por: Contador,
    pub sadp: bool,
    pub respuestas_arp: u64,
    pub puerto: InfoPuerto,
}

impl Equipo {
    fn nuevo(mac: String, fabricante: String) -> Equipo {
        Equipo { mac, fabricante, tramas: 0, ips: vec![], nombres: vec![], datos: vec![], protocolos: Contador::default(),
                 capacidades: vec![], switch: vec![], vlans: BTreeSet::new(), pregunta_por: Contador::default(),
                 sadp: false, respuestas_arp: 0, puerto: InfoPuerto::default() }
    }
    fn dato(&self, clave: &str) -> &str {
        self.datos.iter().find(|(k, _)| k == clave).map(|(_, v)| v.as_str()).unwrap_or("")
    }
}

/// El resultado de una lectura, con las mismas claves que el dict de Python (así se comparan las dos versiones).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Resultado {
    pub linea: String,
    pub avisos: Vec<String>,
    pub detalle: Vec<String>,
    pub ip: String,
    pub nombre: String,
    pub tipo: String,
    pub marca: String,
    pub modelo: String,
    pub mac: String,
    pub fuente_nombre: String,
    pub equipos: usize,
    pub segundos: i64,
    pub puede_transmitir: bool,
    pub pedir_sadp: bool,
    pub identificado: bool,
    pub grabado: String,
    pub categoria: String,
    pub respaldo: bool,
    /// el puerto del switch donde está el cable, si algún switch lo anunció (no va al JSON: es igual que en Python)
    #[serde(skip)]
    pub puerto: Option<InfoPuerto>,
}

pub struct Analizador {
    pub mac_propia: String,
    oui: Arc<Oui>,
    base: Option<Arc<Base>>,
    pub inicio: Option<f64>,
    pub momento: f64,
    /// segundo en que habló el primer equipo
    pub primera: Option<f64>,
    pub equipos: Vec<Equipo>,
    indice: HashMap<String, usize>,
}

impl Analizador {
    pub fn new(mac_propia: &str, oui: Arc<Oui>, base: Option<Arc<Base>>, inicio: Option<f64>) -> Analizador {
        Analizador { mac_propia: mac_propia.to_lowercase(), oui, base, inicio, momento: 0.0, primera: None,
                     equipos: vec![], indice: HashMap::new() }
    }

    pub fn tiene(&self, mac: &str) -> bool {
        self.indice.contains_key(mac)
    }

    pub fn respuestas_arp(&self) -> u64 {
        self.equipos.iter().map(|e| e.respuestas_arp).sum()
    }

    pub fn procesar(&mut self, crudo: &[u8], momento: f64) {
        let inicio = *self.inicio.get_or_insert(momento);
        self.momento = momento - inicio;
        self.trama(crudo);
        if self.primera.is_none() && !self.equipos.is_empty() {
            self.primera = Some(self.momento);
        }
    }

    fn trama(&mut self, c: &[u8]) {
        if c.len() < 14 {
            return;
        }
        let (destino, origen) = (mac(&c[0..6]), mac(&c[6..12]));
        if origen == self.mac_propia || c[6] & 1 != 0 {
            return; // lo propio y las MAC de grupo no son equipos
        }
        let mut tipo = u16::from_be_bytes([c[12], c[13]]);
        let mut cuerpo = &c[14..];
        let mut vlan = 0u16;
        while (tipo == 0x8100 || tipo == 0x88A8) && cuerpo.len() >= 4 {
            vlan = u16::from_be_bytes([cuerpo[0], cuerpo[1]]) & 0x0FFF;
            tipo = u16::from_be_bytes([cuerpo[2], cuerpo[3]]);
            cuerpo = &cuerpo[4..];
        }
        let i = match self.indice.get(&origen) {
            Some(i) => *i,
            None => {
                let fabricante = if c[6] & 2 != 0 { String::new() } else { buscar_fabricante(&origen, &self.oui) };
                self.equipos.push(Equipo::nuevo(origen.clone(), fabricante));
                self.indice.insert(origen, self.equipos.len() - 1);
                self.equipos.len() - 1
            }
        };
        let momento = self.momento;
        let eq = &mut self.equipos[i];
        eq.tramas += 1;
        if vlan != 0 {
            eq.vlans.insert(vlan);
        }
        let r = match tipo {
            0x0806 => arp(eq, cuerpo, momento),
            0x0800 => ipv4(eq, cuerpo, momento),
            0x88CC => lldp(eq, cuerpo, momento),
            0x888E => {
                eq.protocolos.sumar("802.1X", 1);
                Ok(())
            }
            0x8809 if cuerpo.first() == Some(&1) => {
                eq.protocolos.sumar("LACP", 1);
                switch(eq, "manda LACP (agregación de enlaces)");
                Ok(())
            }
            0x86DD => {
                eq.protocolos.sumar("IPv6", 1);
                Ok(())
            }
            t if t <= 1500 && destino == STP => {
                eq.protocolos.sumar("STP", 1);
                switch(eq, "manda BPDU de spanning tree");
                Ok(())
            }
            t if t <= 1500 && destino == CDP && cuerpo.get(..8) == Some(b"\xaa\xaa\x03\x00\x00\x0c\x20\x00") => {
                cdp(eq, &cuerpo[8..], momento)
            }
            _ => {
                eq.protocolos.sumar("otros", 1);
                Ok(())
            }
        };
        if r.is_err() {
            eq.protocolos.sumar("tramas malformadas", 1);
        }
    }

    /// El resultado de lo escuchado. Como en Python, si la base le cambia el nombre al equipo, el que anunciaba él queda
    /// guardado entre sus datos («Nombre que anuncia»), así que esto modifica el analizador.
    pub fn resultado(&mut self) -> Resultado {
        let mut orden: Vec<usize> = (0..self.equipos.len()).collect();
        orden.sort_by(|a, b| peso(&self.equipos[*b]).cmp(&peso(&self.equipos[*a])));
        let senales: Vec<String> = orden.iter().flat_map(|i| self.equipos[*i].switch.iter().cloned()).collect();
        let mut r = Resultado {
            equipos: orden.len(),
            segundos: self.momento as i64,
            puede_transmitir: senales.is_empty() && orden.len() <= 1,
            ..Default::default()
        };
        r.puerto = orden.iter().map(|i| &self.equipos[*i].puerto).find(|p| !p.protocolo.is_empty()).cloned();
        let Some(&principal) = orden.first() else { return r };
        let p = &self.equipos[principal].clone();
        let (mut tipo, mut porque) = tipo_de(p);
        let (ip_eq, fuente_ip) = ip_principal(p);
        let la_marca = reglas::marca(&p.fabricante);
        let modelo = p.dato("Modelo").to_string();
        let anunciado = p.nombres.iter().min_by_key(|(_, f)| rango(f, ORDEN_FUENTES_NOMBRE));
        let (mut nombre, mut fuente_nombre) = anunciado.cloned().unwrap_or_default();
        if !nombre.is_empty() && sin_acentos(&nombre) == sin_acentos(&modelo) {
            // los teléfonos anuncian el modelo como nombre
            nombre.clear();
            fuente_nombre.clear();
        }
        let mut avisos = Vec::new();

        // ---------- cruce con la base ----------
        let arrancando = fuente_ip.starts_with("arranque");
        let fabrica = de_fabrica(&ip_eq);
        let respaldo = fabrica.is_some() && p.protocolos.get("DHCP") > 0; // pide IP, nadie contesta: usa la de fábrica
        if arrancando {
            avisos.push(format!("Está arrancando: {ip_eq} es una IP provisoria del cargador de arranque. La IP real aparece \
                                 cuando termina (una cámara tarda 1 o 2 minutos)"));
        } else if respaldo {
            avisos.push(format!("{ip_eq} es la IP de respaldo de {}: el equipo pide IP por DHCP y acá nadie le contesta. En \
                                 la red va a tener la que le dé el DHCP de su VLAN (no se cruza con la base)", fabrica.unwrap()));
        } else if let Some(f) = fabrica {
            avisos.push(format!("{ip_eq} es la IP de fábrica de {f}: el equipo nunca se configuró (no se cruza con la base)"));
        } else if let Some(base) = self.base.as_ref().filter(|_| !ip_eq.is_empty() || !p.mac.is_empty()) {
            if let Some(e) = base.buscar(&ip_eq, &p.mac) {
                r.grabado = e.donde.clone();
                if r.grabado.starts_with("graba") && (tipo == CAMARA || tipo == DESCONOCIDO) {
                    tipo = NVR;
                    porque = "el listado de cámaras dice que graba cámaras".into();
                }
                let distintos = e.tipo.is_some_and(|tb| {
                    tipo != DESCONOCIDO && tipo != tb && !PARECIDOS.iter().any(|g| g.contains(&tipo) && g.contains(&tb))
                });
                if distintos {
                    // no se le pone al equipo un nombre que la base le da a otra cosa
                    avisos.push(format!("La base dice «{}» ({}, {}), pero el equipo es {} {}: IP duplicada o export viejo",
                                        if e.nombre.is_empty() { "sin nombre" } else { &e.nombre }, e.fuente,
                                        corto(e.tipo.unwrap()).to_lowercase(), corto(tipo).to_lowercase(), la_marca));
                    r.grabado.clear();
                } else if e.nombre.is_empty() {
                    if nombre.is_empty() && e.tipo != Some(NVR) {
                        fuente_nombre = format!("base: {} (cargada sin nombre)", e.fuente);
                    }
                } else if !nombre.is_empty() && nombre.to_lowercase() == e.nombre.to_lowercase() {
                    fuente_nombre = format!("base: {}, coincide con {}", e.fuente, fuente_nombre);
                } else {
                    let datos = &mut self.equipos[principal].datos;
                    if !nombre.is_empty() && !datos.iter().any(|(k, _)| k == "Nombre que anuncia") {
                        datos.push(("Nombre que anuncia".into(), format!("{nombre} ({fuente_nombre})")));
                    }
                    nombre = e.nombre.clone();
                    fuente_nombre = format!("base: {}", e.fuente);
                }
                if !distintos && fuente_ip.starts_with("DHCP (pide") {
                    fuente_nombre.push_str(", por la IP que tenía antes");
                }
                if !e.otros.is_empty() {
                    let primeros: Vec<&str> = e.otros.iter().take(4).map(String::as_str).collect();
                    avisos.push(format!("La IP {ip_eq} figura con otros nombres en la base: {}", primeros.join(", ")));
                }
            }
        }

        // ---------- línea principal ----------
        let entre = if !la_marca.is_empty() && modelo.to_lowercase().contains(&la_marca.to_lowercase()) {
            modelo.clone()
        } else {
            [la_marca.as_str(), modelo.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ")
        };
        let parentesis = if entre.is_empty() { String::new() } else { format!(" ({entre})") };
        if !senales.is_empty() {
            r.linea = format!("Del otro lado hay un switch{}{}{}{}",
                              if nombre.is_empty() { String::new() } else { format!(" {nombre}") }, parentesis,
                              if ip_eq.is_empty() { String::new() } else { format!(" · {ip_eq}") },
                              if orden.len() > 1 { format!(" · se ven {} equipos", orden.len()) } else { String::new() });
        } else {
            let mut palabra_tipo = if tipo != DESCONOCIDO { corto(tipo).to_string() } else { "Equipo".to_string() };
            let prefijo = format!("{}", sin_acentos(&palabra_tipo));
            let nombre_plano = sin_acentos(&nombre);
            if nombre_plano.starts_with(&prefijo)
                && nombre_plano[prefijo.len()..].starts_with([' ', '_', '-'])
            {
                palabra_tipo.clear(); // no «PC PC-01», sí «PC-01»
            }
            let mut que = [palabra_tipo.as_str(), nombre.as_str()].iter().filter(|x| !x.is_empty()).copied()
                .collect::<Vec<_>>().join(" ");
            let mut donde = if !ip_eq.is_empty() && fuente_ip.starts_with("DHCP (pide") {
                format!("pide IP por DHCP (antes tenía {ip_eq})")
            } else if arrancando {
                format!("arrancando (IP provisoria {ip_eq})")
            } else if respaldo {
                format!("pide IP por DHCP (sin respuesta: usa la de fábrica {ip_eq})")
            } else if !ip_eq.is_empty() {
                ip_eq.clone()
            } else {
                "todavía sin IP".to_string()
            };
            if r.grabado.starts_with("graba") {
                donde.push_str(&format!(" · {}", r.grabado));
            } else if nombre.is_empty() && !r.grabado.is_empty() {
                que.push_str(" sin nombre");
                donde.push_str(&format!(" · {}", r.grabado));
            }
            r.linea = format!("{que}{parentesis} · {donde}");
            if orden.len() >= MUCHAS_MACS && tipo != AP && tipo != TELEFONO {
                r.linea = format!("Varios equipos en el cable ({}): probablemente un switch no administrable", orden.len());
                tipo = SWITCH_OCULTO;
                porque = format!("{} MACs distintas y ningún switch que se presente", orden.len());
            } else if orden.len() > 1 && tipo != AP && tipo != TELEFONO {
                avisos.push(format!("Hablaron {} equipos por este cable: ¿un switch chico, o una PC con máquinas virtuales?",
                                    orden.len()));
            }
        }

        // ---------- avisos del equipo ----------
        if p.fabricante.to_lowercase().contains("hikvision") && !p.sadp && !(!modelo.is_empty() && !ip_eq.is_empty()) {
            r.pedir_sadp = r.puede_transmitir;
            if modelo.is_empty() {
                avisos.push("Hikvision sin respuesta SADP todavía: el modelo dice si es cámara, NVR o terminal".into());
            }
        }
        if p.dato("Activado").starts_with("no") {
            avisos.push("SADP: el equipo nunca se activó (sin configurar)".into());
        }
        if u8::from_str_radix(&p.mac[..2], 16).unwrap_or(0) & 2 != 0 {
            avisos.push("MAC aleatoria o local: la MAC no dice la marca".into());
        }
        if ip_eq.starts_with("169.254.") {
            avisos.push("Tiene IP automática (169.254): está por DHCP y no encontró servidor".into());
        }
        if !p.vlans.is_empty() {
            let v: Vec<String> = p.vlans.iter().map(|x| x.to_string()).collect();
            avisos.push(format!("Manda tramas etiquetadas en la VLAN {}", v.join(", ")));
        }

        r.ip = if arrancando || respaldo { String::new() } else { ip_eq.clone() };
        r.respaldo = respaldo;
        r.nombre = nombre.clone();
        r.tipo = tipo.to_string();
        r.marca = la_marca;
        r.modelo = modelo;
        r.mac = p.mac.clone();
        r.fuente_nombre = fuente_nombre;
        r.categoria = categoria(tipo).to_string();
        r.identificado = !ip_eq.is_empty() && !arrancando && tipo != DESCONOCIDO;
        r.avisos = avisos;

        // ---------- detalle ----------
        let d = &mut r.detalle;
        if !senales.is_empty() {
            let mut unicas: Vec<&str> = Vec::new();
            for s in &senales {
                if !unicas.contains(&s.as_str()) {
                    unicas.push(s);
                }
            }
            d.push(format!("No se transmite nada: del otro lado hay un switch ({}).", unicas.join("; ")));
        } else if orden.len() > 1 {
            d.push(format!("No se transmite nada: hablaron {} equipos por el cable.", orden.len()));
        }
        d.push(format!("Tipo: {} ({porque})", corto(tipo)));
        for eq in orden.iter().take(8).map(|i| &self.equipos[*i]) {
            d.push(String::new());
            d.push(format!("MAC {} · {} · {} tramas", eq.mac,
                           if eq.fabricante.is_empty() { "(fabricante desconocido)" } else { &eq.fabricante }, eq.tramas));
            for (direccion, v) in &eq.ips {
                let ultima = if v.ultima.trunc() as i64 != v.primera.trunc() as i64 {
                    format!(" (la última vez, a los {:.0} s)", v.ultima)
                } else {
                    String::new()
                };
                d.push(format!("   IP        {direccion}  · {} · a los {:.0} s{ultima}", v.fuente, v.primera));
            }
            for (n, fuente) in &eq.nombres {
                d.push(format!("   Nombre    {n}  · {fuente}"));
            }
            for (clave, valor) in &eq.datos {
                d.push(format!("   {clave}: {valor}"));
            }
            if !eq.pregunta_por.0.is_empty() {
                let top: Vec<String> = eq.pregunta_por.mas_comunes().into_iter().take(3).map(|(i, _)| i).collect();
                d.push(format!("   Pregunta por: {}  (su gateway o su servidor)", top.join(", ")));
            }
            let protos: Vec<String> = eq.protocolos.mas_comunes().iter().map(|(k, v)| format!("{k} {v}")).collect();
            d.push(format!("   Protocolos: {}", protos.join(" · ")));
        }
        if orden.len() > 8 {
            d.push(format!("\n… y {} equipos más", orden.len() - 8));
        }
        if !r.grabado.is_empty() {
            let texto = if r.grabado.starts_with("graba") {
                let mut c = r.grabado.chars();
                c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            } else {
                format!("Se graba en: {}", r.grabado)
            };
            d.insert(1, texto);
        }
        if r.fuente_nombre.starts_with("base") {
            d.insert(1, format!("Nombre: {} (de la {})", if nombre.is_empty() { "(sin nombre)" } else { &nombre }, r.fuente_nombre));
        }
        r
    }
}

/// Orden de los equipos: el que más dice de sí mismo primero.
fn peso(e: &Equipo) -> (bool, bool, bool, bool, bool, u64) {
    (!e.switch.is_empty(), e.protocolos.get("LLDP") > 0 || e.protocolos.get("CDP") > 0, e.sadp, !e.nombres.is_empty(),
     !e.ips.is_empty(), e.tramas)
}

/// La IP más creíble y de dónde salió. Las provisorias (169.254, la del cargador de arranque y, si ya apareció otra,
/// la de fábrica) van al final; entre las demás gana la mejor fuente y, a igual fuente, la más reciente.
fn ip_principal(eq: &Equipo) -> (String, String) {
    let configuradas = eq.ips.iter().any(|(i, v)| {
        !i.starts_with("169.254.") && !v.fuente.starts_with("arranque") && de_fabrica(i).is_none()
    });
    let mut mejor: Option<((bool, usize, f64), &String, &VistaIp)> = None;
    for (direccion, v) in &eq.ips {
        let provisoria = direccion.starts_with("169.254.") || v.fuente.starts_with("arranque")
            || (de_fabrica(direccion).is_some() && configuradas);
        let clave = (provisoria, rango(&v.fuente, ORDEN_FUENTES_IP), -v.ultima);
        let gana = match &mejor {
            None => true,
            Some((m, _, _)) => clave.partial_cmp(m) == Some(std::cmp::Ordering::Less),
        };
        if gana {
            mejor = Some((clave, direccion, v));
        }
    }
    mejor.map(|(_, d, v)| (d.clone(), v.fuente.clone())).unwrap_or_default()
}

fn tipo_de(eq: &Equipo) -> (&'static str, String) {
    if let Some(s) = eq.switch.first() {
        return (SWITCH, s.clone());
    }
    let modelo = eq.dato("Modelo");
    if eq.fabricante.to_lowercase().contains("hikvision") && !modelo.is_empty() {
        for (patron, tipo) in MODELOS_HIKVISION.iter() {
            if patron.is_match(modelo) {
                return (tipo, format!("modelo {modelo}"));
            }
        }
    }
    if eq.capacidades.contains(&"teléfono") {
        return (TELEFONO, "se presenta como teléfono (LLDP/CDP)".into());
    }
    if eq.capacidades.contains(&"AP wifi") {
        return (AP, "se presenta como AP (LLDP)".into());
    }
    let (tipo, nota) = tipo_por_fabricante(&eq.fabricante);
    if let Some(t) = tipo {
        return (t, format!("fabricante {}", marca(&eq.fabricante)));
    }
    for (t, patron) in NOMBRES_HOST.iter() {
        for (n, _) in &eq.nombres {
            if patron.is_match(n) {
                return (t, format!("nombre «{n}»"));
            }
        }
    }
    if eq.dato("Clase de fabricante (DHCP 60)").starts_with("MSFT") || eq.nombres.iter().any(|(_, f)| f == "NetBIOS") {
        return (PC, "es un Windows (DHCP o NetBIOS)".into());
    }
    (DESCONOCIDO, if nota.is_empty() { "no alcanzan las señales".into() } else { nota.into() })
}

// ---------- registro ----------

fn registrar_ip(eq: &mut Equipo, direccion: &str, fuente: &str, momento: f64) {
    let Ok(d) = direccion.parse::<Ipv4Addr>() else { return };
    if d.is_unspecified() || d.is_multicast() || d.is_loopback() || d.is_broadcast() {
        return;
    }
    match eq.ips.iter_mut().find(|(i, _)| i == direccion) {
        None => eq.ips.push((direccion.to_string(), VistaIp { fuente: fuente.into(), primera: momento, ultima: momento })),
        Some((_, v)) => {
            if rango(fuente, ORDEN_FUENTES_IP) < rango(&v.fuente, ORDEN_FUENTES_IP) {
                v.fuente = fuente.into();
            }
            v.ultima = momento;
        }
    }
}

fn registrar_nombre(eq: &mut Equipo, nombre: &str, fuente: &str) {
    if !nombre.is_empty() && !["localhost", "(none)", "none", "unknown"].contains(&nombre.to_lowercase().as_str())
        && !eq.nombres.iter().any(|(n, _)| n == nombre)
    {
        eq.nombres.push((nombre.into(), fuente.into()));
    }
}

fn nombre_b(eq: &mut Equipo, crudo: &[u8], fuente: &str) {
    let n = texto(crudo);
    registrar_nombre(eq, &n, fuente);
}

fn dato(eq: &mut Equipo, clave: &str, valor: &str) {
    if !valor.is_empty() && !eq.datos.iter().any(|(k, _)| k == clave) {
        eq.datos.push((clave.into(), valor.chars().take(120).collect()));
    }
}

fn dato_b(eq: &mut Equipo, clave: &str, crudo: &[u8]) {
    let v = texto(crudo);
    dato(eq, clave, &v);
}

fn dato_t(eq: &mut Equipo, clave: &str, valor: &str) {
    let v = texto(valor.as_bytes());
    dato(eq, clave, &v);
}

fn switch(eq: &mut Equipo, senal: &str) {
    if !eq.switch.iter().any(|s| s == senal) {
        eq.switch.push(senal.into());
    }
}

// ---------- protocolos ----------

fn arp(eq: &mut Equipo, c: &[u8], m: f64) -> R<()> {
    if c.len() < 8 {
        return Err(Malformada);
    }
    let (tipo_red, largo_hw, largo_ip, op) = (u16_en(c, 2)?, c[4], c[5], u16_en(c, 6)?);
    if tipo_red != 0x0800 || largo_hw != 6 || largo_ip != 4 {
        return Ok(());
    }
    eq.protocolos.sumar("ARP", 1);
    let (ip_origen, ip_destino) = (ip(tramo(c, 14, 18)), ip(tramo(c, 24, 28)));
    if op == 2 {
        eq.respuestas_arp += 1;
        registrar_ip(eq, &ip_origen, "ARP (respuesta)", m);
    } else if ip_origen == "0.0.0.0" {
        registrar_ip(eq, &ip_destino, "ARP de prueba (está por tomar esa IP)", m);
    } else if SERVIDORES_TFTP.contains(&ip_destino.as_str()) {
        registrar_ip(eq, &ip_origen, "arranque (el cargador busca un servidor TFTP)", m);
    } else {
        registrar_ip(eq, &ip_origen, if ip_origen == ip_destino { "ARP gratuito" } else { "ARP" }, m);
        if ip_origen != ip_destino {
            eq.pregunta_por.sumar(&ip_destino, 1);
        }
    }
    Ok(())
}

fn ipv4(eq: &mut Equipo, c: &[u8], m: f64) -> R<()> {
    let largo_cab = (byte(c, 0)? & 0x0F) as usize * 4;
    let origen = ip(tramo(c, 12, 16));
    if origen != "0.0.0.0" && !origen.starts_with("169.254.") {
        registrar_ip(eq, &origen, "tráfico IP", m);
    } else if origen.starts_with("169.254.") {
        registrar_ip(eq, &origen, "tráfico IP (IP automática: es DHCP y no encontró servidor)", m);
    }
    let datos = desde(c, largo_cab);
    if byte(c, 9)? != 17 || datos.len() < 8 {
        eq.protocolos.sumar("IP", 1);
        return Ok(());
    }
    let (sport, dport) = (u16_en(datos, 0)?, u16_en(datos, 2)?);
    let carga = &datos[8..];
    let tiene = |p: u16| sport == p || dport == p;
    if dport == 67 || sport == 68 {
        dhcp(eq, carga, m);
    } else if tiene(137) {
        nbns(eq, carga, m)?;
    } else if tiene(138) {
        netbios_datagrama(eq, carga)?;
    } else if tiene(5353) {
        mdns(eq, carga, m);
    } else if tiene(1900) {
        ssdp(eq, carga, m);
    } else if tiene(SADP_PUERTO) {
        sadp(eq, carga, m);
    } else if tiene(3702) {
        ws_discovery(eq, carga, m);
    } else {
        eq.protocolos.sumar(&format!("UDP {dport}"), 1);
    }
    Ok(())
}

fn dhcp(eq: &mut Equipo, c: &[u8], m: f64) {
    if c.len() < 240 || c[236..240] != [0x63, 0x82, 0x53, 0x63] {
        return;
    }
    eq.protocolos.sumar("DHCP", 1);
    if ip(&c[12..16]) != "0.0.0.0" {
        registrar_ip(eq, &ip(&c[12..16]), "DHCP (IP actual)", m);
    }
    let mut opciones: Vec<(u8, &[u8])> = Vec::new();
    let mut i = 240;
    while i + 1 < c.len() && c[i] != 255 {
        if c[i] == 0 {
            i += 1;
            continue;
        }
        let valor = tramo(c, i + 2, i + 2 + c[i + 1] as usize);
        match opciones.iter_mut().find(|(k, _)| *k == c[i]) {
            Some(par) => par.1 = valor,
            None => opciones.push((c[i], valor)),
        }
        i += 2 + c[i + 1] as usize;
    }
    let opcion = |n: u8| opciones.iter().find(|(k, _)| *k == n).map(|(_, v)| *v);
    if let Some(v) = opcion(50).filter(|v| v.len() == 4) {
        registrar_ip(eq, &ip(v), "DHCP (pide la IP que tenía antes)", m);
    }
    if let Some(v) = opcion(12) {
        nombre_b(eq, v, "DHCP");
    }
    if let Some(v) = opcion(81).filter(|v| v.len() > 3) {
        let n = texto(&v[3..]);
        registrar_nombre(eq, &texto(n.split('.').next().unwrap_or("").as_bytes()), "DHCP");
    }
    if let Some(v) = opcion(60) {
        dato_b(eq, "Clase de fabricante (DHCP 60)", v);
    }
    if let Some(v) = opcion(55) {
        let lista: Vec<String> = v.iter().map(|b| b.to_string()).collect();
        dato_t(eq, "Huella DHCP (opción 55)", &lista.join(","));
    }
}

fn nbns(eq: &mut Equipo, c: &[u8], m: f64) -> R<()> {
    if c.len() < 52 {
        return Ok(());
    }
    eq.protocolos.sumar("NetBIOS", 1);
    let banderas = u16_en(c, 2)?;
    if banderas & 0x8000 != 0 || ![5, 8, 9].contains(&((banderas >> 11) & 0x0F)) {
        return Ok(()); // solo registros de su propio nombre
    }
    let nombre = nombre_netbios(&c[12..]);
    let p = 50 + if c[50] & 0xC0 == 0xC0 { 2 } else { 34 };
    let grupo = c.len() >= p + 16 && u16_en(c, p + 10)? & 0x8000 != 0;
    if let Some((nombre, sufijo)) = nombre {
        if !nombre.is_empty() && (sufijo == 0x00 || sufijo == 0x20) && !grupo {
            registrar_nombre(eq, &nombre, "NetBIOS");
            if c.len() >= p + 16 {
                registrar_ip(eq, &ip(&c[p + 12..p + 16]), "NetBIOS", m);
            }
        }
    }
    Ok(())
}

fn netbios_datagrama(eq: &mut Equipo, c: &[u8]) -> R<()> {
    if c.len() < 48 || ![0x10, 0x11, 0x12].contains(&c[0]) {
        return Ok(());
    }
    eq.protocolos.sumar("NetBIOS", 1);
    if let Some((nombre, sufijo)) = nombre_netbios(&c[14..]) {
        if !nombre.is_empty() && sufijo == 0x00 {
            registrar_nombre(eq, &nombre, "NetBIOS");
        }
    }
    Ok(())
}

// ---------- mDNS: un lector de DNS chico, lo justo para respuestas ----------

struct Registro {
    nombre: Vec<u8>,
    tipo: u16,
    datos: Vec<u8>,
    inicio_datos: usize,
}

fn nombre_dns(c: &[u8], mut i: usize) -> Option<(Vec<u8>, usize)> {
    let mut nombre = Vec::new();
    let mut fin = None;
    let mut saltos = 0;
    loop {
        let largo = *c.get(i)? as usize;
        if largo == 0 {
            nombre.push(b'.');
            return Some((nombre, fin.unwrap_or(i + 1)));
        }
        if largo & 0xC0 == 0xC0 {
            let destino = ((largo & 0x3F) << 8) | *c.get(i + 1)? as usize;
            fin.get_or_insert(i + 2);
            saltos += 1;
            if saltos > 32 {
                return None;
            }
            i = destino;
            continue;
        }
        nombre.extend_from_slice(c.get(i + 1..i + 1 + largo)?);
        nombre.push(b'.');
        i += 1 + largo;
    }
}

fn leer_dns(c: &[u8]) -> Option<(bool, Vec<Registro>)> {
    let banderas = u16::from_be_bytes([*c.get(2)?, *c.get(3)?]);
    let cuenta = |i: usize| -> Option<usize> { Some(u16::from_be_bytes([*c.get(i)?, *c.get(i + 1)?]) as usize) };
    let (qd, an, ns, ar) = (cuenta(4)?, cuenta(6)?, cuenta(8)?, cuenta(10)?);
    let mut i = 12;
    for _ in 0..qd {
        let (_, sig) = nombre_dns(c, i)?;
        i = sig + 4;
    }
    let mut registros = Vec::new();
    for n in 0..an + ns + ar {
        let Some((nombre, sig)) = nombre_dns(c, i) else { break };
        let Some(cab) = c.get(sig..sig + 10) else { break };
        let tipo = u16::from_be_bytes([cab[0], cab[1]]);
        let largo = u16::from_be_bytes([cab[8], cab[9]]) as usize;
        let Some(datos) = c.get(sig + 10..sig + 10 + largo) else { break };
        if n < an || n >= an + ns {
            registros.push(Registro { nombre, tipo, datos: datos.to_vec(), inicio_datos: sig + 10 });
        }
        i = sig + 10 + largo;
    }
    Some((banderas & 0x8000 != 0, registros))
}

fn mdns(eq: &mut Equipo, c: &[u8], m: f64) {
    eq.protocolos.sumar("mDNS", 1);
    let Some((respuesta, registros)) = leer_dns(c) else { return };
    if !respuesta {
        return; // las preguntas son por otros equipos
    }
    for rr in registros {
        let nombre = texto(&rr.nombre);
        let nombre = nombre.trim_end_matches('.');
        if rr.tipo == 1 && nombre.ends_with(".local") && rr.datos.len() == 4 {
            registrar_nombre(eq, &nombre[..nombre.len() - 6], "mDNS");
            registrar_ip(eq, &ip(&rr.datos), "mDNS", m);
        } else if rr.tipo == 16 {
            let mut j = 0;
            while j < rr.datos.len() {
                let largo = rr.datos[j] as usize;
                let entrada = tramo(&rr.datos, j + 1, j + 1 + largo);
                let t = texto(entrada);
                if let Some((clave, valor)) = t.split_once('=') {
                    if ["ty", "product", "md", "model", "usb_mdl"].contains(&clave.to_lowercase().as_str()) && !valor.is_empty() {
                        dato_t(eq, "Modelo", valor.trim_matches(|x| x == '(' || x == ')'));
                    }
                }
                j += 1 + largo;
            }
        }
        let _ = rr.inicio_datos;
    }
}

fn ssdp(eq: &mut Equipo, c: &[u8], m: f64) {
    let t = String::from_utf8_lossy(c);
    let lineas = crate::csvpy::renglones(&t);
    let Some(primera) = lineas.first() else { return };
    if !(primera.starts_with("NOTIFY") || primera.starts_with("HTTP/1.1 200")) {
        return; // M-SEARCH son búsquedas de otros
    }
    eq.protocolos.sumar("SSDP", 1);
    let mut cab: Vec<(String, String)> = Vec::new();
    for l in &lineas[1..] {
        if let Some((k, v)) = l.split_once(':') {
            if !v.is_empty() {
                let k = k.trim().to_uppercase();
                let v = v.trim().to_string();
                match cab.iter_mut().find(|(c, _)| *c == k) {
                    Some(par) => par.1 = v,
                    None => cab.push((k, v)),
                }
            }
        }
    }
    let valor = |k: &str| cab.iter().find(|(c, _)| c == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let servidor = valor("SERVER");
    if !servidor.is_empty() {
        dato_t(eq, "Servidor (SSDP)", &servidor);
    }
    let ubicacion = valor("LOCATION");
    if !ubicacion.is_empty() {
        dato_t(eq, "Descripción UPnP", &ubicacion);
        registrar_ip(eq, &host_de_url(&ubicacion), "SSDP", m);
    }
}

/// `urlparse(url).hostname`: en minúsculas, sin usuario ni puerto.
fn host_de_url(url: &str) -> String {
    let Some((_, resto)) = url.split_once("://") else { return String::new() };
    let lugar = resto.split(['/', '?', '#']).next().unwrap_or("");
    let lugar = lugar.rsplit_once('@').map(|(_, h)| h).unwrap_or(lugar);
    let host = if let Some(r) = lugar.strip_prefix('[') { r.split(']').next().unwrap_or("") } else { lugar.split(':').next().unwrap_or("") };
    host.to_lowercase()
}

/// `re.findall(r"<(\w+)>([^<]*)</\1>", t)`: pares (etiqueta, texto).
fn etiquetas_xml(t: &str) -> Vec<(String, String)> {
    let mut salida = Vec::new();
    let mut i = 0;
    while let Some(rel) = t[i..].find('<') {
        let a = i + rel;
        let cuerpo = &t[a + 1..];
        let largo_nombre: usize = cuerpo.chars().take_while(|c| c.is_alphanumeric() || *c == '_').map(char::len_utf8).sum();
        if largo_nombre > 0 && cuerpo[largo_nombre..].starts_with('>') {
            let nombre = &cuerpo[..largo_nombre];
            let resto = &cuerpo[largo_nombre + 1..];
            let largo_texto = resto.find('<').unwrap_or(resto.len());
            let cierre = format!("</{nombre}>");
            if resto[largo_texto..].starts_with(&cierre) {
                salida.push((nombre.to_string(), resto[..largo_texto].to_string()));
                i = a + 1 + largo_nombre + 1 + largo_texto + cierre.len();
                continue;
            }
        }
        i = a + 1;
    }
    salida
}

fn sadp(eq: &mut Equipo, c: &[u8], m: f64) {
    let t = String::from_utf8_lossy(c);
    let mut campos: Vec<(String, String)> = Vec::new();
    for (k, v) in etiquetas_xml(&t) {
        let k = k.to_lowercase();
        let v = v.trim().to_string();
        match campos.iter_mut().find(|(c, _)| *c == k) {
            Some(par) => par.1 = v,
            None => campos.push((k, v)),
        }
    }
    let campo = |k: &str| campos.iter().find(|(c, _)| c == k).map(|(_, v)| v.clone()).unwrap_or_default();
    if campo("devicedescription").is_empty() && campo("ipv4address").is_empty() {
        return; // es una consulta, no una respuesta
    }
    eq.protocolos.sumar("SADP", 1);
    eq.sadp = true;
    registrar_ip(eq, &campo("ipv4address"), "SADP (Hikvision)", m);
    dato_t(eq, "Modelo", &campo("devicedescription"));
    dato_t(eq, "Serie", &campo("devicesn"));
    dato_t(eq, "Firmware", &campo("softwareversion"));
    if !campo("ipv4gateway").is_empty() {
        dato_t(eq, "Gateway", &campo("ipv4gateway"));
    }
    if !campo("dhcp").is_empty() {
        dato_t(eq, "DHCP", if campo("dhcp").to_lowercase() == "true" { "sí" } else { "no (IP fija)" });
    }
    if campo("activated").to_lowercase() == "false" {
        dato_t(eq, "Activado", "no: nunca se configuró");
    }
}

fn ws_discovery(eq: &mut Equipo, c: &[u8], m: f64) {
    let t = String::from_utf8_lossy(c);
    if !t.contains("Hello") && !t.contains("ProbeMatch") {
        return; // Probe son búsquedas de otros
    }
    eq.protocolos.sumar("ONVIF", 1);
    if let Some(alcances) = SCOPES.captures(&t) {
        for alcance in alcances[1].split_whitespace() {
            let ultimo = alcance.rsplit('/').next().unwrap_or("");
            let valor = percent_encoding::percent_decode_str(ultimo).decode_utf8_lossy().into_owned();
            if alcance.contains("/name/") {
                nombre_b(eq, valor.as_bytes(), "ONVIF");
            } else if alcance.contains("/hardware/") {
                dato_t(eq, "Modelo", &valor);
            } else if alcance.contains("/location/") {
                dato_t(eq, "Ubicación (ONVIF)", &valor);
            }
        }
    }
    if let Some(direcciones) = XADDRS.captures(&t) {
        for url in direcciones[1].split_whitespace() {
            registrar_ip(eq, &host_de_url(url), "ONVIF", m);
        }
    }
}

fn lldp(eq: &mut Equipo, c: &[u8], m: f64) -> R<()> {
    eq.protocolos.sumar("LLDP", 1);
    let (mut nombre, mut descripcion, mut capacidades) = (String::new(), String::new(), Vec::new());
    let mut i = 0;
    while i + 2 <= c.len() {
        let cabecera = u16::from_be_bytes([c[i], c[i + 1]]);
        let (tipo, largo) = (cabecera >> 9, (cabecera & 0x1FF) as usize);
        let v = tramo(c, i + 2, i + 2 + largo);
        i += 2 + largo;
        match tipo {
            0 => break,
            2 if v.len() > 1 => {
                eq.puerto.puerto = if v[0] == 3 && v.len() == 7 { v[1..].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":") }
                                   else { texto(&v[1..]) };
            }
            4 => {
                dato_b(eq, "Puerto (LLDP)", v);
                eq.puerto.descripcion = texto(v);
            }
            5 => nombre = texto(v),
            6 => descripcion = texto(v),
            7 if v.len() >= 4 => {
                let habilitadas = u16::from_be_bytes([v[2], v[3]]);
                capacidades = CAPACIDADES.iter().enumerate().filter(|(b, _)| habilitadas & (1 << b) != 0).map(|(_, n)| *n).collect();
            }
            8 if v.len() >= 6 && v[0] == 5 && v[1] == 1 => {
                registrar_ip(eq, &ip(&v[2..6]), "LLDP", m);
                eq.puerto.ip = ip(&v[2..6]);
            }
            // IEEE 802.1: la VLAN sin etiqueta del puerto (PVID) y los nombres de sus VLANs
            127 if v.len() >= 6 && v[..3] == [0x00, 0x80, 0xc2] => match v[3] {
                1 => eq.puerto.vlan = Some(u16::from_be_bytes([v[4], v[5]])).filter(|x| *x != 0),
                3 if v.len() >= 7 => {
                    let n = u16::from_be_bytes([v[4], v[5]]);
                    let nombre = texto(tramo(v, 7, 7 + v[6] as usize));
                    if !eq.puerto.vlans.iter().any(|(x, _)| *x == n) {
                        eq.puerto.vlans.push((n, nombre));
                    }
                }
                _ => {}
            },
            // IEEE 802.3: autonegociación y velocidad del enlace; PoE
            127 if v.len() >= 5 && v[..3] == [0x00, 0x12, 0x0f] => match v[3] {
                1 if v.len() >= 9 => {
                    let auto = if v[4] & 2 != 0 { "autonegociado" } else { "fijo" };
                    eq.puerto.enlace = format!("{} ({auto})", mau(u16::from_be_bytes([v[7], v[8]])));
                }
                2 => {
                    eq.puerto.poe = if v[4] & 0x06 == 0x06 { "da PoE" } else if v[4] & 0x02 != 0 { "admite PoE, apagado" }
                                    else { "sin PoE" }.into();
                }
                _ => {}
            },
            127 if v.len() > 4 && v[..3] == [0x00, 0x12, 0xbb] => {
                if v[3] == 2 && v.len() >= 8 && v[4] == 1 {
                    // LLDP-MED, política de red de voz: U T X + VLAN de 12 bits + prioridad + DSCP
                    let x = u32::from_be_bytes([0, v[5], v[6], v[7]]);
                    eq.puerto.voz = Some(((x >> 9) & 0xFFF) as u16).filter(|x| *x != 0);
                }
                let clave = match v[3] {
                    5 => Some("Hardware"),
                    6 => Some("Firmware"),
                    7 => Some("Software"),
                    8 => Some("Serie"),
                    9 => Some("Fabricante (LLDP-MED)"),
                    10 => Some("Modelo"),
                    _ => None,
                };
                if let Some(clave) = clave {
                    dato_b(eq, clave, &v[4..]);
                }
            }
            _ => {}
        }
    }
    registrar_nombre(eq, &nombre, "LLDP");
    dato_t(eq, "Descripción (LLDP)", &descripcion);
    for cap in &capacidades {
        if !eq.capacidades.contains(cap) {
            eq.capacidades.push(cap);
        }
    }
    let vecino = Vecino { nombre: &nombre, descripcion: &descripcion, capacidades: &capacidades };
    if es_switch(&vecino) {
        let quien = if nombre.is_empty() { descripcion.chars().take(40).collect() } else { nombre.clone() };
        switch(eq, &format!("LLDP: se presenta como switch ({quien})"));
        eq.puerto.protocolo = "LLDP".into();
        eq.puerto.switch = quien;
        eq.puerto.modelo = descripcion.lines().next().unwrap_or("").chars().take(120).collect();
    }
    Ok(())
}

fn cdp(eq: &mut Equipo, c: &[u8], m: f64) -> R<()> {
    eq.protocolos.sumar("CDP", 1);
    let mut i = 4; // versión, TTL y checksum
    while i + 4 <= c.len() {
        let (tipo, largo) = (u16_en(c, i)?, u16_en(c, i + 2)? as usize);
        if largo < 4 {
            break;
        }
        let v = tramo(c, i + 4, i + largo);
        i += largo;
        match tipo {
            1 => {
                nombre_b(eq, v, "CDP");
                eq.puerto.switch = texto(v);
            }
            3 => eq.puerto.puerto = texto(v),
            5 => dato_b(eq, "Software (CDP)", v),
            6 => {
                dato_b(eq, "Modelo", v);
                eq.puerto.modelo = texto(v);
            }
            0x0a if v.len() >= 2 => eq.puerto.vlan = Some(u16::from_be_bytes([v[0], v[1]])),
            0x0b if !v.is_empty() => eq.puerto.enlace = if v[0] == 1 { "full duplex".into() } else { "half duplex".into() },
            0x0e if v.len() >= 3 => eq.puerto.voz = Some(u16::from_be_bytes([v[1], v[2]])),
            4 if v.len() >= 4 => {
                let banderas = u32_en(v, 0)?;
                if banderas & 0x80 != 0 {
                    if !eq.capacidades.contains(&"teléfono") {
                        eq.capacidades.push("teléfono");
                    }
                } else if banderas & 0x0A != 0 {
                    switch(eq, "CDP: se presenta como switch");
                    eq.puerto.protocolo = "CDP".into();
                }
            }
            2 if v.len() >= 4 => {
                let mut p = 4;
                for _ in 0..u32_en(v, 0)? {
                    let largo_proto = byte(v, p + 1)? as usize;
                    let proto = tramo(v, p + 2, p + 2 + largo_proto);
                    let cab = tramo(v, p + 2 + largo_proto, p + 4 + largo_proto);
                    if cab.len() != 2 {
                        return Err(Malformada);
                    }
                    let largo_dir = u16::from_be_bytes([cab[0], cab[1]]) as usize;
                    let direccion = tramo(v, p + 4 + largo_proto, p + 4 + largo_proto + largo_dir);
                    if proto == [0xcc] && largo_dir == 4 {
                        registrar_ip(eq, &ip(direccion), "CDP", m);
                        eq.puerto.ip = ip(direccion);
                    }
                    p += 4 + largo_proto + largo_dir;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una trama LLDP de un switch (Aruba CX de ejemplo): puerto, PVID, nombre de VLAN, MAU 1000BASE-T full, PoE y voz.
    #[test]
    fn la_info_del_puerto_sale_de_lldp() {
        fn tlv(tipo: u16, v: &[u8]) -> Vec<u8> {
            let mut x = ((tipo << 9) | v.len() as u16).to_be_bytes().to_vec();
            x.extend_from_slice(v);
            x
        }
        let mut trama = vec![0x01, 0x80, 0xc2, 0x00, 0x00, 0x0e, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55, 0x88, 0xcc];
        trama.extend(tlv(1, &[4, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55]));
        trama.extend(tlv(2, b"\x051/1/23"));
        trama.extend(tlv(3, &[0, 120]));
        trama.extend(tlv(4, b"CAMARA 3"));
        trama.extend(tlv(5, b"SW-EJEMPLO"));
        trama.extend(tlv(6, b"Aruba JL678A 6100 48G CL4 4SFP+ Swch"));
        trama.extend(tlv(7, &[0, 0x14, 0, 0x14])); // puente y router
        trama.extend(tlv(8, &[5, 1, 10, 0, 0, 2, 2, 0, 0, 0, 0, 0]));
        trama.extend(tlv(127, &[0x00, 0x80, 0xc2, 1, 0, 10]));
        trama.extend(tlv(127, &[0x00, 0x80, 0xc2, 3, 0, 10, 5, b'D', b'A', b'T', b'O', b'S']));
        trama.extend(tlv(127, &[0x00, 0x12, 0x0f, 1, 0x03, 0x6c, 0x01, 0x00, 30]));
        trama.extend(tlv(127, &[0x00, 0x12, 0x0f, 2, 0x07, 1, 4]));
        let x: u32 = (1 << 22) | (45 << 9) | (5 << 6) | 46; // voz: etiquetada, VLAN 45, prioridad 5, DSCP 46
        trama.extend(tlv(127, &[0x00, 0x12, 0xbb, 2, 1, (x >> 16) as u8, (x >> 8) as u8, x as u8]));
        trama.extend(tlv(0, &[]));
        let mut a = Analizador::new("aa:aa:aa:aa:aa:aa", Arc::new(Oui::new()), None, None);
        a.procesar(&trama, 1.0);
        let p = a.resultado().puerto.expect("el switch anunció su puerto");
        assert_eq!((p.protocolo.as_str(), p.switch.as_str(), p.puerto.as_str(), p.descripcion.as_str()), ("LLDP", "SW-EJEMPLO", "1/1/23", "CAMARA 3"));
        assert_eq!((p.vlan, p.voz, p.ip.as_str()), (Some(10), Some(45), "10.0.0.2"));
        assert_eq!(p.vlans, [(10, "DATOS".to_string())]);
        assert_eq!((p.enlace.as_str(), p.poe.as_str()), ("1000 Mbps full (autonegociado)", "da PoE"));
        assert_eq!(crate::config_switch::ubicar(&p.puerto, 48, 4), Some(23));
    }

    #[test]
    fn xml_y_urls() {
        let t = "<Probe><Types>inquiry</Types><DeviceDescription>DS-2CD2043</DeviceDescription><a>x</b>";
        assert_eq!(etiquetas_xml(t), vec![("Types".into(), "inquiry".into()), ("DeviceDescription".into(), "DS-2CD2043".into())]);
        assert_eq!(host_de_url("http://User@192.168.1.5:80/onvif"), "192.168.1.5");
        assert_eq!(host_de_url("http://[fe80::1]:80/x"), "fe80::1");
        assert_eq!(texto(b"\x05eth0\x00"), "eth0");
    }
}
