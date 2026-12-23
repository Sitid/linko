//! El catálogo de equipos para armar racks: marca, modelo, bocas, tomas, unidades y medidas. Los que vienen con el
//! programa están en `modelos.txt`, un renglón por modelo; los que carga el usuario, en `modelos.json`, en la carpeta de
//! la base. Las bocas y las unidades son las del equipo; la profundidad, el peso y el consumo son aproximados (sirven
//! para ver si entra y si la UPS alcanza, no para comprar). Las marcas van solo por su nombre: no hay logos.

use crate::modelo::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{LazyLock, RwLock};

#[derive(Debug, PartialEq)]
pub struct Modelo {
    pub marca: &'static str,
    pub nombre: &'static str,
    pub tipo: &'static str,
    /// 0: va parado al costado, sin ocupar unidades (las PDU verticales)
    pub u: u32,
    pub cobre: u32,
    pub sfp: u32,
    /// profundidad en mm, aproximada; en los verticales, el largo
    pub fondo: u32,
    /// kg, aproximado
    pub peso: f32,
    /// consumo máximo propio en W (sin lo que entrega por PoE), aproximado
    pub watts: u32,
    /// lo que entrega en W: el presupuesto PoE de un switch, o la potencia de salida de una UPS o una PDU
    pub entrega: u32,
    /// tomas de corriente que ofrece (PDU y UPS)
    pub tomas: u32,
    /// entradas de corriente: con dos, se enchufa a dos lados
    pub fuentes: u32,
}

impl Modelo {
    /// Con lo que queda guardado en el equipo: «Aruba CX 6200F 48G PoE4».
    pub fn clave(&self) -> String {
        format!("{} {}", self.marca, self.nombre)
    }
}

fn fuentes_comunes(tipo: &str, watts: u32) -> u32 {
    match tipo {
        SERVIDOR_T | ALMACENAMIENTO => 2,
        SWITCH_T | FIREWALL | GRABADOR | PDU => 1,
        UPS_T => 0, // va a la pared
        _ => (watts > 0) as u32,
    }
}

/// Un renglón de `modelos.txt`. None: está mal escrito (la prueba lo atrapa).
fn renglon(marca: &'static str, tipo: &'static str, linea: &'static str) -> Option<Modelo> {
    let campos: Vec<&'static str> = linea.split('|').map(str::trim).collect();
    let numero = |i: usize, comun: u32| campos.get(i).filter(|c| !c.is_empty()).map_or(Some(comun), |c| c.parse().ok());
    let (a, b) = campos.get(1)?.split_once('+')?;
    let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
    let electrico = tipo == PDU || tipo == UPS_T;
    let watts = numero(4, 0)?;
    Some(Modelo { marca, nombre: campos[0], tipo, u: numero(6, 1)?, cobre: if electrico { (tipo == UPS_T && a > 0) as u32 } else { a },
                  sfp: if electrico { 0 } else { b }, fondo: numero(2, 0)?, peso: campos.get(3)?.parse().ok()?, watts, entrega: numero(5, 0)?,
                  tomas: if electrico { a + b } else { 0 }, fuentes: numero(7, fuentes_comunes(tipo, watts))? })
}

fn leer_tabla(texto: &'static str) -> Vec<Modelo> {
    let (mut marca, mut tipo) = ("", "");
    let mut v = Vec::new();
    for l in texto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some((m, t)) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')).and_then(|l| l.split_once('|')) {
            (marca, tipo) = (m, t);
        } else {
            v.extend(renglon(marca, tipo, l));
        }
    }
    v
}

const TABLA: &str = include_str!("modelos.txt");
static MODELOS: LazyLock<Vec<Modelo>> = LazyLock::new(|| leer_tabla(TABLA));
static INDICE: LazyLock<HashMap<String, &'static Modelo>> = LazyLock::new(|| MODELOS.iter().map(|m| (m.clave(), m)).collect());
static PROPIOS: RwLock<BTreeMap<String, &'static Modelo>> = RwLock::new(BTreeMap::new());

pub fn buscar(clave: &str) -> Option<&'static Modelo> {
    INDICE.get(clave).copied().or_else(|| PROPIOS.read().ok()?.get(clave).copied())
}

/// Los modelos que cargó el usuario.
pub fn propios() -> Vec<&'static Modelo> {
    PROPIOS.read().map(|p| p.values().copied().collect()).unwrap_or_default()
}

/// Todos: primero los del usuario.
pub fn todos() -> Vec<&'static Modelo> {
    propios().into_iter().chain(MODELOS.iter()).collect()
}

/// Un modelo del usuario, como se guarda.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Propio {
    pub marca: String,
    pub nombre: String,
    pub tipo: String,
    pub u: u32,
    pub cobre: u32,
    pub sfp: u32,
    pub fondo: u32,
    pub peso: f32,
    pub watts: u32,
    pub entrega: u32,
    pub tomas: u32,
    pub fuentes: u32,
}

impl Default for Propio {
    fn default() -> Propio {
        Propio { marca: String::new(), nombre: String::new(), tipo: SWITCH_T.into(), u: 1, cobre: 24, sfp: 4, fondo: 300, peso: 4.0, watts: 40,
                 entrega: 0, tomas: 0, fuentes: 1 }
    }
}

impl Propio {
    /// Qué le falta o qué está mal, o None si se puede guardar.
    pub fn error(&self) -> Option<String> {
        let clave = format!("{} {}", self.marca.trim(), self.nombre.trim());
        if self.marca.trim().is_empty() || self.nombre.trim().is_empty() {
            return Some("Faltan la marca o el modelo.".into());
        }
        if buscar(&clave).is_some() {
            return Some(format!("«{clave}» ya está en el catálogo."));
        }
        if !TIPOS.iter().any(|t| t.0 == self.tipo) || self.u > MAX_ALTO || (self.u == 0 && self.tipo != PDU) {
            return Some("Solo una PDU puede ir parada al costado (0 unidades).".into());
        }
        if self.cobre + self.sfp > 0 && !Switch::nuevo("", self.cobre, self.sfp, &self.tipo).admite(self.cobre, self.sfp) {
            return Some(format!("Demasiadas bocas: hasta {MAX_COBRE} de cobre y {MAX_SFP} SFP (una patchera, {MAX_TOMAS} tomas)."));
        }
        None
    }
}

pub const MAX_ALTO: u32 = 14;
pub const ARCHIVO_PROPIOS: &str = "modelos.json";

/// Suma los modelos del usuario al catálogo. Quedan en memoria mientras el programa está abierto (son unos pocos).
fn sumar(lista: Vec<Propio>) {
    let Ok(mut p) = PROPIOS.write() else { return };
    for x in lista {
        let Some(tipo) = TIPOS.iter().map(|t| t.0).find(|t| *t == x.tipo) else { continue };
        let fijo = |t: &str| -> &'static str { Box::leak(t.trim().to_string().into_boxed_str()) };
        let m = Modelo { marca: fijo(&x.marca), nombre: fijo(&x.nombre), tipo, u: x.u.min(MAX_ALTO), cobre: x.cobre.min(MAX_COBRE), sfp: x.sfp.min(MAX_SFP), fondo: x.fondo,
                         peso: x.peso, watts: x.watts, entrega: x.entrega, tomas: x.tomas.min(MAX_COBRE), fuentes: x.fuentes.min(8) };
        p.insert(m.clave(), Box::leak(Box::new(m)));
    }
}

pub fn cargar_propios(campo: &Path) -> Result<(), String> {
    match std::fs::read(campo.join(ARCHIVO_PROPIOS)) {
        Ok(d) => { sumar(serde_json::from_slice(&d).map_err(|e| format!("{ARCHIVO_PROPIOS}: {e}"))?); Ok(()) }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{ARCHIVO_PROPIOS}: {e}")),
    }
}

/// Agrega uno al archivo y al catálogo. Si el archivo está dañado no lo pisa.
pub fn agregar_propio(campo: &Path, x: Propio) -> Result<&'static Modelo, String> {
    if let Some(e) = x.error() {
        return Err(e);
    }
    let ruta = campo.join(ARCHIVO_PROPIOS);
    let mut lista: Vec<Propio> = match std::fs::read(&ruta) {
        Ok(d) => serde_json::from_slice(&d).map_err(|e| format!("No pude leer {}: {e}", ruta.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(format!("No pude leer {}: {e}", ruta.display())),
    };
    let clave = format!("{} {}", x.marca.trim(), x.nombre.trim());
    lista.push(x.clone());
    escribir_json(&ruta, &lista).map_err(|e| format!("No pude guardar {}: {e}", ruta.display()))?;
    sumar(vec![x]);
    buscar(&clave).ok_or_else(|| "No quedó en el catálogo.".into())
}

/// Los tipos, en el orden del catálogo: (tipo, cómo se llama en la lista, con qué empieza el nombre de uno nuevo).
pub const TIPOS: [(&str, &str, &str); 11] = [
    (SWITCH_T, "Switches", "SW"), (PATCHERA, "Patcheras", "PP"), (FIREWALL, "Firewalls y routers", "FW"),
    (SERVIDOR_T, "Servidores", "SRV"), (ALMACENAMIENTO, "Almacenamiento", "NAS"), (GRABADOR, "Grabadores (NVR)", "NVR"),
    (UPS_T, "UPS", "UPS"), (PDU, "Distribución eléctrica", "PDU"), (ORGANIZADOR, "Organizadores", "ORG"),
    (BANDEJA, "Bandejas", "BAN"), (CIEGA, "Tapas ciegas", "TAPA"),
];

pub fn sigla(tipo: &str) -> &'static str {
    TIPOS.iter().find(|t| t.0 == tipo).map_or("EQ", |t| t.2)
}

/// (cuerpo del equipo, acento) con que se dibuja cada marca, para reconocerla de un vistazo. Es solo el color: no hay logos.
pub fn colores(marca: &str) -> (u32, u32) {
    match marca {
        "Aruba" => (0x3b4047, 0xff8300),
        "HPE" => (0x2c3035, 0x01a982),
        "Cisco" => (0x3c4b57, 0x049fd9),
        "Meraki" => (0xdfe3e6, 0x4f9c2e),
        "Ubiquiti" => (0xd3d7dc, 0x006fff),
        "MikroTik" => (0xe9ebee, 0x1f5fa8),
        "Ruckus" => (0x24282c, 0xf26a21),
        "Juniper" => (0x41474d, 0x84b135),
        "Dell" => (0x1f2327, 0x0085c3),
        "Fortinet" => (0xe6e8ea, 0xda291c),
        "TP-Link" => (0x262b31, 0x4acbd6),
        "D-Link" => (0x343a40, 0x00a3c7),
        "NETGEAR" => (0x4a4f57, 0x8f6fd6),
        "Extreme" => (0x33244d, 0xa678e8),
        "Arista" => (0x23303d, 0x4f93d8),
        "Huawei" => (0xced2d7, 0xcf0a2c),
        "Palo Alto" => (0x2a2f36, 0xfa582d),
        "Lenovo" => (0x202326, 0xe1140a),
        "Synology" => (0x25282c, 0x9aa3ad),
        "QNAP" => (0x30353b, 0x2f8fdd),
        "Hikvision" => (0x26292d, 0xe5333b),
        "Dahua" => (0x2b2f34, 0xe8464f),
        "APC" => (0x1c1f22, 0x3dcd58),
        "Eaton" => (0x24282d, 0x3f8fe0),
        "Vertiv" => (0x202428, 0xfe5b1b),
        "Furukawa" => (0x1e2125, 0xe04a3f),
        "Panduit" => (0x1b1e21, 0xf2c200),
        "NVIDIA" => (0x1d2022, 0x76b900),
        "Alcatel-Lucent" => (0x3a3550, 0x8a6fd1),
        "Allied Telesis" => (0x4a4f55, 0xd0453b),
        "Zyxel" => (0x2b3036, 0x5bb0e0),
        "Planet" => (0x2a3a55, 0x4c8fd8),
        "Intelbras" => (0x2c3238, 0x00a859),
        "CommScope" => (0x202326, 0x2c7fb8),
        "Leviton" => (0x1e2124, 0x3f9ad6),
        "Legrand" => (0x2a2d30, 0xe0533d),
        "Sophos" => (0xdfe3e8, 0x1c62d1),
        "SonicWall" => (0x2a2e33, 0xf08a24),
        "WatchGuard" => (0x8f1f24, 0xe9a3a5),
        "Check Point" => (0x2f343a, 0xe35d9c),
        "Netgate" => (0x23272c, 0x3f7fd0),
        "DrayTek" => (0x30363d, 0x3aa6a0),
        "Supermicro" => (0x24272b, 0x4aa564),
        "Fujitsu" => (0x2a2d31, 0xd8443c),
        "Gigabyte" => (0x26292d, 0xe08a2c),
        "NetApp" => (0x1f2428, 0x2f6fd6),
        "Pure Storage" => (0x2b2b2e, 0xf0662a),
        "IBM" => (0x1c1e21, 0x3f78d8),
        "TrueNAS" => (0x23282d, 0x31a3d8),
        "Buffalo" => (0x2a2d31, 0xc9483f),
        "Uniview" => (0x282c31, 0x3a8fd6),
        "Axis" => (0x33373c, 0xf0c419),
        "Hanwha" => (0x2a2e33, 0xf07a2a),
        "CyberPower" => (0x1f2226, 0xe0b52a),
        "Lyonn" => (0x25292e, 0x3f8fd0),
        "Riello" => (0x23272b, 0xd05048),
        "Tripp Lite" => (0x1e2124, 0xd64a40),
        "Raritan" => (0x22262a, 0x4fa36b),
        _ => (0x363b42, 0xa0a6ae),
    }
}

/// Racks para no empezar de cero: (nombre, qué es, unidades, [(modelo, unidad)]).
pub type Plantilla = (&'static str, &'static str, u32, &'static [(&'static str, u32)]);
pub const PLANTILLAS: [Plantilla; 3] = [
    ("Oficina chica", "12 unidades: firewall, patchera, switch de 24, NAS y UPS", 12, &[
        ("Genérico Patchera 24 Cat6", 1), ("Genérico Organizador 1U", 2), ("Aruba CX 6100 24G PoE4", 3), ("Fortinet FortiGate 60F (en bandeja)", 5),
        ("Synology RackStation RS822+", 7), ("APC Smart-UPS SMT1500RMI2U", 11)]),
    ("Piso con cámaras", "18 unidades: dos patcheras de 48, dos switches PoE, grabador y UPS", 18, &[
        ("Genérico Patchera 48 Cat6 2U", 1), ("Genérico Organizador 1U", 3), ("Aruba CX 6200F 48G PoE4", 4), ("Genérico Patchera 48 Cat6 2U", 6),
        ("Genérico Organizador 1U", 8), ("Aruba CX 6200F 48G PoE4", 9), ("Hikvision DS-9632NI-I8", 12), ("APC Smart-UPS SMT3000RMI2U", 17)]),
    ("Sala de servidores", "42 unidades: firewalls, switches, tres servidores, almacenamiento, dos UPS y dos PDU verticales", 42, &[
        ("Genérico Patchera 24 Cat6", 1), ("Genérico Organizador 1U", 2), ("Fortinet FortiGate 200F", 3), ("Fortinet FortiGate 200F", 4),
        ("Cisco Catalyst 9300-48P", 6), ("Genérico Organizador 1U", 7), ("Cisco Catalyst 9300-48P", 8), ("Dell PowerEdge R650", 25),
        ("Dell PowerEdge R650", 26), ("Dell PowerEdge R750", 27), ("Dell PowerVault ME5012", 30),
        ("APC Smart-UPS SRT6KRMXLI", 35), ("APC Smart-UPS SRT6KRMXLI", 39),
        ("Genérico Vertical 24 tomas 32A", 0), ("Genérico Vertical 24 tomas 32A", 0)]),
];

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_catalogo_es_coherente() {
        let renglones = TABLA.lines().filter(|l| !l.trim().is_empty() && !l.starts_with(['#', '['])).count();
        assert_eq!(MODELOS.len(), renglones, "hay renglones mal escritos");
        for m in MODELOS.iter() {
            assert!(buscar(&m.clave()).is_some_and(|x| std::ptr::eq(x, m)), "«{}» está repetido", m.clave());
            assert!(TIPOS.iter().any(|t| t.0 == m.tipo) && m.u <= MAX_ALTO && m.fondo > 0 && m.peso > 0.0, "{m:?}");
            assert!(m.u > 0 || m.tipo == PDU, "solo las PDU van paradas: {m:?}");
            assert!(m.tipo != PDU || (m.tomas > 0 && m.entrega > 0), "{m:?}");
            assert!(![SWITCH_T, FIREWALL, SERVIDOR_T].contains(&m.tipo) || (m.fuentes > 0 && m.watts > 0), "{m:?}");
            let s = Switch::nuevo("x", m.cobre, m.sfp, m.tipo);
            assert!(s.sin_bocas() || s.admite(m.cobre, m.sfp), "{m:?}");
        }
        println!("{} modelos", MODELOS.len());
        assert!(buscar("").is_none() && buscar("Aruba").is_none() && buscar("ArubaCX 6100 24G PoE4").is_none());
    }

    #[test]
    fn un_modelo_propio_se_guarda_y_no_pisa_nada() {
        let c = std::env::temp_dir().join(format!("propios-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let x = Propio { marca: "Marca rara".into(), nombre: "X-9000".into(), cobre: 12, sfp: 2, ..Default::default() };
        let m = agregar_propio(&c, x.clone()).unwrap();
        assert_eq!((m.cobre, m.u, m.tipo), (12, 1, SWITCH_T));
        assert!(std::ptr::eq(buscar("Marca rara X-9000").unwrap(), m));
        assert!(agregar_propio(&c, x.clone()).unwrap_err().contains("ya está"));
        assert!(agregar_propio(&c, Propio { nombre: "PE".into(), u: 0, ..x.clone() }).is_err(), "un switch no va parado");
        assert!(agregar_propio(&c, Propio { nombre: "PE".into(), cobre: 500, ..x.clone() }).is_err());
        std::fs::write(c.join(ARCHIVO_PROPIOS), "{roto").unwrap();
        assert!(agregar_propio(&c, Propio { nombre: "Otro".into(), ..x }).is_err());
        assert_eq!(std::fs::read_to_string(c.join(ARCHIVO_PROPIOS)).unwrap(), "{roto", "un archivo dañado no se pisa");
        assert!(cargar_propios(&c).is_err());
    }

    #[test]
    fn las_plantillas_entran_en_su_rack() {
        for (nombre, _, unidades, equipos) in PLANTILLAS {
            let mut r = Rack { unidades, ..Rack::nuevo(nombre) };
            for (i, (clave, u)) in equipos.iter().enumerate() {
                let m = buscar(clave).unwrap_or_else(|| panic!("{nombre}: no está «{clave}»"));
                if m.u == 0 {
                    continue; // una PDU vertical: va al costado
                }
                assert!(r.entra(*u, m.u, false, None), "{nombre}: «{clave}» no entra en la {u}");
                r.equipos.insert(i.to_string(), *u);
                r.altos.insert(i.to_string(), m.u);
            }
        }
    }
}
