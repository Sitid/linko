//! Switches, patcheras, racks y fichas: lo que se guarda (en los mismos JSON que la versión Python) y todo lo que se
//! puede hacer con ellos, sin ventana. Las mejoras de la revisión viven acá:
//!  1. un archivo que no se puede leer no le borra al rack ese equipo ni sus cables;
//!  2. los guardados que fallan quedan anotados hasta que salen bien (la ventana lo muestra fijo);
//!  3. corregir un puerto cambia solo lo que se tocó, y solo nombre, grupo o IP lo marcan «a mano»;
//!  4. el respaldo de un rack eliminado conserva sus cables;
//!  5. las lecturas van a «Sin asignar» si existe algún switch, aunque no haya uno elegido;
//!  6. renombrar un rack borra el archivo viejo solo si el nuevo se guardó;
//!  7. los uplinks automáticos se rehacen desde los cables y no van a «Sin asignar»;
//! 12. cada respaldo .borrado lleva fecha y hora, y no pisa al anterior.

use crate::analizador::Resultado;
use crate::reglas::{self, *};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const GRIS: u32 = 0xA6A6A6;
/// El patrón de colores de los cables: lo usan igual el dibujo y el Excel.
pub const GRUPOS: [(&str, u32); 9] = [
    ("Datos / estaciones", 0x2F75B5),
    ("CCTV / cámaras", 0x70AD47),
    ("Uplink / crítico", 0xC00000),
    ("Access point", 0xFFD966),
    ("Relojes biométricos", 0xED7D31),
    ("Servidores / almacenamiento", 0x7030A0),
    ("Telefonía", GRIS), // sin color en el patrón
    ("Energía", GRIS),
    ("Sin identificar", GRIS),
];
pub const UPLINK: &str = "Uplink / crítico";
pub const SWITCH_T: &str = "switch";
pub const PATCHERA: &str = "patchera";
// lo demás que va en un rack (los que salen del catálogo)
pub const FIREWALL: &str = "firewall";
pub const SERVIDOR_T: &str = "servidor";
pub const ALMACENAMIENTO: &str = "almacenamiento";
pub const GRABADOR: &str = "grabador";
pub const UPS_T: &str = "ups";
pub const PDU: &str = "pdu";
pub const ORGANIZADOR: &str = "organizador";
pub const BANDEJA: &str = "bandeja";
pub const CIEGA: &str = "ciega";
pub const MAX_COBRE: u32 = 96;
pub const MAX_SFP: u32 = 64;
pub const TOMAS_POR_FILA: u32 = 24;
pub const MAX_TOMAS: u32 = 48;
pub const MAX_UNIDADES: u32 = 48;

pub fn grupo_de(tipo: &str) -> &'static str {
    match tipo {
        PC | IMPRESORA | INDUSTRIAL => "Datos / estaciones",
        CAMARA | NVR => "CCTV / cámaras",
        SWITCH | SWITCH_OCULTO | ROUTER | RED => UPLINK,
        AP => "Access point",
        RELOJ => "Relojes biométricos",
        SERVIDOR | NAS => "Servidores / almacenamiento",
        TELEFONO => "Telefonía",
        UPS => "Energía",
        _ => "Sin identificar",
    }
}

/// Los grupos con su color tal como los dejó el usuario (colores.json); vacía = los de fábrica (GRUPOS).
static PALETA: std::sync::RwLock<Vec<(String, u32)>> = std::sync::RwLock::new(Vec::new());

/// Los grupos en uso: primero los de fábrica (con el color que tengan ahora), después los que sumó el usuario.
pub fn grupos() -> Vec<(String, u32)> {
    let p = PALETA.read().unwrap();
    if p.is_empty() { GRUPOS.iter().map(|(g, c)| (g.to_string(), *c)).collect() } else { p.clone() }
}

pub fn es_de_fabrica(grupo: &str) -> bool {
    GRUPOS.iter().any(|(g, _)| *g == grupo)
}

pub fn color_grupo(grupo: &str) -> u32 {
    let p = PALETA.read().unwrap();
    let hallado = if p.is_empty() { GRUPOS.iter().find(|(g, _)| *g == grupo).map(|(_, c)| *c) }
                  else { p.iter().find(|(g, _)| g == grupo).map(|(_, c)| *c) };
    hallado.unwrap_or(GRIS)
}

#[derive(Serialize, Deserialize)]
struct GrupoJson {
    grupo: String,
    color: String,
}

/// colores.json → la paleta. Los grupos de fábrica que falten vuelven con su color (los usa la identificación automática).
pub fn leer_grupos(texto: &str) -> Vec<(String, u32)> {
    let leidos: Vec<GrupoJson> = serde_json::from_str(texto).unwrap_or_default();
    let mut v: Vec<(String, u32)> = GRUPOS.iter().map(|(g, c)| (g.to_string(), *c)).collect();
    for l in leidos {
        let nombre = l.grupo.trim().to_string();
        let Ok(color) = u32::from_str_radix(l.color.trim().trim_start_matches('#'), 16) else { continue };
        if nombre.is_empty() || color > 0xFFFFFF {
            continue;
        }
        match v.iter_mut().find(|(g, _)| *g == nombre) {
            Some(g) => g.1 = color,
            None => v.push((nombre, color)),
        }
    }
    v
}

pub fn poner_grupos(v: Vec<(String, u32)>) {
    *PALETA.write().unwrap() = v;
}

pub fn color_de(f: &Ficha) -> u32 {
    color_grupo(&f.grupo)
}

/// Negro o blanco, el que se lea sobre ese color.
pub fn texto_sobre(color: u32) -> u32 {
    let (r, g, b) = ((color >> 16) & 0xFF, (color >> 8) & 0xFF, color & 0xFF);
    if 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 150.0 { 0x000000 } else { 0xFFFFFF }
}

/// Lo que se guarda en un puerto.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Ficha {
    pub clave: String,
    pub grupo: String,
    pub nombre: String,
    pub tipo: String,
    pub ip: String,
    pub marca: String,
    pub modelo: String,
    pub mac: String,
    pub nota: String,
    pub fecha: String,
    /// cargada o corregida a mano: la lectura ya no la pisa
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
    /// la puso el rack al tender un cable entre dos switches
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enlace: bool,
    /// cualquier otro dato que traiga el archivo (de otra versión): se conserva tal cual
    #[serde(flatten)]
    pub otros: Map<String, Value>,
}

/// Lo que se escribe en el puerto: el nombre o, si no tiene, qué es.
pub fn etiqueta(f: &Ficha) -> String {
    let que = if f.tipo == SWITCH || f.tipo == SWITCH_OCULTO { "Switch" } else { reglas::corto(&f.tipo) };
    let que = if que == "Desconocido" { "" } else { que };
    [f.nombre.as_str(), que, f.ip.as_str(), f.grupo.as_str()].into_iter().find(|x| !x.is_empty()).unwrap_or("").to_string()
}

/// La ficha de una lectura (Analizador.resultado()).
pub fn ficha_de(r: &Resultado, clave: &str, nota: &str) -> Ficha {
    let mut nota = nota.to_string();
    if r.nombre.is_empty() && !r.grabado.is_empty() && !r.grabado.starts_with("graba") {
        // cámara sin nombre: DVR y canal
        nota = [nota.as_str(), r.grabado.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ");
    }
    Ficha { clave: clave.into(), grupo: grupo_de(&r.tipo).into(), nombre: r.nombre.clone(), tipo: r.tipo.clone(),
            ip: r.ip.clone(), marca: r.marca.clone(), modelo: r.modelo.clone(), mac: r.mac.clone(), nota,
            fecha: crate::red::hora_local("%Y-%m-%d %H:%M"), ..Default::default() }
}

/// El archivo de un nombre: sin los caracteres que Windows no acepta.
pub fn archivo(nombre: &str) -> String {
    let limpio: String = nombre.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    format!("{}.json", limpio.trim_matches(|c| c == ' ' || c == '.'))
}

/// Entero o nada: se escribe a un temporal y se reemplaza (un corte de luz no deja el archivo por la mitad).
pub fn escribir_json(ruta: &Path, valor: &impl Serialize) -> std::io::Result<()> {
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    let temporal = ruta.with_extension("tmp");
    std::fs::write(&temporal, serde_json::to_vec_pretty(valor).map_err(std::io::Error::other)?)?;
    std::fs::rename(&temporal, ruta)
}

/// Deja el archivo como respaldo con fecha y hora: «HP.20261213-153000.borrado». Si ya hay uno de ese segundo, -2, -3…
pub fn respaldar(ruta: &Path) -> std::io::Result<PathBuf> {
    let tallo = ruta.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let fecha = crate::red::hora_local("%Y%m%d-%H%M%S");
    let mut destino = ruta.with_file_name(format!("{tallo}.{fecha}.borrado"));
    let mut n = 2;
    while destino.exists() {
        destino = ruta.with_file_name(format!("{tallo}.{fecha}-{n}.borrado"));
        n += 1;
    }
    std::fs::rename(ruta, &destino)?;
    Ok(destino)
}

fn id_nuevo() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CUENTA: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64;
    let x = t ^ (std::process::id() as u64).rotate_left(40) ^ CUENTA.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{:08x}", (x.wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 32) as u32)
}

// ======================================================================
// Switch (y patchera)
// ======================================================================

/// Los puertos de cobre son 1..=cobre y los SFP -1..=-sfp: en negativo, para que un equipo cargado en un SFP no
/// cambie de lugar cuando se corrige la cantidad de cobre. `numero` da el que se ve en el frente.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub nombre: String,
    pub tipo: String,
    /// no cambia al renombrar: por él lo ubican el rack y sus cables
    pub id: String,
    pub cobre: u32,
    pub sfp: u32,
    /// marca y modelo del catálogo («Aruba CX 6200F 48G PoE4»); vacío: un equipo genérico de una unidad
    pub modelo: String,
    pub puertos: BTreeMap<i32, Ficha>,
    /// lo que dice la configuración del switch de cada puerto (leída por consola o de un archivo)
    pub config: BTreeMap<i32, ConfigPuerto>,
    /// número → nombre de las VLANs de esa configuración
    pub vlans: BTreeMap<u16, String>,
    /// de dónde y cuándo se leyó la configuración
    pub config_leida: String,
}

/// Lo que la configuración del switch dice de un puerto.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ConfigPuerto {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub interfaz: String,
    /// «acceso», «troncal» o «híbrido»
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub modo: String,
    /// la VLAN sin etiqueta: la de acceso, la nativa o la PVID
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u16>,
    /// VLANs etiquetadas permitidas, como las escribe el switch («1,10,40-45»)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub etiquetadas: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voz: Option<u16>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub descripcion: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub velocidad: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apagado: bool,
}

impl ConfigPuerto {
    /// «VLAN 10 · troncal (1,10,40) · voz 45 · 100 full · apagado»
    pub fn resumen(&self, vlans: &BTreeMap<u16, String>) -> String {
        let mut partes = Vec::new();
        if let Some(v) = self.vlan {
            partes.push(match vlans.get(&v).filter(|n| !n.is_empty()) { Some(n) => format!("VLAN {v} ({n})"), None => format!("VLAN {v}") });
        }
        if !self.modo.is_empty() {
            partes.push(if self.etiquetadas.is_empty() { self.modo.clone() } else { format!("{} ({})", self.modo, self.etiquetadas) });
        }
        if let Some(v) = self.voz {
            partes.push(format!("voz {v}"));
        }
        if !self.velocidad.is_empty() {
            partes.push(self.velocidad.clone());
        }
        if self.apagado {
            partes.push("apagado".into());
        }
        partes.join(" · ")
    }
}

#[derive(Serialize, Deserialize)]
struct SwitchJson {
    nombre: String,
    #[serde(default)]
    tipo: Option<String>,
    #[serde(default)]
    id: Option<String>,
    cobre: u32,
    sfp: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    modelo: String,
    #[serde(default)]
    puertos: BTreeMap<String, Ficha>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    config: BTreeMap<String, ConfigPuerto>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    vlans: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    config_leida: String,
}

impl Switch {
    pub fn nuevo(nombre: &str, cobre: u32, sfp: u32, tipo: &str) -> Switch {
        Switch { nombre: nombre.into(), tipo: tipo.into(), id: id_nuevo(), cobre, sfp, modelo: String::new(), puertos: BTreeMap::new(),
                 config: BTreeMap::new(), vlans: BTreeMap::new(), config_leida: String::new() }
    }

    pub fn es_patchera(&self) -> bool {
        self.tipo == PATCHERA
    }

    /// Los que se enlazan entre sí: un cable entre dos de estos es un uplink.
    pub fn es_red(&self) -> bool {
        self.tipo == SWITCH_T || self.tipo == FIREWALL
    }

    /// Los que tienen las bocas en la cara de atrás.
    pub fn bocas_atras(&self) -> bool {
        [SERVIDOR_T, ALMACENAMIENTO, GRABADOR, UPS_T].contains(&self.tipo.as_str())
    }

    /// Una tapa, un organizador, una bandeja…: no tiene dónde enchufar un cable de red.
    pub fn sin_bocas(&self) -> bool {
        self.cobre + self.sfp == 0
    }

    pub fn del_catalogo(&self) -> Option<&'static crate::catalogo::Modelo> {
        crate::catalogo::buscar(&self.modelo)
    }

    /// Cuántas unidades ocupa.
    pub fn alto(&self) -> u32 {
        self.del_catalogo().map_or(1, |m| m.u.max(1))
    }

    /// Una PDU que va parada al costado, sin ocupar unidades.
    pub fn vertical(&self) -> bool {
        self.del_catalogo().is_some_and(|m| m.u == 0)
    }

    /// Cuántas entradas de corriente tiene. Sin modelo, una.
    pub fn fuentes(&self) -> u32 {
        self.del_catalogo().map_or(!self.es_patchera() as u32, |m| m.fuentes)
    }

    /// Cuántas tomas de corriente ofrece (PDU y UPS).
    pub fn tomas(&self) -> u32 {
        self.del_catalogo().map_or(0, |m| m.tomas)
    }

    pub fn ids(&self) -> Vec<i32> {
        (1..=self.cobre as i32).chain((1..=self.sfp as i32).map(|i| -i)).collect()
    }

    pub fn numero(&self, p: i32) -> i32 {
        if p > 0 { p } else { self.cobre as i32 - p }
    }

    /// (columna, fila) del puerto en el frente. Switch: impares arriba y pares abajo. Patchera: de corrido.
    pub fn lugar(&self, p: i32) -> (u32, u32) {
        let i = p.unsigned_abs() - 1;
        if self.es_patchera() { (i % TOMAS_POR_FILA, i / TOMAS_POR_FILA) } else { (i / 2, i % 2) }
    }

    pub fn columnas(&self) -> u32 {
        if self.es_patchera() { self.cobre.min(TOMAS_POR_FILA) } else { self.cobre.div_ceil(2) }
    }

    pub fn filas(&self) -> u32 {
        self.ids().iter().map(|p| self.lugar(*p).1).max().unwrap_or(0) + 1
    }

    pub fn admite(&self, cobre: u32, sfp: u32) -> bool {
        if self.es_patchera() { (1..=MAX_TOMAS).contains(&cobre) && sfp == 0 }
        else { cobre + sfp > 0 && cobre <= MAX_COBRE && sfp <= MAX_SFP }
    }

    pub fn existe(&self, p: i32) -> bool {
        (p > 0 && p <= self.cobre as i32) || (p < 0 && -p <= self.sfp as i32)
    }

    /// Los puertos con equipo que quedarían afuera con esas cantidades.
    pub fn sobran(&self, cobre: u32, sfp: u32) -> Vec<i32> {
        self.ids().into_iter()
            .filter(|p| self.puertos.contains_key(p) && !((*p > 0 && *p <= cobre as i32) || (*p < 0 && -*p <= sfp as i32)))
            .collect()
    }

    /// Cambia las cantidades y devuelve las fichas de los puertos que quedaron afuera.
    pub fn redimensionar(&mut self, cobre: u32, sfp: u32) -> Vec<Ficha> {
        let afuera = self.sobran(cobre, sfp).into_iter().filter_map(|p| self.puertos.remove(&p)).collect();
        // la configuración se vuelve a ubicar por su interfaz: se leyó con otro tamaño y ahora 1/1/25 puede ser el SFP 1
        let ubicar = |c: &ConfigPuerto, cobre, sfp| crate::config_switch::ubicar(&c.interfaz, cobre, sfp);
        for (p, c) in std::mem::take(&mut self.config) {
            // si su nombre no la ubica donde está (sin nombre, o guardada de otra forma), se queda en su número
            let q = if ubicar(&c, self.cobre, self.sfp) == Some(p) { ubicar(&c, cobre, sfp) } else { Some(p) };
            if let Some(q) = q.filter(|q| (*q > 0 && *q <= cobre as i32) || (*q < 0 && -*q <= sfp as i32)) {
                self.config.entry(q).or_insert(c);
            }
        }
        self.cobre = cobre;
        self.sfp = sfp;
        afuera
    }

    pub fn guardar(&self, carpeta: &Path) -> std::io::Result<()> {
        let json = SwitchJson { nombre: self.nombre.clone(), tipo: Some(self.tipo.clone()), id: Some(self.id.clone()),
                                cobre: self.cobre, sfp: self.sfp, modelo: self.modelo.clone(),
                                puertos: self.puertos.iter().map(|(p, f)| (p.to_string(), f.clone())).collect(),
                                config: self.config.iter().map(|(p, c)| (p.to_string(), c.clone())).collect(),
                                vlans: self.vlans.iter().map(|(v, n)| (v.to_string(), n.clone())).collect(),
                                config_leida: self.config_leida.clone() };
        escribir_json(&carpeta.join(archivo(&self.nombre)), &json)
    }

    pub fn cargar(ruta: &Path) -> Result<Switch, String> {
        let d: SwitchJson = serde_json::from_slice(&std::fs::read(ruta).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut puertos = BTreeMap::new();
        for (p, f) in d.puertos {
            puertos.insert(p.trim().parse::<i32>().map_err(|_| format!("puerto «{p}» no es un número"))?, f);
        }
        // los de la versión 1.4 no traían id: vale su nombre
        let id = d.id.filter(|i| !i.is_empty()).unwrap_or_else(|| d.nombre.clone());
        Ok(Switch { tipo: d.tipo.unwrap_or_else(|| SWITCH_T.into()), id, nombre: d.nombre, cobre: d.cobre, sfp: d.sfp, modelo: d.modelo, puertos,
                   config: d.config.into_iter().filter_map(|(p, c)| Some((p.parse().ok()?, c))).collect(),
                   vlans: d.vlans.into_iter().filter_map(|(v, n)| Some((v.parse().ok()?, n))).collect(), config_leida: d.config_leida })
    }
}

// ======================================================================
// Rack
// ======================================================================

/// Un cable entre dos puertos: (equipo, puerto, equipo, puerto). Se guarda como [id, p, id, p].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cable(pub String, pub i32, pub String, pub i32);

impl Cable {
    pub fn toca(&self, equipo: &str, puerto: i32) -> bool {
        (self.0 == equipo && self.1 == puerto) || (self.2 == equipo && self.3 == puerto)
    }
    pub fn otra_punta(&self, equipo: &str, puerto: i32) -> (String, i32) {
        if self.0 == equipo && self.1 == puerto { (self.2.clone(), self.3) } else { (self.0.clone(), self.1) }
    }
    pub fn de_equipo(&self, equipo: &str) -> bool {
        self.0 == equipo || self.2 == equipo
    }
}

/// Un cable de corriente: (equipo, su fuente, PDU o UPS, la toma), con la fuente y la toma desde 1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Enchufe(pub String, pub u32, pub String, pub u32);

impl Enchufe {
    pub fn de_equipo(&self, id: &str) -> bool {
        self.0 == id || self.2 == id
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rack {
    pub nombre: String,
    pub unidades: u32,
    /// id del equipo -> unidad que ocupa (la 1 es la de arriba)
    pub equipos: BTreeMap<String, u32>,
    pub cables: Vec<Cable>,
    /// id del equipo -> cuántas unidades ocupa, solo los de más de una. Va acá y no solo en el catálogo para que un
    /// equipo cuyo archivo no se pudo leer conserve su lugar.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub altos: BTreeMap<String, u32>,
    /// profundidad del gabinete, en mm
    #[serde(default = "fondo_comun", skip_serializing_if = "es_fondo_comun")]
    pub fondo: u32,
    /// los que van en los parantes de atrás, con el frente hacia atrás
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub atras: BTreeSet<String>,
    /// PDU paradas al costado, atrás: id -> lado, mirando de frente (-1 izquierda, 1 derecha)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub verticales: BTreeMap<String, i8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub energia: Vec<Enchufe>,
    /// los pasos del armado que ya se hicieron
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hecho: BTreeSet<String>,
}

pub const FONDO_COMUN: u32 = 800;

fn fondo_comun() -> u32 {
    FONDO_COMUN
}

fn es_fondo_comun(f: &u32) -> bool {
    *f == FONDO_COMUN
}

impl Rack {
    pub fn nuevo(nombre: &str) -> Rack {
        Rack { nombre: nombre.into(), unidades: 12, equipos: BTreeMap::new(), cables: vec![], altos: BTreeMap::new(), fondo: FONDO_COMUN,
               atras: BTreeSet::new(), verticales: BTreeMap::new(), energia: vec![], hecho: BTreeSet::new() }
    }

    pub fn alto(&self, id: &str) -> u32 {
        self.altos.get(id).copied().unwrap_or(1).max(1)
    }

    /// Todo lo que hay: lo que ocupa unidades y las PDU verticales.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.equipos.keys().chain(self.verticales.keys())
    }

    pub fn tiene(&self, id: &str) -> bool {
        self.equipos.contains_key(id) || self.verticales.contains_key(id)
    }

    /// El equipo que ocupa esa unidad en esa cara (el de más de una, en cualquiera de las suyas). Uno adelante y otro
    /// atrás pueden compartir la unidad; si se tocan por la profundidad lo dicen los controles.
    pub fn en_cara(&self, u: u32, atras: bool) -> Option<&str> {
        self.equipos.iter().find(|(id, desde)| self.atras.contains(*id) == atras && (**desde..**desde + self.alto(id)).contains(&u)).map(|(id, _)| id.as_str())
    }

    /// Si en esa cara entran `alto` unidades desde la `u`, sin contar lo que ocupa `menos`.
    pub fn entra(&self, u: u32, alto: u32, atras: bool, menos: Option<&str>) -> bool {
        u >= 1 && u + alto - 1 <= self.unidades && (u..u + alto).all(|x| self.en_cara(x, atras).is_none_or(|id| Some(id) == menos))
    }

    /// La primera unidad desde donde entran `alto` seguidas en esa cara, o None si no hay lugar.
    pub fn libre(&self, alto: u32, atras: bool) -> Option<u32> {
        (1..=self.unidades).find(|u| self.entra(*u, alto, atras, None))
    }

    /// El costado donde entra otra PDU vertical.
    pub fn lado_libre(&self) -> Option<i8> {
        [-1, 1].into_iter().find(|l| !self.verticales.values().any(|x| x == l))
    }

    /// Cambió de lugar: en «Instalar», su paso vuelve a quedar sin hacer.
    fn por_montar(&mut self, id: &str) {
        self.hecho.remove(&format!("equipo:{id}"));
    }

    pub fn enchufe_de(&self, equipo: &str, fuente: u32) -> Option<&Enchufe> {
        self.energia.iter().find(|e| e.0 == equipo && e.1 == fuente)
    }

    pub fn cable_en(&self, equipo: &str, puerto: i32) -> Option<usize> {
        self.cables.iter().position(|c| c.toca(equipo, puerto))
    }

    pub fn otra_punta(&self, equipo: &str, puerto: i32) -> Option<(String, i32)> {
        self.cable_en(equipo, puerto).map(|i| self.cables[i].otra_punta(equipo, puerto))
    }

    /// Saca los cables a puertos que ya no existen, pero solo de equipos que se pudieron leer: un equipo cuyo
    /// archivo falta o está dañado se queda en el rack con sus cables (mejora 1). Devuelve los cables quitados.
    pub fn podar(&mut self, por_id: &HashMap<String, &Switch>) -> Vec<Cable> {
        let sobra = |id: &str, p: i32| por_id.get(id).is_some_and(|sw| !sw.existe(p));
        let (quitados, quedan): (Vec<Cable>, Vec<Cable>) = std::mem::take(&mut self.cables)
            .into_iter().partition(|c| sobra(&c.0, c.1) || sobra(&c.2, c.3));
        self.cables = quedan;
        quitados
    }

    pub fn guardar(&self, carpeta: &Path) -> std::io::Result<()> {
        escribir_json(&carpeta.join(archivo(&self.nombre)), self)
    }

    pub fn cargar(ruta: &Path) -> Result<Rack, String> {
        serde_json::from_slice(&std::fs::read(ruta).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
}

/// Un cable entre dos switches (o un switch y un firewall) es un uplink: cada puerto libre queda cargado con el nombre del otro switch.
pub fn marcar_uplink(a: &mut Switch, pa: i32, b: &Switch) {
    if a.es_red() && b.es_red() && !a.puertos.contains_key(&pa) {
        a.puertos.insert(pa, Ficha { clave: format!("E{}", id_nuevo()), grupo: UPLINK.into(), nombre: String::new(),
                                     tipo: SWITCH.into(), fecha: crate::red::hora_local("%Y-%m-%d %H:%M"), manual: true,
                                     enlace: true, ..Default::default() });
    }
}

/// Al quitar el cable se va lo que marcar_uplink puso solo (no lo que cargó o corrigió el usuario).
pub fn desmarcar_uplink(sw: &mut Switch, p: i32) -> bool {
    if sw.puertos.get(&p).is_some_and(|f| f.enlace) {
        sw.puertos.remove(&p);
        return true;
    }
    false
}

/// El color del cable que va a un servidor, un NAS, un grabador o una UPS, aunque su boca no tenga nada cargado.
pub fn color_de_equipo(tipo: &str) -> Option<u32> {
    let grupo = match tipo {
        SERVIDOR_T | ALMACENAMIENTO => grupo_de(SERVIDOR),
        GRABADOR => grupo_de(NVR),
        UPS_T => grupo_de(UPS),
        _ => return None,
    };
    Some(color_grupo(grupo))
}

/// (texto, color) de un puerto en el rack: lo que tiene cargado; si está libre pero tiene cable, a dónde va y el
/// color de lo que hay en esa punta. Libre y sin cable: ("", None).
pub fn lo_que_hay(rack: &Rack, por_id: &HashMap<String, &Switch>, sw: &Switch, p: i32) -> (String, Option<u32>) {
    if let Some(f) = sw.puertos.get(&p) {
        return (etiqueta(f), Some(color_de(f)));
    }
    if let Some((otro, q)) = rack.otra_punta(&sw.id, p) {
        if let Some(o) = por_id.get(&otro) {
            return (format!("→ {} {}", o.nombre, o.numero(q)), o.puertos.get(&q).map(color_de).or(color_de_equipo(&o.tipo)));
        }
        return ("→ (equipo que no se pudo leer)".into(), None);
    }
    (String::new(), None)
}

// ======================================================================
// Taller: todo lo que hay, y lo que se hace con ello
// ======================================================================

pub struct Taller {
    pub carpeta_switches: PathBuf,
    pub carpeta_racks: PathBuf,
    /// la carpeta de la base: ahí van también los modelos propios, los precios y el plan de red
    pub campo: PathBuf,
    /// lo que cuesta cada cosa de «Materiales», cargado por el usuario
    pub precios: Precios,
    pub plan: crate::plan_red::PlanRed,
    /// archivos dañados al abrir: no se los pisa
    danados: Vec<&'static str>,
    pub switches: Vec<Switch>,
    pub racks: Vec<Rack>,
    /// archivos que no se pudieron leer (no se tocan; se avisan)
    pub ilegibles: Vec<String>,
    /// fichas sin puerto de lecturas terminadas
    pub bandeja: Vec<Ficha>,
    /// fichas de las lecturas en curso que todavía no tienen puerto
    pub vivas: Vec<Ficha>,
    en_curso: HashSet<String>,
    /// clave de una lectura en curso -> id del switch donde se guardó (se sigue actualizando)
    asignadas: HashMap<String, String>,
    /// la ficha marcada: la que va al próximo puerto que se toque
    pub elegida: Option<String>,
    /// guardados que fallaron y todavía no salieron bien: qué -> error (mejora 2)
    errores: BTreeMap<String, String>,
    /// hubo un error nuevo y la ventana todavía no avisó con un cartel
    pub avisar_error: bool,
    /// avisos de una sola vez (un renombrado que no se pudo hacer)
    pub mensajes: Vec<String>,
    /// lo que está señalado en una pestaña, para resaltarlo en la otra: (equipo, puerto). No se guarda.
    pub foco: Option<(String, Option<i32>)>,
    /// un equipo elegido en el rack que la pestaña «Switch» tiene que mostrar
    pub ir_a: Option<String>,
}

/// Precios de los materiales: qué -> cuánto cada uno. Los pone el usuario; el programa no trae ninguno.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Precios {
    pub moneda: String,
    pub cada_uno: BTreeMap<String, f64>,
}

impl Default for Precios {
    fn default() -> Precios {
        Precios { moneda: "USD".into(), cada_uno: BTreeMap::new() }
    }
}

impl Precios {
    /// (lo que suma la lista, cuántos renglones no tienen precio)
    pub fn total(&self, materiales: &[(String, String, u32)]) -> (f64, usize) {
        let precio = |que: &str| self.cada_uno.get(que).filter(|p| **p > 0.0);
        (materiales.iter().filter_map(|(_, que, n)| precio(que).map(|p| p * *n as f64)).sum(), materiales.iter().filter(|(_, que, _)| precio(que).is_none()).count())
    }

    /// «USD 1.234,50»
    pub fn plata(&self, x: f64) -> String {
        let centavos = (x * 100.0).round() as i64;
        let entero = (centavos / 100).to_string();
        let miles: Vec<&str> = (0..entero.len()).rev().step_by(3).map(|fin| &entero[fin.saturating_sub(2)..=fin]).collect();
        format!("{} {},{:02}", self.moneda, miles.into_iter().rev().collect::<Vec<_>>().join("."), centavos % 100)
    }
}

const PRECIOS: &str = "precios.json";
const PLAN: &str = "plan_red.json";
const SIN_ASIGNAR: &str = "sin_asignar.json";
const COLORES: &str = "colores.json";

/// Lo guardado en ese archivo; si no está, lo de fábrica; si no se puede leer, también, y el error.
fn leer_o_comun<T: Default + for<'a> Deserialize<'a>>(ruta: &Path) -> (T, Option<String>) {
    match std::fs::read(ruta) {
        Ok(d) => match serde_json::from_slice(&d) { Ok(x) => (x, None), Err(e) => (T::default(), Some(e.to_string())) },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (T::default(), None),
        Err(e) => (T::default(), Some(e.to_string())),
    }
}

impl Taller {
    pub fn cargar(campo: &Path) -> Taller {
        let carpeta_switches = campo.join("switches");
        let carpeta_racks = campo.join("racks");
        let mut ilegibles = Vec::new();
        let mut switches = Vec::new();
        for ruta in jsons(&carpeta_switches) {
            match Switch::cargar(&ruta) {
                Ok(sw) => switches.push(sw),
                Err(e) => ilegibles.push(format!("{}: {e}", ruta.display())),
            }
        }
        if let Err(e) = crate::catalogo::cargar_propios(campo) {
            ilegibles.push(e);
        }
        let mut danados = Vec::new();
        let mut anotar = |archivo: &'static str, e: Option<String>| if let Some(e) = e {
            danados.push(archivo);
            ilegibles.push(format!("{archivo}: {e}"));
        };
        let (precios, e) = leer_o_comun(&campo.join(PRECIOS));
        anotar(PRECIOS, e);
        let (plan, e) = leer_o_comun(&campo.join(PLAN));
        anotar(PLAN, e);
        let (bandeja, e) = leer_o_comun(&campo.join(SIN_ASIGNAR));
        anotar(SIN_ASIGNAR, e);
        anotar(COLORES, leer_o_comun::<Vec<GrupoJson>>(&campo.join(COLORES)).1); // los pone `cargar_grupos`
        let mut racks = Vec::new();
        for ruta in jsons(&carpeta_racks) {
            match Rack::cargar(&ruta) {
                Ok(r) => racks.push(r),
                Err(e) => ilegibles.push(format!("{}: {e}", ruta.display())),
            }
        }
        switches.sort_by_key(|s| s.nombre.to_lowercase());
        racks.sort_by_key(|r| r.nombre.to_lowercase());
        Taller { carpeta_switches, carpeta_racks, campo: campo.into(), precios, plan, danados, switches, racks, ilegibles, bandeja, vivas: vec![],
                 en_curso: HashSet::new(), asignadas: HashMap::new(), elegida: None, errores: BTreeMap::new(),
                 avisar_error: false, mensajes: vec![], foco: None, ir_a: None }
    }

    // ---------- guardado ----------

    fn registrar(&mut self, que: String, r: std::io::Result<()>) {
        match r {
            Ok(()) => {
                self.errores.remove(&que);
            }
            Err(e) => {
                if self.errores.is_empty() {
                    self.avisar_error = true;
                }
                self.errores.insert(que, e.to_string());
            }
        }
    }

    /// El primer guardado pendiente que falló, para mostrar fijo hasta que salga bien.
    pub fn error_guardado(&self) -> Option<String> {
        self.errores.iter().next().map(|(que, e)| format!("No pude guardar {que}: {e}"))
    }

    pub fn guardar_switch(&mut self, id: &str) {
        let Some(sw) = self.switch(id) else { return };
        let r = sw.guardar(&self.carpeta_switches);
        self.registrar(format!("el switch «{}»", sw.nombre), r);
    }

    pub fn guardar_rack(&mut self, nombre: &str) {
        let Some(rack) = self.rack(nombre) else { return };
        let r = rack.guardar(&self.carpeta_racks);
        self.registrar(format!("el rack «{nombre}»"), r);
    }

    /// La ruta de ese archivo, si se puede escribir: uno que estaba dañado al abrir no se pisa.
    fn suelto(&self, archivo: &'static str) -> std::io::Result<PathBuf> {
        if self.danados.contains(&archivo) {
            return Err(std::io::Error::other(format!("{archivo} está dañado y no lo piso: corregilo o cambiale el nombre, y volvé a abrir el programa")));
        }
        Ok(self.campo.join(archivo))
    }

    fn guardar_suelto(&mut self, archivo: &'static str, que: &str, r: impl FnOnce(&Path, &Taller) -> std::io::Result<()>) {
        let r = self.suelto(archivo).and_then(|ruta| r(&ruta, self));
        self.registrar(que.into(), r);
    }

    pub fn guardar_precios(&mut self) {
        self.guardar_suelto(PRECIOS, "los precios", |ruta, t| escribir_json(ruta, &t.precios));
    }

    pub fn guardar_plan(&mut self) {
        self.guardar_suelto(PLAN, "el plan de red", |ruta, t| escribir_json(ruta, &t.plan));
    }

    /// Deja en el switch lo que se leyó de su configuración (reemplaza la anterior).
    pub fn aplicar_config(&mut self, id: &str, leida: crate::config_switch::Leida, origen: &str) {
        let Some(sw) = self.switch_mut(id) else { return };
        sw.config = leida.puertos;
        sw.vlans = leida.vlans;
        sw.config_leida = origen.to_string();
        self.guardar_switch(id);
    }

    /// Carga colores.json (si no está, quedan los colores de fábrica).
    pub fn cargar_grupos(&self) {
        poner_grupos(leer_grupos(&std::fs::read_to_string(self.campo.join(COLORES)).unwrap_or_default()));
    }

    /// Deja la paleta nueva. Los grupos renombrados (viejo, nuevo) se cambian también en los puertos y en «Sin asignar».
    pub fn guardar_grupos(&mut self, v: Vec<(String, u32)>, renombrados: &[(String, String)]) {
        let json: Vec<GrupoJson> = v.iter().map(|(g, c)| GrupoJson { grupo: g.clone(), color: format!("#{c:06X}") }).collect();
        if let Err(e) = self.suelto(COLORES).and_then(|ruta| escribir_json(&ruta, &json)) {
            self.mensajes.push(format!("No se pudieron guardar los colores: {e}"));
            return;
        }
        poner_grupos(v);
        for (viejo, nuevo) in renombrados {
            let ids: Vec<String> = self.switches.iter_mut()
                .filter_map(|s| {
                    let mut cambio = false;
                    for f in s.puertos.values_mut().filter(|f| f.grupo == *viejo) {
                        f.grupo = nuevo.clone();
                        cambio = true;
                    }
                    cambio.then(|| s.id.clone())
                })
                .collect();
            for id in ids {
                self.guardar_switch(&id);
            }
            if self.bandeja.iter().any(|f| f.grupo == *viejo) {
                self.bandeja.iter_mut().filter(|f| f.grupo == *viejo).for_each(|f| f.grupo = nuevo.clone());
                self.guardar_bandeja();
            }
        }
    }

    /// Cuántos puertos (y fichas sin asignar) usan ese grupo.
    pub fn usos_de_grupo(&self, grupo: &str) -> usize {
        self.switches.iter().flat_map(|s| s.puertos.values()).chain(self.bandeja.iter()).filter(|f| f.grupo == grupo).count()
    }

    pub fn guardar_bandeja(&mut self) {
        self.guardar_suelto(SIN_ASIGNAR, "«Sin asignar»", |ruta, t| escribir_json(ruta, &t.bandeja));
    }

    // ---------- búsquedas ----------

    pub fn switch(&self, id: &str) -> Option<&Switch> {
        self.switches.iter().find(|s| s.id == id)
    }

    pub fn switch_mut(&mut self, id: &str) -> Option<&mut Switch> {
        self.switches.iter_mut().find(|s| s.id == id)
    }

    pub fn por_nombre(&self, nombre: &str) -> Option<&Switch> {
        self.switches.iter().find(|s| s.nombre == nombre)
    }

    pub fn rack(&self, nombre: &str) -> Option<&Rack> {
        self.racks.iter().find(|r| r.nombre == nombre)
    }

    fn rack_mut(&mut self, nombre: &str) -> Option<&mut Rack> {
        self.racks.iter_mut().find(|r| r.nombre == nombre)
    }

    pub fn por_id(&self) -> HashMap<String, &Switch> {
        self.switches.iter().map(|s| (s.id.clone(), s)).collect()
    }

    pub fn en_que_rack(&self, id: &str) -> Option<&str> {
        self.racks.iter().find(|r| r.tiene(id)).map(|r| r.nombre.as_str())
    }

    /// Que no haya otro equipo (o rack, según `racks`) con un nombre que da el mismo archivo, ni un archivo con ese nombre
    /// que no se pudo leer: guardar encima lo borraría.
    pub fn nombre_libre(&self, nombre: &str, racks: bool) -> bool {
        let a = archivo(nombre).to_lowercase();
        let usados: Vec<String> = if racks { self.racks.iter().map(|r| archivo(&r.nombre).to_lowercase()).collect() }
                                  else { self.switches.iter().map(|s| archivo(&s.nombre).to_lowercase()).collect() };
        let carpeta = if racks { &self.carpeta_racks } else { &self.carpeta_switches };
        !nombre.trim().is_empty() && a != ".json" && !usados.contains(&a) && !carpeta.join(&a).exists()
    }

    // ---------- fichas ----------

    /// Las fichas sin puerto: primero las de las lecturas en curso, después «Sin asignar» (la más nueva primero).
    pub fn fichas(&self) -> Vec<(Ficha, bool)> {
        self.vivas.iter().map(|f| (f.clone(), true)).chain(self.bandeja.iter().rev().map(|f| (f.clone(), false))).collect()
    }

    /// Las lecturas en curso. La que ya tiene puerto se sigue actualizando ahí (la IP o el nombre pueden llegar
    /// después); las demás son fichas. Devuelve si apareció una nueva (para marcarla).
    pub fn mostrar(&mut self, vivas: Vec<Ficha>) {
        if self.switches.is_empty() && self.asignadas.is_empty() {
            return;
        }
        self.en_curso = vivas.iter().map(|f| f.clave.clone()).collect();
        let mut libres = Vec::new();
        for f in vivas {
            if let Some(id) = self.asignadas.get(&f.clave).cloned() {
                self.actualizar(&id, f);
            } else if !self.switches.is_empty() {
                libres.push(f);
            }
        }
        let nuevas: Vec<String> = libres.iter().filter(|f| !self.vivas.iter().any(|v| v.clave == f.clave))
            .map(|f| f.clave.clone()).collect();
        self.vivas = libres;
        if let Some(primera) = nuevas.into_iter().next() {
            self.elegida = Some(primera);
        }
        if self.elegida.as_ref().is_some_and(|e| !self.fichas().iter().any(|(f, _)| f.clave == *e)) {
            self.elegida = None;
        }
    }

    /// Una lectura que terminó: si no tiene puerto, queda en «Sin asignar» para ponerla después.
    pub fn terminada(&mut self, ficha: Ficha) {
        self.en_curso.remove(&ficha.clave);
        if let Some(id) = self.asignadas.remove(&ficha.clave) {
            self.actualizar(&id, ficha);
        } else if !self.switches.is_empty() {
            self.vivas.retain(|v| v.clave != ficha.clave);
            self.bandeja.push(ficha);
            self.guardar_bandeja();
        }
    }

    fn actualizar(&mut self, id: &str, ficha: Ficha) {
        let Some(sw) = self.switch_mut(id) else { return };
        let Some((p, actual)) = sw.puertos.iter().find(|(_, f)| f.clave == ficha.clave).map(|(p, f)| (*p, f.clone())) else { return };
        if actual.manual {
            return; // lo que se corrigió a mano no se pisa
        }
        let sin_fecha = |f: &Ficha| Ficha { fecha: String::new(), ..f.clone() };
        if sin_fecha(&actual) != sin_fecha(&ficha) {
            sw.puertos.insert(p, ficha);
            self.guardar_switch(id);
        }
    }

    /// Lo que sale de un puerto no se pierde: vuelve a «Sin asignar» (una lectura en curso vuelve sola). Las fichas
    /// automáticas de uplink no van: son del cable, no de una lectura (mejora 7).
    fn a_la_bandeja(&mut self, ficha: Ficha) {
        self.asignadas.remove(&ficha.clave);
        if !ficha.enlace && !self.en_curso.contains(&ficha.clave) {
            self.bandeja.push(ficha);
        }
    }

    /// Guarda la ficha (por su clave) en el puerto. Si había otra, vuelve a «Sin asignar». Devuelve la anterior.
    pub fn asignar(&mut self, id: &str, p: i32, clave: &str) -> Option<Ficha> {
        let (ficha, viva) = self.fichas().into_iter().find(|(f, _)| f.clave == clave)?;
        if viva {
            self.asignadas.insert(clave.into(), id.into());
        }
        self.vivas.retain(|v| v.clave != clave);
        self.bandeja.retain(|b| b.clave != clave);
        // el mismo equipo identificado dos veces y puesto en otra boca (no se impide: dos cables a un switch es válido)
        let repetida = self.switches.iter().flat_map(|s| s.puertos.iter().map(move |(q, f)| (s, *q, f)))
            .find(|(s, q, f)| !ficha.mac.is_empty() && f.mac.eq_ignore_ascii_case(&ficha.mac) && !(s.id == id && *q == p))
            .map(|(s, q, _)| format!("Ojo: la MAC {} también está en «{}», boca {}. ¿Es el mismo equipo en dos bocas?", ficha.mac, s.nombre, s.numero(q)));
        self.mensajes.extend(repetida);
        let anterior = self.switch_mut(id)?.puertos.insert(p, ficha);
        if let Some(a) = anterior.clone() {
            self.a_la_bandeja(a);
        }
        self.guardar_switch(id);
        self.guardar_bandeja();
        self.elegida = None;
        anterior
    }

    /// Carga o corrige a mano el puerto: solo cambia los campos que vienen en `cambios` (los que se tocaron en el
    /// cuadro), y solo si se tocó nombre, grupo o IP queda «a mano» y la lectura deja de actualizarlo (mejora 3).
    pub fn poner(&mut self, id: &str, p: i32, cambios: &[(&str, String)]) {
        let Some(sw) = self.switch_mut(id) else { return };
        let nueva = !sw.puertos.contains_key(&p);
        let f = sw.puertos.entry(p).or_insert_with(|| Ficha {
            clave: format!("M{}", id_nuevo()), fecha: crate::red::hora_local("%Y-%m-%d %H:%M"), manual: true,
            ..Default::default()
        });
        for (campo, valor) in cambios {
            match *campo {
                "nombre" => f.nombre = valor.clone(),
                "grupo" => f.grupo = valor.clone(),
                "ip" => f.ip = valor.clone(),
                "nota" => f.nota = valor.clone(),
                _ => {}
            }
        }
        if cambios.iter().any(|(c, _)| ["nombre", "grupo", "ip"].contains(c)) {
            f.manual = true;
            f.enlace = false; // ya no es el uplink que puso solo el rack: no se va con el cable
        }
        if nueva && f.grupo.is_empty() {
            f.grupo = "Sin identificar".into();
        }
        self.guardar_switch(id);
    }

    /// Vacía el puerto: lo que tenía vuelve a «Sin asignar» (salvo un uplink automático) y su cable sale del rack (un
    /// puerto libre no tiene nada enchufado; si era un uplink, el otro switch también pierde la marca automática).
    pub fn liberar(&mut self, id: &str, p: i32) -> Option<Ficha> {
        let ficha = self.switch_mut(id)?.puertos.remove(&p);
        if let Some(f) = ficha.clone() {
            self.a_la_bandeja(f);
        }
        let cables: Vec<(String, usize)> = self.racks.iter().filter_map(|r| r.cable_en(id, p).map(|i| (r.nombre.clone(), i))).collect();
        for (rack, i) in cables {
            self.quitar_cable(&rack, i);
        }
        self.guardar_switch(id);
        self.guardar_bandeja();
        ficha
    }

    pub fn descartar_de_bandeja(&mut self, clave: &str) {
        self.bandeja.retain(|f| f.clave != clave);
        self.guardar_bandeja();
    }

    // ---------- switches ----------

    pub fn crear_switch(&mut self, nombre: &str, cobre: u32, sfp: u32, tipo: &str) -> String {
        let sw = Switch::nuevo(nombre.trim(), cobre, sfp, tipo);
        let id = sw.id.clone();
        self.switches.push(sw);
        self.switches.sort_by_key(|s| s.nombre.to_lowercase());
        self.guardar_switch(&id);
        id
    }

    /// Guarda con el nombre nuevo y recién entonces borra el archivo viejo.
    pub fn renombrar_switch(&mut self, id: &str, nombre: &str) {
        let carpeta = self.carpeta_switches.clone();
        let Some(sw) = self.switch_mut(id) else { return };
        let (anterior, viejo) = (sw.nombre.clone(), carpeta.join(archivo(&sw.nombre)));
        sw.nombre = nombre.trim().into();
        match sw.guardar(&carpeta) {
            Ok(()) => {
                if viejo != carpeta.join(archivo(&sw.nombre)) {
                    let _ = std::fs::remove_file(viejo);
                }
                self.errores.remove(&format!("el switch «{anterior}»"));
            }
            Err(e) => {
                sw.nombre = anterior.clone(); // el archivo viejo sigue: el nombre también
                self.mensajes.push(format!("No pude renombrar «{anterior}»: {e}"));
            }
        }
        self.switches.sort_by_key(|s| s.nombre.to_lowercase());
        self.sincronizar_uplinks();
    }

    /// Cambia las cantidades de puertos. Lo que queda afuera vuelve a «Sin asignar»; los cables a puertos que ya no
    /// existen se quitan. La ventana pregunta antes si `sobran` no está vacío.
    pub fn redimensionar(&mut self, id: &str, cobre: u32, sfp: u32) -> bool {
        let Some(sw) = self.switch_mut(id) else { return false };
        if !sw.admite(cobre, sfp) {
            return false;
        }
        for f in sw.redimensionar(cobre, sfp) {
            self.a_la_bandeja(f);
        }
        self.guardar_switch(id);
        self.guardar_bandeja();
        let nombres: Vec<String> = self.racks.iter().map(|r| r.nombre.clone()).collect();
        for n in nombres {
            self.podar(&n);
        }
        self.sincronizar_uplinks();
        true
    }

    /// Lo saca del programa: deja su archivo como respaldo con fecha y, si eso salió bien, lo saca de los racks (con sus
    /// cables) y del plan de red.
    pub fn eliminar_switch(&mut self, id: &str) -> std::io::Result<PathBuf> {
        let sw = self.switch(id).ok_or_else(|| std::io::Error::other("no existe"))?;
        let (nombre, ruta) = (sw.nombre.clone(), self.carpeta_switches.join(archivo(&sw.nombre)));
        let respaldo = respaldar(&ruta)?;
        self.errores.remove(&format!("el switch «{nombre}»"));
        let racks: Vec<String> = self.racks.iter().filter(|r| r.tiene(id)).map(|r| r.nombre.clone()).collect();
        for r in racks {
            self.sacar(&r, id);
        }
        self.switches.retain(|s| s.id != id);
        self.asignadas.retain(|_, s| s != id);
        if self.plan.ips.remove(id).is_some() | self.plan.puertos.remove(id).is_some() {
            self.guardar_plan();
        }
        Ok(respaldo)
    }

    // ---------- racks ----------

    pub fn crear_rack(&mut self, nombre: &str) {
        self.racks.push(Rack::nuevo(nombre.trim()));
        self.racks.sort_by_key(|r| r.nombre.to_lowercase());
        self.guardar_rack(nombre.trim());
    }

    /// Un rack ya armado y cableado, para no empezar de cero.
    pub fn crear_de_plantilla(&mut self, nombre: &str, (_, _, unidades, equipos): &crate::catalogo::Plantilla) {
        let nombre = nombre.trim();
        self.racks.push(Rack { unidades: *unidades, fondo: 1000, ..Rack::nuevo(nombre) });
        self.racks.sort_by_key(|r| r.nombre.to_lowercase());
        for (clave, u) in *equipos {
            if let Some(m) = crate::catalogo::buscar(clave) {
                self.agregar_modelo(nombre, m, Some(*u));
            }
        }
        let cables = self.rack(nombre).map(|r| crate::plano::proponer(r, &self.por_id())).unwrap_or_default();
        self.conectar_varios(nombre, &cables);
        let energia = self.rack(nombre).map(|r| crate::energia::proponer(r, &self.por_id())).unwrap_or_default();
        self.enchufar(nombre, &energia);
    }

    /// Guarda con el nombre nuevo y borra el viejo solo si el nuevo se guardó (mejora 6).
    pub fn renombrar_rack(&mut self, viejo: &str, nuevo: &str) {
        let carpeta = self.carpeta_racks.clone();
        let Some(rack) = self.rack_mut(viejo) else { return };
        rack.nombre = nuevo.trim().into();
        match rack.guardar(&carpeta) {
            Ok(()) => {
                if archivo(viejo) != archivo(nuevo.trim()) {
                    let _ = std::fs::remove_file(carpeta.join(archivo(viejo)));
                }
                self.errores.remove(&format!("el rack «{viejo}»"));
            }
            Err(e) => {
                rack.nombre = viejo.into(); // el archivo viejo sigue: el nombre también
                self.mensajes.push(format!("No pude renombrar el rack «{viejo}»: {e}"));
            }
        }
        self.racks.sort_by_key(|r| r.nombre.to_lowercase());
    }

    /// Deja el archivo del rack como respaldo con fecha, tal cual (con sus cables: mejora 4), y después saca de los
    /// switches los uplinks automáticos que ponían esos cables. Los equipos siguen en «Switch».
    pub fn eliminar_rack(&mut self, nombre: &str) -> std::io::Result<PathBuf> {
        let ruta = self.carpeta_racks.join(archivo(nombre));
        let respaldo = respaldar(&ruta)?;
        self.errores.remove(&format!("el rack «{nombre}»"));
        if let Some(i) = self.racks.iter().position(|r| r.nombre == nombre) {
            let rack = self.racks.remove(i);
            for c in &rack.cables {
                for (id, p) in [(&c.0, c.1), (&c.2, c.3)] {
                    if self.switch_mut(id).is_some_and(|sw| desmarcar_uplink(sw, p)) {
                        self.guardar_switch(id);
                    }
                }
            }
        }
        Ok(respaldo)
    }

    /// Cambia las unidades. No achica por debajo del equipo más bajo: devuelve esa unidad como error.
    pub fn cambiar_unidades(&mut self, rack: &str, unidades: u32) -> Result<(), u32> {
        let Some(r) = self.rack_mut(rack) else { return Ok(()) };
        let ultima = r.equipos.iter().map(|(id, u)| u + r.alto(id) - 1).max().unwrap_or(0);
        if unidades < ultima {
            return Err(ultima);
        }
        r.unidades = unidades.clamp(1, MAX_UNIDADES);
        self.guardar_rack(rack);
        Ok(())
    }

    pub fn cambiar_fondo(&mut self, rack: &str, fondo: u32) {
        if let Some(r) = self.rack_mut(rack) {
            r.fondo = fondo;
            self.guardar_rack(rack);
        }
    }

    /// Pone el equipo adelante, en la primera unidad libre. Devuelve si entró.
    pub fn agregar(&mut self, rack: &str, id: &str) -> bool {
        self.agregar_en(rack, id, None, false)
    }

    /// Pone el equipo en esa unidad y esa cara; si ahí no entra (o no se eligió), en la primera donde entre. Una PDU
    /// vertical va al costado que esté libre. Devuelve si entró.
    pub fn agregar_en(&mut self, rack: &str, id: &str, unidad: Option<u32>, atras: bool) -> bool {
        let (alto, vertical) = self.switch(id).map_or((1, false), |s| (s.alto(), s.vertical()));
        let Some(r) = self.rack_mut(rack) else { return false };
        if vertical {
            let Some(lado) = r.lado_libre() else { return false };
            r.verticales.insert(id.into(), lado);
        } else {
            let Some(u) = unidad.filter(|u| r.entra(*u, alto, atras, None)).or_else(|| r.libre(alto, atras)) else { return false };
            r.equipos.insert(id.into(), u);
            if alto > 1 {
                r.altos.insert(id.into(), alto);
            }
            if atras {
                r.atras.insert(id.into());
            }
        }
        self.guardar_rack(rack);
        true
    }

    /// Lo de «+ Switch» y «+ Patchera»: pone en el rack el que ya existe con ese nombre (y le deja esas bocas), o uno nuevo.
    /// Si algo no se puede no cambia nada, y dice por qué.
    pub fn agregar_o_crear(&mut self, rack: &str, nombre: &str, tipo: &str, cobre: u32, sfp: u32) -> Result<String, String> {
        let existe = self.por_nombre(nombre);
        let alto = existe.map_or(1, |s| s.alto());
        if let Some(s) = existe {
            if s.tipo != tipo || self.en_que_rack(&s.id).is_some() {
                return Err(format!("«{nombre}» ya está en un rack, o es de otro tipo."));
            }
            if !s.sobran(cobre, sfp).is_empty() {
                return Err(format!("«{nombre}» tiene equipos cargados en puertos que quedarían afuera: agregalo con los que tiene y achicalo después."));
            }
        } else if !self.nombre_libre(nombre, false) {
            return Err(format!("El nombre «{nombre}» no sirve para un archivo, se parece a otro, o ya hay un archivo que se llama así."));
        }
        if self.rack(rack).and_then(|r| r.libre(alto, false)).is_none() {
            return Err(if alto > 1 { format!("«{nombre}» ocupa {alto} unidades y no hay {alto} libres seguidas adelante: agrandá el rack con «Unidades» o hacé lugar.") }
                       else { "El rack está lleno: agrandalo con «Unidades».".into() });
        }
        let id = match existe.map(|s| (s.id.clone(), (s.cobre, s.sfp))) {
            Some((id, bocas)) => {
                if bocas != (cobre, sfp) {
                    self.redimensionar(&id, cobre, sfp);
                }
                id
            }
            None => self.crear_switch(nombre, cobre, sfp, tipo),
        };
        self.agregar(rack, &id);
        Ok(id)
    }

    /// Crea un equipo del catálogo, con un nombre según su tipo («SW-01»), y lo pone adelante. None: no hay lugar.
    pub fn agregar_modelo(&mut self, rack: &str, m: &crate::catalogo::Modelo, unidad: Option<u32>) -> Option<String> {
        self.agregar_modelo_en(rack, m, unidad, false)
    }

    pub fn agregar_modelo_en(&mut self, rack: &str, m: &crate::catalogo::Modelo, unidad: Option<u32>, atras: bool) -> Option<String> {
        let r = self.rack(rack)?;
        if m.u == 0 { r.lado_libre()?; } else { r.libre(m.u, atras)?; }
        let nombre = (1..).map(|n| format!("{}-{n:02}", crate::catalogo::sigla(m.tipo))).find(|n| self.nombre_libre(n, false))?;
        let mut sw = Switch::nuevo(&nombre, m.cobre, m.sfp, m.tipo);
        sw.modelo = m.clave();
        let id = sw.id.clone();
        self.switches.push(sw);
        self.switches.sort_by_key(|s| s.nombre.to_lowercase());
        self.guardar_switch(&id);
        self.agregar_en(rack, &id, unidad, atras);
        Some(id)
    }

    /// Lo pasa a la otra cara del rack (o al otro costado, si es una PDU vertical), con sus cables. Falso si no entra.
    pub fn dar_vuelta(&mut self, rack: &str, id: &str) -> bool {
        let Some(r) = self.rack_mut(rack) else { return false };
        if let Some(lado) = r.verticales.get(id).map(|l| -l) {
            // si del otro lado hay una, cambian
            for l in r.verticales.values_mut().filter(|l| **l == lado) {
                *l = -lado;
            }
            r.verticales.insert(id.into(), lado);
        } else {
            let (Some(u), alto, atras) = (r.equipos.get(id).copied(), r.alto(id), !r.atras.contains(id)) else { return false };
            let Some(u) = Some(u).filter(|u| r.entra(*u, alto, atras, None)).or_else(|| r.libre(alto, atras)) else { return false };
            r.equipos.insert(id.into(), u);
            if atras { r.atras.insert(id.into()); } else { r.atras.remove(id); }
        }
        r.por_montar(id);
        self.guardar_rack(rack);
        true
    }

    /// Lleva varios equipos a la vez, cada uno a su unidad. Si alguno no entra no mueve nada.
    pub fn acomodar(&mut self, rack: &str, lugares: &BTreeMap<String, u32>) -> bool {
        let Some(r) = self.rack_mut(rack) else { return false };
        let mut nuevo = r.clone();
        nuevo.equipos.retain(|id, _| !lugares.contains_key(id));
        for (id, u) in lugares.iter().filter(|(id, _)| r.equipos.contains_key(*id)) {
            if !nuevo.entra(*u, nuevo.alto(id), nuevo.atras.contains(id), None) {
                return false;
            }
            nuevo.equipos.insert(id.clone(), *u);
            if r.equipos[id] != *u {
                nuevo.por_montar(id);
            }
        }
        *r = nuevo;
        self.guardar_rack(rack);
        true
    }

    /// Conecta cables de corriente. Se saltea el que use una fuente o una toma ocupada, o que no exista. Devuelve cuántos.
    pub fn enchufar(&mut self, rack: &str, nuevos: &[Enchufe]) -> usize {
        let existe = |t: &Taller, e: &Enchufe| t.switch(&e.0).is_some_and(|s| (1..=s.fuentes()).contains(&e.1))
            && t.switch(&e.2).is_some_and(|s| (1..=s.tomas()).contains(&e.3)) && e.0 != e.2;
        let sirven: Vec<Enchufe> = nuevos.iter().filter(|e| existe(self, e)).cloned().collect();
        let Some(r) = self.rack_mut(rack) else { return 0 };
        let antes = r.energia.len();
        for e in sirven {
            let ocupado = r.energia.iter().any(|x| (&x.0, x.1) == (&e.0, e.1) || (&x.2, x.3) == (&e.2, e.3));
            if !ocupado && r.tiene(&e.0) && r.tiene(&e.2) {
                r.energia.push(e);
            }
        }
        let n = r.energia.len() - antes;
        if n > 0 {
            self.guardar_rack(rack);
        }
        n
    }

    pub fn desenchufar(&mut self, rack: &str, equipo: &str, fuente: u32) {
        let Some(r) = self.rack_mut(rack) else { return };
        r.energia.retain(|e| (e.0.as_str(), e.1) != (equipo, fuente));
        self.guardar_rack(rack);
    }

    /// Tilda (o destilda) un paso del armado.
    pub fn marcar_hecho(&mut self, rack: &str, paso: &str, hecho: bool) {
        let Some(r) = self.rack_mut(rack) else { return };
        if hecho { r.hecho.insert(paso.into()); } else { r.hecho.remove(paso); }
        self.guardar_rack(rack);
    }

    /// Dice qué modelo del catálogo es un equipo ya cargado (vacío: genérico). Sus puertos y lo que tienen no cambian.
    /// Falso si el modelo es más alto y no entra donde está.
    pub fn poner_modelo(&mut self, id: &str, modelo: &str) -> bool {
        let (m, sin_fuentes) = (crate::catalogo::buscar(modelo), self.switch(id).is_some_and(|s| s.es_patchera()));
        let (alto, vertical) = m.map_or((1, false), |m| (m.u.max(1), m.u == 0));
        let (fuentes, tomas) = m.map_or((!sin_fuentes as u32, 0), |m| (m.fuentes, m.tomas));
        if let Some(nombre) = self.en_que_rack(id).map(str::to_string) {
            let Some(r) = self.rack_mut(&nombre) else { return false };
            if vertical != r.verticales.contains_key(id) {
                return false; // parada y acostada no van en el mismo lugar
            }
            if let Some(u) = r.equipos.get(id) {
                if !r.entra(*u, alto, r.atras.contains(id), Some(id)) {
                    return false;
                }
                if alto > 1 { r.altos.insert(id.into(), alto); } else { r.altos.remove(id); }
            }
            r.energia.retain(|e| !(e.0 == id && e.1 > fuentes || e.2 == id && e.3 > tomas));
            self.guardar_rack(&nombre);
        }
        if let Some(sw) = self.switch_mut(id) {
            sw.modelo = modelo.into();
        }
        self.guardar_switch(id);
        true
    }

    /// Lleva el equipo a esa unidad. Si ahí hay otro, cambian de lugar cuando entran los dos; si no, no se mueve nada.
    /// Devuelve el id del otro.
    pub fn mover(&mut self, rack: &str, id: &str, unidad: u32) -> Option<String> {
        let r = self.rack_mut(rack)?;
        let (antes, alto, atras) = (*r.equipos.get(id)?, r.alto(id), r.atras.contains(id));
        let unidad = unidad.clamp(1, (r.unidades + 1).saturating_sub(alto).max(1));
        let mut otros: Vec<String> = (unidad..unidad + alto).filter_map(|u| r.en_cara(u, atras)).filter(|o| *o != id).map(str::to_string).collect();
        otros.dedup();
        if otros.len() > 1 {
            return None;
        }
        let otro = otros.pop();
        r.equipos.insert(id.into(), unidad);
        if let Some(o) = &otro {
            // el otro va donde estaba este, del lado que quedó libre
            let (alto_otro, lugar) = (r.alto(o), r.equipos[o]);
            r.equipos.remove(o);
            let Some(u) = [antes, (antes + alto).saturating_sub(alto_otro)].into_iter().find(|u| r.entra(*u, alto_otro, atras, None)) else {
                r.equipos.insert(o.clone(), lugar);
                r.equipos.insert(id.into(), antes);
                return None;
            };
            r.equipos.insert(o.clone(), u);
            r.por_montar(o);
        }
        if unidad != antes {
            r.por_montar(id);
        }
        self.guardar_rack(rack);
        otro
    }

    /// Lo saca del rack con sus cables. El equipo y lo cargado en sus puertos siguen en «Switch».
    pub fn sacar(&mut self, rack: &str, id: &str) {
        let indices: Vec<usize> = self.rack(rack).map(|r| r.cables.iter().enumerate().filter(|(_, c)| c.de_equipo(id))
            .map(|(i, _)| i).rev().collect()).unwrap_or_default();
        for i in indices {
            self.quitar_cable(rack, i);
        }
        if let Some(r) = self.rack_mut(rack) {
            r.equipos.remove(id);
            r.altos.remove(id);
            r.atras.remove(id);
            r.verticales.remove(id);
            r.energia.retain(|e| !e.de_equipo(id));
            r.por_montar(id);
        }
        self.guardar_rack(rack);
    }

    /// Tiende un cable entre dos puertos sin cable. Entre dos switches, cada puerto libre queda como uplink.
    pub fn conectar(&mut self, rack: &str, a: (&str, i32), b: (&str, i32)) -> Result<(), &'static str> {
        let r = self.rack(rack).ok_or("no existe el rack")?;
        if a == b {
            return Err("es el mismo puerto");
        }
        if r.cable_en(a.0, a.1).is_some() || r.cable_en(b.0, b.1).is_some() {
            return Err("ese puerto ya tiene un cable: quitalo primero");
        }
        self.conectar_varios(rack, &[Cable(a.0.into(), a.1, b.0.into(), b.1)]);
        Ok(())
    }

    /// Tiende varios cables y guarda una sola vez. Se saltea el que toque un puerto que ya tiene cable. Devuelve cuántos.
    pub fn conectar_varios(&mut self, rack: &str, cables: &[Cable]) -> usize {
        let mut tocados = std::collections::BTreeSet::new();
        let mut tendidos = 0;
        for c in cables {
            let Some(r) = self.rack_mut(rack) else { return 0 };
            if r.cable_en(&c.0, c.1).is_some() || r.cable_en(&c.2, c.3).is_some() || (&c.0, c.1) == (&c.2, c.3) {
                continue;
            }
            r.cables.push(c.clone());
            tendidos += 1;
            for ((x, px), y) in [((&c.0, c.1), &c.2), ((&c.2, c.3), &c.0)] {
                let Some(otro) = self.switch(y).cloned() else { continue };
                if let Some(sw) = self.switch_mut(x) {
                    marcar_uplink(sw, px, &otro);
                }
                tocados.insert(x.clone());
            }
        }
        self.sincronizar_uplinks();
        self.guardar_rack(rack);
        for id in tocados {
            self.guardar_switch(&id);
        }
        tendidos
    }

    /// Deja el rack como estaba (deshacer y rehacer): lugares, unidades y cables. Los equipos que ya no existen no
    /// vuelven, y lo cargado en los puertos no se toca, salvo los uplinks que pone solo cada cable.
    pub fn restaurar_rack(&mut self, como: &Rack) {
        let nombre = como.nombre.clone();
        let Some(r) = self.rack(&nombre) else { return };
        let sobran: Vec<usize> = (0..r.cables.len()).rev().filter(|i| !como.cables.contains(&r.cables[*i])).collect();
        for i in sobran {
            self.quitar_cable(&nombre, i);
        }
        let sigue = |id: &&String| self.en_que_rack(id).is_some_and(|r| r == nombre) || (self.switch(id).is_some() && self.en_que_rack(id).is_none());
        let equipos: BTreeMap<String, u32> = como.equipos.iter().filter(|(id, _)| sigue(id)).map(|(id, u)| (id.clone(), *u)).collect();
        let verticales: BTreeMap<String, i8> = como.verticales.iter().filter(|(id, _)| sigue(id)).map(|(id, l)| (id.clone(), *l)).collect();
        let faltan: Vec<Cable> = como.cables.iter().filter(|c| equipos.contains_key(&c.0) && equipos.contains_key(&c.2)).cloned().collect();
        if let Some(r) = self.rack_mut(&nombre) {
            r.altos = como.altos.iter().filter(|(id, _)| equipos.contains_key(*id)).map(|(id, a)| (id.clone(), *a)).collect();
            r.atras = como.atras.iter().filter(|id| equipos.contains_key(*id)).cloned().collect();
            r.energia = como.energia.iter().filter(|e| [&e.0, &e.2].iter().all(|id| equipos.contains_key(*id) || verticales.contains_key(*id))).cloned().collect();
            r.equipos = equipos;
            r.verticales = verticales;
            r.hecho = como.hecho.clone();
            r.unidades = como.unidades;
            r.fondo = como.fondo;
        }
        self.conectar_varios(&nombre, &faltan);
    }

    pub fn quitar_cable(&mut self, rack: &str, indice: usize) {
        let Some(r) = self.rack_mut(rack) else { return };
        if indice >= r.cables.len() {
            return;
        }
        let c = r.cables.remove(indice);
        for (id, p) in [(&c.0, c.1), (&c.2, c.3)] {
            if self.switch_mut(id).is_some_and(|sw| desmarcar_uplink(sw, p)) {
                self.guardar_switch(id);
            }
        }
        self.guardar_rack(rack);
    }

    /// Saca del rack los cables a puertos que ya no existen (un equipo achicado). Mejora 1: los equipos que no se
    /// pudieron leer no se tocan.
    pub fn podar(&mut self, rack: &str) {
        let por_id: HashMap<String, Switch> = self.switches.iter().map(|s| (s.id.clone(), s.clone())).collect();
        let refs: HashMap<String, &Switch> = por_id.iter().map(|(k, v)| (k.clone(), v)).collect();
        let Some(r) = self.rack_mut(rack) else { return };
        let quitados = r.podar(&refs);
        if quitados.is_empty() {
            return;
        }
        for c in &quitados {
            for (id, p) in [(&c.0, c.1), (&c.2, c.3)] {
                if self.switch_mut(id).is_some_and(|sw| desmarcar_uplink(sw, p)) {
                    self.guardar_switch(id);
                }
            }
        }
        self.guardar_rack(rack);
    }

    /// Rehace el texto de las fichas automáticas de uplink desde los cables: «otro switch (su puerto)», con el nombre
    /// y el número de hoy (mejora 7). Guarda solo los switches que cambiaron.
    pub fn sincronizar_uplinks(&mut self) {
        let por_id: HashMap<String, (String, u32)> = self.switches.iter().map(|s| (s.id.clone(), (s.nombre.clone(), s.cobre))).collect();
        let mut cambios: Vec<(String, i32, String)> = Vec::new();
        for r in &self.racks {
            for c in &r.cables {
                for ((id, p), (otro, q)) in [((&c.0, c.1), (&c.2, c.3)), ((&c.2, c.3), (&c.0, c.1))] {
                    let Some((nombre, cobre)) = por_id.get(otro) else { continue };
                    let numero = if q > 0 { q } else { *cobre as i32 - q };
                    cambios.push((id.clone(), p, format!("{nombre} ({numero})")));
                }
            }
        }
        let mut tocados = Vec::new();
        for (id, p, texto) in cambios {
            if let Some(f) = self.switch_mut(&id).and_then(|sw| sw.puertos.get_mut(&p)) {
                if f.enlace && f.nombre != texto {
                    f.nombre = texto;
                    tocados.push(id);
                }
            }
        }
        tocados.dedup();
        for id in tocados {
            self.guardar_switch(&id);
        }
    }
}

fn jsons(carpeta: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(carpeta)
        .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[cfg(test)]
mod pruebas_colores {
    use super::*;

    #[test]
    fn los_colores_del_usuario_se_suman_a_los_de_fabrica() {
        let v = leer_grupos(r##"[{"grupo": "CCTV / cámaras", "color": "#112233"}, {"grupo": " Domótica ", "color": "00FF00"},
                                 {"grupo": "Mal", "color": "verde"}, {"grupo": "", "color": "#000000"}]"##);
        assert_eq!(v.len(), GRUPOS.len() + 1);
        assert_eq!(v.iter().find(|(g, _)| g == "CCTV / cámaras").unwrap().1, 0x112233);
        assert_eq!(v.last().unwrap(), &("Domótica".to_string(), 0x00FF00));
        assert_eq!(leer_grupos("no es json").len(), GRUPOS.len(), "un archivo roto deja los de fábrica");
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!("taller-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        c
    }

    fn lectura(clave: &str, nombre: &str, ip: &str) -> Ficha {
        Ficha { clave: clave.into(), grupo: "Access point".into(), nombre: nombre.into(), tipo: AP.into(), ip: ip.into(),
                ..Default::default() }
    }

    #[test]
    fn lee_los_json_de_la_version_python() {
        let c = carpeta("python");
        std::fs::create_dir_all(c.join("switches")).unwrap();
        std::fs::write(c.join("switches").join("HP.json"), r#"{"nombre": "HP", "tipo": "switch", "id": "165f4057",
            "cobre": 24, "sfp": 4, "puertos": {"-3": {"clave": "E1", "grupo": "Uplink / crítico", "nombre": "HP2 (47)",
            "tipo": "Switch (uplink)", "ip": "", "manual": true, "enlace": true, "extra": 5}}}"#).unwrap();
        std::fs::write(c.join("switches").join("Viejo.json"), r#"{"nombre": "Viejo", "cobre": 8, "sfp": 0, "puertos": {}}"#).unwrap();
        let t = Taller::cargar(&c);
        let hp = t.por_nombre("HP").unwrap();
        assert_eq!((hp.id.as_str(), hp.numero(-3), hp.puertos[&-3].enlace), ("165f4057", 27, true));
        assert_eq!(hp.puertos[&-3].otros["extra"], 5, "los datos desconocidos se conservan");
        let viejo = t.por_nombre("Viejo").unwrap();
        assert_eq!((viejo.id.as_str(), viejo.tipo.as_str()), ("Viejo", SWITCH_T), "los de la 1.4 usan el nombre como id");
        hp.guardar(&c).unwrap();
        let otra = Switch::cargar(&c.join("HP.json")).unwrap();
        assert_eq!(&otra, hp, "guardar y reabrir da lo mismo");
    }

    #[test]
    fn mejora_1_un_archivo_ilegible_no_borra_nada_del_rack() {
        let c = carpeta("ilegible");
        let mut t = Taller::cargar(&c);
        let a = t.crear_switch("HP", 24, 4, SWITCH_T);
        let b = t.crear_switch("HP2", 48, 4, SWITCH_T);
        t.crear_rack("R");
        t.agregar("R", &a);
        t.agregar("R", &b);
        t.conectar("R", (&a, -3), (&b, 47)).unwrap();
        std::fs::write(c.join("switches").join("HP.json"), "{").unwrap(); // a medio escribir
        let mut t = Taller::cargar(&c);
        assert_eq!(t.ilegibles.len(), 1);
        t.podar("R");
        let r = Rack::cargar(&c.join("racks").join("R.json")).unwrap();
        assert_eq!((r.equipos.len(), r.cables.len()), (2, 1), "el rack conserva el equipo y el cable");
        assert!(t.por_nombre("HP2").unwrap().puertos[&47].enlace, "y HP2 su uplink");
    }

    #[test]
    fn lo_danado_no_se_pisa() {
        let c = carpeta("danado");
        let roto = "[{\"clave\": \"1\", \"grupo\": \"Balanzas\", \"color\": \"#112233\"}, {";
        for x in ["switches/SW-01.json", "racks/Central.json", "sin_asignar.json", "colores.json"] {
            std::fs::create_dir_all(c.join(x).parent().unwrap()).unwrap();
            std::fs::write(c.join(x), roto).unwrap();
        }
        let mut t = Taller::cargar(&c);
        assert_eq!(t.ilegibles.len(), 4, "se avisan los cuatro: {:?}", t.ilegibles);
        assert!(!t.nombre_libre("sw-01", false) && !t.nombre_libre("Central", true) && t.nombre_libre("SW-01", true));
        t.crear_rack("R");
        let m = crate::catalogo::buscar("Aruba CX 6200F 24G PoE4").unwrap();
        let a = t.agregar_modelo("R", m, None).unwrap();
        assert_eq!(t.switch(&a).unwrap().nombre, "SW-02", "el nombre automático saltea el dañado");
        t.renombrar_switch(&a, "Otro");
        let lista = crate::plan_red::renombres(&t, "R");
        assert_eq!(lista[0].2, "SW-02", "y el del patrón también");
        crate::plan_red::renombrar(&mut t, vec![(a.clone(), "Otro".into(), "SW-01".into())]);
        assert_eq!((t.switch(&a).unwrap().nombre.as_str(), t.mensajes.len()), ("Otro", 1), "si igual se lo piden, avisa y no toca nada");
        t.terminada(lectura("L1", "AP14", ""));
        assert!(t.error_guardado().unwrap().contains("sin_asignar.json está dañado"));
        t.mensajes.clear();
        t.guardar_grupos(vec![], &[]);
        assert_eq!(t.mensajes.len(), 1);
        for x in ["switches/SW-01.json", "racks/Central.json", "sin_asignar.json", "colores.json"] {
            assert_eq!(std::fs::read_to_string(c.join(x)).unwrap(), roto, "{x} quedó como estaba");
        }
    }

    #[test]
    fn eliminar_es_todo_o_nada_y_limpia_el_plan() {
        use std::os::windows::fs::OpenOptionsExt;
        let c = carpeta("eliminar");
        let mut t = Taller::cargar(&c);
        let (a, b) = (t.crear_switch("A", 24, 4, SWITCH_T), t.crear_switch("B", 24, 4, SWITCH_T));
        t.crear_rack("R");
        t.agregar("R", &a);
        t.agregar("R", &b);
        t.conectar("R", (&a, 1), (&b, 1)).unwrap();
        t.plan.ips.insert(a.clone(), "10.0.10.10".into());
        t.plan.puertos.entry(a.clone()).or_default().insert(1, crate::plan_red::Manual::Troncal);
        // otro programa tiene abierto el archivo: no se puede dejar el respaldo
        let abierto = std::fs::OpenOptions::new().read(true).share_mode(1).open(c.join("switches").join("A.json")).unwrap();
        let antes = t.rack("R").unwrap().clone();
        assert!(t.eliminar_switch(&a).is_err());
        assert_eq!((t.rack("R"), t.plan.ips.len()), (Some(&antes), 1), "sigue en su lugar, con sus cables y su IP");
        drop(abierto);
        t.eliminar_switch(&a).unwrap();
        assert!(!t.rack("R").unwrap().tiene(&a) && t.rack("R").unwrap().cables.is_empty());
        let otra = Taller::cargar(&c);
        assert!(otra.plan.ips.is_empty() && otra.plan.puertos.is_empty(), "su IP queda libre");
        // una PDU vertical no está en `equipos`, pero también tiene que salir
        let pdu = t.agregar_modelo("R", crate::catalogo::buscar("Genérico Vertical 24 tomas 16A").unwrap(), None).unwrap();
        t.eliminar_switch(&pdu).unwrap();
        assert!(!t.rack("R").unwrap().tiene(&pdu));
    }

    #[test]
    fn el_cartel_de_un_guardado_se_va_con_el_nombre_viejo() {
        let c = carpeta("cartel");
        let mut t = Taller::cargar(&c);
        std::fs::create_dir_all(c.join("switches").join("A.tmp")).unwrap(); // así no se puede guardar
        std::fs::create_dir_all(c.join("racks").join("R.tmp")).unwrap();
        let a = t.crear_switch("A", 24, 4, SWITCH_T);
        t.crear_rack("R");
        assert_eq!(t.errores.len(), 2);
        t.renombrar_switch(&a, "B");
        t.renombrar_rack("R", "S");
        assert_eq!(t.error_guardado(), None, "con el nombre nuevo se guardaron bien");
    }

    #[test]
    fn mover_un_equipo_deja_su_paso_sin_hacer() {
        let mut t = Taller::cargar(&carpeta("pasos"));
        let a = t.crear_switch("A", 24, 4, SWITCH_T);
        let b = t.crear_switch("B", 24, 4, SWITCH_T);
        t.crear_rack("R");
        t.agregar("R", &a);
        t.agregar("R", &b);
        let tildar = |t: &mut Taller| for id in [&a, &b] { t.marcar_hecho("R", &format!("equipo:{id}"), true); };
        let quedan = |t: &Taller| [&a, &b].map(|id| t.rack("R").unwrap().hecho.contains(&format!("equipo:{id}")));
        tildar(&mut t);
        t.mover("R", &a, 1);
        assert_eq!(quedan(&t), [true, true], "ya estaba ahí");
        t.mover("R", &a, 5);
        assert_eq!(quedan(&t), [false, true]);
        tildar(&mut t);
        t.mover("R", &a, 2);
        assert_eq!(quedan(&t), [false, false], "cambiaron de lugar entre ellos");
        tildar(&mut t);
        t.acomodar("R", &BTreeMap::from([(a.clone(), 2), (b.clone(), 9)]));
        assert_eq!(quedan(&t), [true, false]);
        t.dar_vuelta("R", &a);
        assert_eq!(quedan(&t), [false, false]);
        tildar(&mut t);
        t.sacar("R", &a);
        assert_eq!(quedan(&t), [false, true]);
    }

    #[test]
    fn agregar_al_rack_entra_o_dice_por_que() {
        let mut t = Taller::cargar(&carpeta("agregar"));
        t.crear_rack("R");
        t.cambiar_unidades("R", 3).unwrap();
        let grande = t.agregar_modelo("R", crate::catalogo::buscar("Genérico Patchera 48 Cat6 2U").unwrap(), None).unwrap();
        t.sacar("R", &grande);
        let nombre = t.switch(&grande).unwrap().nombre.clone();
        let medio = t.agregar_o_crear("R", "Medio", SWITCH_T, 24, 4).unwrap();
        t.mover("R", &medio, 2);
        assert!(t.agregar_o_crear("R", &nombre, PATCHERA, 48, 0).unwrap_err().contains("2 unidades"), "hay dos libres, pero no seguidas");
        t.mover("R", &medio, 1);
        assert_eq!(t.agregar_o_crear("R", &nombre, PATCHERA, 48, 0), Ok(grande));
        assert!(t.agregar_o_crear("R", "Nuevo", SWITCH_T, 24, 4).unwrap_err().contains("lleno"));
        assert!(t.por_nombre("Nuevo").is_none(), "si no entra no se crea");
        assert!(t.agregar_o_crear("R", "Medio", SWITCH_T, 24, 4).unwrap_err().contains("ya está en un rack"));
        t.sacar("R", &medio);
        t.poner(&medio, 20, &[("nombre", "PC".into())]);
        assert!(t.agregar_o_crear("R", "Medio", SWITCH_T, 8, 4).unwrap_err().contains("quedarían afuera"));
        assert_eq!(t.agregar_o_crear("R", "Medio", SWITCH_T, 48, 4), Ok(medio.clone()));
        assert_eq!(t.switch(&medio).unwrap().cobre, 48);
    }

    #[test]
    fn mejora_3_corregir_solo_cambia_lo_que_se_toco() {
        let c = carpeta("poner");
        let mut t = Taller::cargar(&c);
        let sw = t.crear_switch("SW", 24, 4, SWITCH_T);
        t.mostrar(vec![lectura("L1", "", "")]);
        t.asignar(&sw, 5, "L1");
        t.mostrar(vec![lectura("L1", "AP14", "10.0.0.14")]); // llegan el nombre y la IP
        t.poner(&sw, 5, &[("nota", "boca 3".into())]); // en el cuadro solo se escribió la nota
        let f = &t.switch(&sw).unwrap().puertos[&5];
        assert_eq!((f.nombre.as_str(), f.ip.as_str(), f.nota.as_str(), f.manual), ("AP14", "10.0.0.14", "boca 3", false));
        t.terminada(lectura("L1", "AP14", "10.0.0.15"));
        assert_eq!(t.switch(&sw).unwrap().puertos[&5].ip, "10.0.0.15", "sin tocar nombre ni IP se sigue actualizando");
        t.poner(&sw, 5, &[("nombre", "AP-Depósito".into())]);
        assert!(t.switch(&sw).unwrap().puertos[&5].manual);
    }

    #[test]
    fn mejora_4_y_12_respaldos_con_cables_y_sin_pisarse() {
        let c = carpeta("respaldo");
        let mut t = Taller::cargar(&c);
        let a = t.crear_switch("A", 8, 2, SWITCH_T);
        let b = t.crear_switch("B", 8, 2, SWITCH_T);
        for _ in 0..2 {
            t.crear_rack("R");
            t.agregar("R", &a);
            t.agregar("R", &b);
            t.conectar("R", (&a, -1), (&b, -2)).unwrap();
            assert!(t.switch(&a).unwrap().puertos[&-1].enlace);
            let respaldo = t.eliminar_rack("R").unwrap();
            let r = Rack::cargar(&respaldo).unwrap();
            assert_eq!((r.equipos.len(), r.cables.len()), (2, 1), "el respaldo conserva los cables");
            assert!(!t.switch(&a).unwrap().puertos.contains_key(&-1), "el uplink automático se fue");
        }
        let respaldos = std::fs::read_dir(c.join("racks")).unwrap().filter(|e| e.as_ref().unwrap().path().to_string_lossy().ends_with(".borrado")).count();
        assert_eq!(respaldos, 2, "el segundo respaldo no pisa al primero");
        t.eliminar_switch(&a).unwrap();
        t.crear_switch("A", 8, 2, SWITCH_T);
        let id = t.por_nombre("A").unwrap().id.clone();
        t.eliminar_switch(&id).unwrap();
        // solo los respaldos: en esta PC el antivirus a veces deja ver un instante el A.json o A.tmp que se reemplazó
        let de_a = std::fs::read_dir(c.join("switches")).unwrap()
            .filter(|e| { let n = e.as_ref().unwrap().file_name().to_string_lossy().into_owned(); n.starts_with("A.") && n.ends_with(".borrado") })
            .count();
        assert_eq!(de_a, 2);
    }

    #[test]
    fn mejora_5_lecturas_a_sin_asignar_sin_switch_elegido() {
        let c = carpeta("bandeja");
        let mut t = Taller::cargar(&c);
        t.terminada(lectura("L0", "X", ""));
        assert!(t.bandeja.is_empty(), "sin ningún switch no se junta nada");
        t.crear_switch("Creado desde el rack", 24, 4, SWITCH_T);
        t.mostrar(vec![lectura("L1", "AP14", "")]);
        assert_eq!(t.vivas.len(), 1);
        assert_eq!(t.elegida.as_deref(), Some("L1"));
        t.terminada(lectura("L1", "AP14", "10.0.0.14"));
        assert_eq!(t.bandeja.len(), 1);
        let guardada: Vec<Ficha> = serde_json::from_slice(&std::fs::read(c.join("sin_asignar.json")).unwrap()).unwrap();
        assert_eq!(guardada[0].ip, "10.0.0.14");
    }

    #[test]
    fn mejora_7_uplinks_al_dia_y_fuera_de_la_bandeja() {
        let c = carpeta("uplink");
        let mut t = Taller::cargar(&c);
        let a = t.crear_switch("HP", 24, 4, SWITCH_T);
        let b = t.crear_switch("HP2", 48, 4, SWITCH_T);
        t.crear_rack("R");
        t.agregar("R", &a);
        t.agregar("R", &b);
        t.conectar("R", (&a, -3), (&b, -2)).unwrap();
        assert_eq!(t.switch(&a).unwrap().puertos[&-3].nombre, "HP2 (50)");
        t.renombrar_switch(&b, "SW-PISO2");
        t.redimensionar(&b, 24, 4);
        assert_eq!(t.switch(&a).unwrap().puertos[&-3].nombre, "SW-PISO2 (26)");
        assert_eq!(Switch::cargar(&c.join("switches").join("HP.json")).unwrap().puertos[&-3].nombre, "SW-PISO2 (26)");
        assert!(!c.join("switches").join("HP2.json").exists(), "renombrar borra el archivo viejo");
        t.liberar(&a, -3);
        assert!(t.bandeja.is_empty(), "un uplink automático no va a «Sin asignar»");
        assert!(t.rack("R").unwrap().cables.is_empty(), "liberar el puerto saca su cable");
        assert!(!t.switch(&b).unwrap().puertos.contains_key(&-2), "y la marca de uplink del otro switch");
        t.conectar("R", (&a, -4), (&b, -1)).unwrap();
        t.redimensionar(&b, 24, 0);
        assert!(t.rack("R").unwrap().cables.is_empty(), "el cable a un SFP que ya no existe se va");
    }

    #[test]
    fn mejora_6_renombrar_rack() {
        let c = carpeta("rack");
        let mut t = Taller::cargar(&c);
        t.crear_rack("Viejo");
        t.renombrar_rack("Viejo", "Nuevo");
        assert!(c.join("racks").join("Nuevo.json").exists() && !c.join("racks").join("Viejo.json").exists());
        // si el nuevo no se puede guardar, el viejo queda
        std::fs::create_dir_all(c.join("racks").join("Bloqueado.json")).unwrap();
        t.renombrar_rack("Nuevo", "Bloqueado");
        assert!(c.join("racks").join("Nuevo.json").exists(), "el viejo no se borró");
        assert!(t.rack("Nuevo").is_some() && t.mensajes.len() == 1, "conserva el nombre y avisa");
        // un guardado que falla queda a la vista hasta que sale bien (mejora 2)
        std::fs::create_dir_all(c.join("racks").join("Nuevo.tmp")).unwrap();
        t.cambiar_unidades("Nuevo", 20).unwrap();
        assert!(t.error_guardado().is_some() && t.avisar_error);
        std::fs::remove_dir(c.join("racks").join("Nuevo.tmp")).unwrap();
        t.cambiar_unidades("Nuevo", 21).unwrap();
        assert!(t.error_guardado().is_none());
    }

    #[test]
    fn auditoria_9_la_misma_mac_en_dos_bocas_se_avisa() {
        let c = carpeta("mac");
        let mut t = Taller::cargar(&c);
        let sw = t.crear_switch("SW", 24, 4, SWITCH_T);
        let con_mac = |clave: &str| Ficha { mac: "AA:BB:CC:00:11:22".into(), ..lectura(clave, "Cámara", "") };
        t.mostrar(vec![con_mac("L1"), con_mac("L2")]);
        t.asignar(&sw, 5, "L1");
        assert!(t.mensajes.is_empty());
        t.asignar(&sw, 7, "L2");
        assert_eq!(t.mensajes.len(), 1);
        assert!(t.mensajes[0].contains("boca 5"), "{}", t.mensajes[0]);
    }

    #[test]
    fn puertos_y_tamanos() {
        let mut sw = Switch::nuevo("S", 8, 2, SWITCH_T);
        assert_eq!(sw.ids(), vec![1, 2, 3, 4, 5, 6, 7, 8, -1, -2]);
        assert_eq!((sw.numero(-1), sw.lugar(2), sw.columnas()), (9, (0, 1), 4));
        sw.puertos.insert(8, Ficha::default());
        sw.puertos.insert(-1, Ficha::default());
        assert_eq!(sw.sobran(4, 0), vec![8, -1]);
        assert_eq!(sw.redimensionar(48, 2).len(), 0);
        assert_eq!(sw.numero(-1), 49, "el SFP no se corre");
        let p = Switch::nuevo("P", 30, 0, PATCHERA);
        assert_eq!((p.lugar(25), p.columnas(), p.filas()), ((0, 1), 24, 2));
        assert!(p.admite(48, 0) && !p.admite(49, 0) && !p.admite(24, 2));
        assert_eq!(archivo(r#"Rack / "1". "#), "Rack _ _1_.json");
        assert_eq!(texto_sobre(0xFFD966), 0x000000);
        assert_eq!(texto_sobre(0x7030A0), 0xFFFFFF);
    }

    #[test]
    fn precios_y_totales() {
        let p = Precios { cada_uno: BTreeMap::from([("Patchera".to_string(), 1234.5), ("Otro".to_string(), 0.0)]), ..Default::default() };
        let m = |que: &str, n| ("x".to_string(), que.to_string(), n);
        assert_eq!(p.total(&[m("Patchera", 2), m("Otro", 1), m("Nada", 3)]), (2469.0, 2));
        assert_eq!([0.0, 7.25, 1234.5, 1234567.0].map(|x| p.plata(x)), ["USD 0,00", "USD 7,25", "USD 1.234,50", "USD 1.234.567,00"]);
        // un archivo dañado no se pisa
        let c = carpeta("precios");
        std::fs::write(c.join(PRECIOS), "{roto").unwrap();
        let mut t = Taller::cargar(&c);
        assert_eq!(t.ilegibles.len(), 1);
        t.guardar_precios();
        assert!(t.error_guardado().is_some() && std::fs::read_to_string(c.join(PRECIOS)).unwrap() == "{roto");
    }

    #[test]
    fn equipos_de_varias_unidades() {
        let c = carpeta("altos");
        let mut t = Taller::cargar(&c);
        t.crear_rack("R");
        let modelo = |clave: &str| crate::catalogo::buscar(clave).unwrap();
        let srv = t.agregar_modelo("R", modelo("Genérico Servidor 2U"), Some(4)).unwrap();
        let sw = t.agregar_modelo("R", modelo("Aruba CX 6200F 48G PoE4"), None).unwrap();
        let ups = t.agregar_modelo("R", modelo("Genérico UPS 2U"), Some(5)).unwrap();
        assert_eq!((t.switch(&srv).unwrap().nombre.as_str(), t.switch(&sw).unwrap().nombre.as_str()), ("SRV-01", "SW-01"));
        let r = t.rack("R").unwrap();
        assert_eq!((r.equipos[&srv], r.equipos[&sw], r.equipos[&ups]), (4, 1, 2), "la UPS no entraba en la 5: va a la primera libre");
        assert_eq!((r.en_cara(5, false), r.en_cara(6, false), r.libre(2, false), r.libre(8, false)), (Some(srv.as_str()), None, Some(6), None));
        assert_eq!(t.cambiar_unidades("R", 4), Err(5), "el servidor llega hasta la 5");
        assert_eq!(t.mover("R", &srv, 1), None, "arriba hay dos equipos: no se mueve");
        assert_eq!(t.rack("R").unwrap().equipos[&srv], 4);
        assert_eq!(t.mover("R", &ups, 4), Some(srv.clone()), "del mismo alto: cambian de lugar");
        assert_eq!((t.rack("R").unwrap().equipos[&srv], t.rack("R").unwrap().equipos[&ups]), (2, 4));
        assert_eq!(t.mover("R", &sw, 3), Some(srv.clone()), "el servidor sube a la 1 y la 2, que quedaron libres");
        assert_eq!((t.rack("R").unwrap().equipos[&srv], t.rack("R").unwrap().equipos[&sw]), (1, 3));
        t.mover("R", &ups, 40);
        assert_eq!(t.rack("R").unwrap().equipos[&ups], 11, "no se sale por abajo");
        let leido = Rack::cargar(&c.join("racks").join("R.json")).unwrap();
        assert_eq!(&leido, t.rack("R").unwrap());
        t.sacar("R", &ups);
        assert!(!t.rack("R").unwrap().altos.contains_key(&ups));
        assert!(!t.poner_modelo(&srv, "Genérico Servidor 4U"), "abajo está el switch: no entra");
        assert!(t.poner_modelo(&srv, ""));
        assert_eq!(t.rack("R").unwrap().alto(&srv), 1);
    }

    #[test]
    fn deshacer_devuelve_lugares_y_cables() {
        let c = carpeta("deshacer");
        let mut t = Taller::cargar(&c);
        t.crear_rack("R");
        let a = t.crear_switch("A", 24, 4, SWITCH_T);
        let b = t.crear_switch("B", 24, 4, SWITCH_T);
        t.agregar("R", &a);
        t.agregar("R", &b);
        t.conectar("R", (&a, -1), (&b, -1)).unwrap();
        t.poner(&a, 5, &[("nombre", "PC".into())]);
        let antes = t.rack("R").unwrap().clone();
        t.mover("R", &b, 7);
        t.sacar("R", &a);
        assert!(t.rack("R").unwrap().cables.is_empty());
        let despues = t.rack("R").unwrap().clone();
        t.restaurar_rack(&antes);
        assert_eq!(t.rack("R").unwrap(), &antes);
        assert!(t.switch(&b).unwrap().puertos[&-1].enlace, "vuelve el uplink del cable");
        t.restaurar_rack(&despues);
        assert_eq!(t.rack("R").unwrap(), &despues);
        assert!(!t.switch(&b).unwrap().puertos.contains_key(&-1));
        assert_eq!(t.switch(&a).unwrap().puertos[&5].nombre, "PC", "lo cargado no se toca");
        t.eliminar_switch(&a).unwrap();
        t.restaurar_rack(&antes);
        assert_eq!(t.rack("R").unwrap().equipos.len(), 1, "un equipo eliminado no vuelve");
    }
}
