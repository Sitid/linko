//! El plan de red: las VLANs con su subred, la IP de gestión de cada equipo, los nombres por patrón, qué VLAN lleva cada
//! puerto y, con todo eso, un punto de partida para la configuración de cada switch en el idioma de su marca.
//!
//! Nada de esto se manda a ningún equipo: sale un texto para revisar. Lo que ya se leyó de un switch de verdad pesa más
//! que lo que se deduce, y lo elegido a mano, más que las dos cosas.

use crate::modelo::*;
use crate::plano::Nivel;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::net::Ipv4Addr;

type PorId<'a> = HashMap<String, &'a Switch>;

/// Para qué es una VLAN: con esto se sabe cuál le toca a cada puerto.
pub const USOS: [(&str, &str); 8] = [("datos", "Datos"), ("gestion", "Gestión"), ("servidores", "Servidores"), ("camaras", "Cámaras"),
                                     ("voz", "Telefonía"), ("wifi", "Wi-Fi"), ("nativa", "Nativa"), ("otro", "Otra")];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Vlan {
    pub id: u16,
    pub nombre: String,
    pub uso: String,
    /// «10.0.10.0/24», o vacío
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub red: String,
    /// vacío: la primera dirección de la red
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub puerta: String,
}

/// Lo que se eligió a mano para un puerto.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Manual {
    Vlan(u16),
    Troncal,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PlanRed {
    pub sitio: String,
    pub patron: String,
    pub vlans: Vec<Vlan>,
    /// id del equipo -> su IP de gestión
    pub ips: BTreeMap<String, String>,
    /// desde qué dirección de la red se reparten
    pub desde: u32,
    pub puertos: BTreeMap<String, BTreeMap<i32, Manual>>,
    /// en la configuración, apagar los puertos sin nada
    pub apagar_libres: bool,
}

impl Default for PlanRed {
    fn default() -> PlanRed {
        PlanRed { sitio: String::new(), patron: PATRONES[0].into(), vlans: vec![], ips: BTreeMap::new(), desde: 10, puertos: BTreeMap::new(), apagar_libres: false }
    }
}

pub const PATRONES: [&str; 4] = ["{TIPO}-{NN}", "{SITIO}-{TIPO}-{NN}", "{SITIO}-{RACK}-{TIPO}{NN}", "{RACK}-U{U}-{TIPO}"];

/// Una red IPv4: (la dirección de la red, cuántos bits).
fn red(texto: &str) -> Option<(u32, u32)> {
    let (ip, bits) = texto.trim().split_once('/')?;
    let (ip, bits) = (u32::from(ip.trim().parse::<Ipv4Addr>().ok()?), bits.trim().parse::<u32>().ok().filter(|b| (8..=30).contains(b))?);
    Some((ip & mascara(bits), bits))
}

fn mascara(bits: u32) -> u32 {
    u32::MAX << (32 - bits)
}

fn ip(texto: &str) -> Option<u32> {
    texto.trim().parse::<Ipv4Addr>().ok().map(u32::from)
}

fn adentro(red: (u32, u32), x: u32) -> bool {
    x & mascara(red.1) == red.0 && x != red.0 && x != red.0 | !mascara(red.1)
}

impl Vlan {
    /// La puerta de enlace: la escrita o, si falta, la primera dirección.
    pub fn puerta(&self) -> Option<Ipv4Addr> {
        if self.puerta.trim().is_empty() { red(&self.red).map(|r| Ipv4Addr::from(r.0 + 1)) } else { self.puerta.trim().parse().ok() }
    }
}

/// Las IP que aparecen en un texto («10.0.0.5, 10.0.0.6»).
fn ips_de(texto: &str) -> impl Iterator<Item = u32> + '_ {
    texto.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(ip)
}

/// Los que llevan IP de gestión, en el orden en que se reparten.
fn con_ip(sw: &Switch) -> Option<usize> {
    [FIREWALL, SWITCH_T, ALMACENAMIENTO, SERVIDOR_T, GRABADOR, UPS_T].iter().position(|t| *t == sw.tipo)
}

/// Los equipos de los racks que llevan IP: firewalls, switches, almacenamiento, servidores, grabadores y UPS.
pub fn equipos_con_ip(taller: &Taller) -> Vec<&Switch> {
    let mut v: Vec<(usize, &str, u32, &Switch)> = taller.racks.iter().flat_map(|r| r.equipos.iter().map(move |(id, u)| (r, id, u)))
        .filter_map(|(r, id, u)| { let s = taller.switch(id)?; Some((con_ip(s)?, r.nombre.as_str(), *u, s)) }).collect();
    v.sort_by_key(|(t, r, u, _)| (*t, *r, *u));
    v.into_iter().map(|(.., s)| s).collect()
}

impl PlanRed {
    pub fn de_uso(&self, uso: &str) -> Option<&Vlan> {
        self.vlans.iter().find(|v| v.uso == uso)
    }

    /// Un plan común, para no empezar de cero. Las redes son de ejemplo.
    pub fn de_ejemplo() -> Vec<Vlan> {
        [(10, "GESTION", "gestion"), (20, "DATOS", "datos"), (30, "SERVIDORES", "servidores"), (40, "CAMARAS", "camaras"), (50, "VOZ", "voz"),
         (60, "WIFI", "wifi"), (999, "SIN-USO", "nativa")].into_iter().map(|(id, nombre, uso)| Vlan {
            id, nombre: nombre.into(), uso: uso.into(), red: if uso == "nativa" { String::new() } else { format!("10.0.{id}.0/24") }, puerta: String::new() }).collect()
    }

    /// Suma las VLANs que ya se leyeron de los switches y no están en el plan. Devuelve cuántas.
    pub fn tomar_de_los_switches(&mut self, switches: &[Switch]) -> usize {
        let leidas: BTreeMap<u16, &String> = switches.iter().flat_map(|s| s.vlans.iter()).filter(|(id, _)| **id > 1).map(|(id, n)| (*id, n)).collect();
        let mut n = 0;
        for (id, nombre) in leidas {
            if self.vlans.iter().any(|v| v.id == id) {
                continue;
            }
            let bajo = crate::reglas::sin_acentos(&nombre.to_lowercase());
            let uso = [("cam", "camaras"), ("cctv", "camaras"), ("video", "camaras"), ("voz", "voz"), ("voip", "voz"), ("voice", "voz"), ("tel", "voz"),
                       ("wifi", "wifi"), ("wlan", "wifi"), ("inalam", "wifi"), ("serv", "servidores"), ("gesti", "gestion"), ("mgmt", "gestion"), ("admin", "gestion"),
                       ("dato", "datos"), ("data", "datos"), ("user", "datos"), ("usuario", "datos"), ("nativ", "nativa")]
                .into_iter().find(|(clave, uso)| bajo.contains(clave) && self.de_uso(uso).is_none()).map_or("otro", |x| x.1);
            self.vlans.push(Vlan { id, nombre: if nombre.is_empty() { format!("VLAN{id}") } else { nombre.clone() }, uso: uso.into(), ..Default::default() });
            n += 1;
        }
        self.vlans.sort_by_key(|v| v.id);
        n
    }

    /// Le cambia el número, también en los puertos donde se eligió a mano. Falso (y no cambia nada) si ya hay otra con ese.
    pub fn renumerar(&mut self, i: usize, nuevo: u16) -> bool {
        if self.vlans.iter().any(|v| v.id == nuevo) {
            return false;
        }
        let viejo = std::mem::replace(&mut self.vlans[i].id, nuevo);
        self.puertos.values_mut().flat_map(|m| m.values_mut()).filter(|x| **x == Manual::Vlan(viejo)).for_each(|x| *x = Manual::Vlan(nuevo));
        true
    }

    fn vlan_de_gestion(&self) -> Option<&Vlan> {
        self.de_uso("gestion").filter(|v| red(&v.red).is_some())
    }

    /// Le da una IP de gestión a cada equipo que no tiene, salteando la puerta y las que ya se vieron en la red. Las que
    /// hay no cambian. Devuelve cuántas dio, o qué falta.
    pub fn repartir(&mut self, equipos: &[&Switch], vistas: &str) -> Result<usize, String> {
        let v = self.vlan_de_gestion().cloned().ok_or("Falta una VLAN de gestión con su red (por ejemplo 10.0.10.0/24).")?;
        let r = red(&v.red).unwrap();
        let mut usadas: BTreeSet<u32> = ips_de(vistas).chain(self.ips.values().filter_map(|x| ip(x))).chain(v.puerta().map(u32::from)).collect();
        let mut n = 0;
        for s in equipos {
            if self.ips.get(&s.id).is_some_and(|x| !x.trim().is_empty()) {
                continue;
            }
            let Some(x) = (r.0 + self.desde.max(1)..r.0 | !mascara(r.1)).find(|x| !usadas.contains(x)) else {
                return Err(format!("Se acabaron las direcciones de {}: quedaron equipos sin IP.", v.red));
            };
            usadas.insert(x);
            self.ips.insert(s.id.clone(), Ipv4Addr::from(x).to_string());
            n += 1;
        }
        Ok(n)
    }

    /// Lo que está mal en el plan.
    pub fn controles(&self, por_id: &PorId) -> Vec<(Nivel, String)> {
        let mut v = Vec::new();
        for (i, a) in self.vlans.iter().enumerate() {
            if !(1..=4094).contains(&a.id) {
                v.push((Nivel::Error, format!("La VLAN {} no existe: van de la 1 a la 4094", a.id)));
            }
            let suya = red(&a.red);
            if !a.red.trim().is_empty() && suya.is_none() {
                v.push((Nivel::Error, format!("VLAN {}: «{}» no es una red (ejemplo: 10.0.10.0/24)", a.id, a.red)));
            }
            if let Some(r) = suya.filter(|_| !a.puerta.trim().is_empty()) {
                if !ip(&a.puerta).is_some_and(|p| adentro(r, p)) {
                    v.push((Nivel::Error, format!("VLAN {}: la puerta {} no está en {}", a.id, a.puerta, a.red)));
                }
            }
            for b in &self.vlans[..i] {
                if a.id == b.id {
                    v.push((Nivel::Error, format!("La VLAN {} está dos veces", a.id)));
                }
                if let Some((x, y)) = suya.zip(red(&b.red)) {
                    let m = mascara(x.1.min(y.1));
                    if x.0 & m == y.0 & m {
                        v.push((Nivel::Error, format!("Las redes de las VLAN {} y {} se pisan", b.id, a.id)));
                    }
                }
            }
        }
        let mut dueno: BTreeMap<u32, &str> = BTreeMap::new();
        let gestion = self.vlan_de_gestion();
        for (id, texto) in self.ips.iter().filter(|(_, t)| !t.trim().is_empty()) {
            let Some(s) = por_id.get(id) else { continue };
            let Some(x) = ip(texto) else { v.push((Nivel::Error, format!("{}: «{texto}» no es una IP", s.nombre))); continue };
            if let Some(g) = gestion {
                if !adentro(red(&g.red).unwrap(), x) {
                    v.push((Nivel::Aviso, format!("{}: {texto} no es de la red de gestión ({})", s.nombre, g.red)));
                } else if g.puerta().map(u32::from) == Some(x) {
                    v.push((Nivel::Error, format!("{}: {texto} es la puerta de enlace", s.nombre)));
                }
            }
            if let Some(otro) = dueno.insert(x, &s.nombre) {
                v.push((Nivel::Error, format!("{otro} y {} tienen la misma IP: {texto}", s.nombre)));
            }
        }
        v.sort_by_key(|(n, _)| *n);
        v
    }

    /// Qué VLAN lleva un puerto y por qué: elegido a mano, leído del switch, o deducido de lo que tiene enchufado.
    pub fn puerto(&self, rack: &Rack, por_id: &PorId, sw: &Switch, p: i32) -> (ConfigPuerto, &'static str) {
        let ficha = sw.puertos.get(&p);
        let punta = rack.otra_punta(&sw.id, p).and_then(|(id, q)| por_id.get(&id).map(|o| (*o, q)));
        let descripcion = match (&ficha, &punta) {
            (_, Some((o, q))) if !o.es_patchera() => format!("{} {}", o.nombre, o.numero(*q)),
            (Some(f), _) => etiqueta(f),
            (None, Some((o, q))) => o.puertos.get(q).map_or(format!("{} {}", o.nombre, o.numero(*q)), etiqueta),
            _ => String::new(),
        };
        let libre = descripcion.is_empty();
        let c = |modo: &str, vlan: Option<u16>, etiquetadas: Vec<u16>| ConfigPuerto {
            modo: modo.into(), vlan, etiquetadas: etiquetadas.iter().map(u16::to_string).collect::<Vec<_>>().join(","), descripcion: limpio(&descripcion),
            apagado: libre && self.apagar_libres, ..Default::default() };
        let id = |uso: &str| self.de_uso(uso).map(|v| v.id);
        let nativa = id("nativa").or(id("gestion"));
        let troncal = || c("troncal", nativa, self.vlans.iter().map(|v| v.id).filter(|v| Some(*v) != nativa).collect());
        match self.puertos.get(&sw.id).and_then(|m| m.get(&p)) {
            Some(Manual::Troncal) => return (troncal(), "a mano"),
            Some(Manual::Vlan(v)) if self.vlans.iter().any(|x| x.id == *v) => return (c("acceso", Some(*v), vec![]), "a mano"),
            _ => {} // o la que se eligió ya no está en el plan
        }
        if let Some(leido) = sw.config.get(&p).filter(|l| l.vlan.is_some() || !l.etiquetadas.is_empty() || l.modo == "troncal") {
            let texto = if leido.descripcion.is_empty() { &descripcion } else { &leido.descripcion };
            let mut c = ConfigPuerto { descripcion: limpio(texto), interfaz: String::new(), ..leido.clone() };
            if c.modo == "troncal" && c.etiquetadas.is_empty() {
                // sin lista lleva todas; en Comware y Huawei, solo la 1
                c.etiquetadas = if matches!(idioma(sw), Idioma::Comware | Idioma::Vrp) { "1" } else { "todas" }.into();
            }
            return (c, "leído");
        }
        let grupo = ficha.map(|f| f.grupo.as_str()).or(punta.as_ref().and_then(|(o, q)| o.puertos.get(q)).map(|f| f.grupo.as_str())).unwrap_or("");
        if grupo == UPLINK || ficha.is_some_and(|f| f.enlace) || punta.as_ref().is_some_and(|(o, _)| o.es_red()) {
            return (troncal(), "deducido");
        }
        let uso = match (grupo, punta.as_ref().map(|(o, _)| o.tipo.as_str())) {
            // un access point: la gestión sin etiqueta y el Wi-Fi etiquetado
            ("Access point", _) => match (id("gestion"), id("wifi")) {
                (Some(g), Some(w)) => return (c("troncal", Some(g), vec![w]), "deducido"),
                _ => "wifi",
            },
            ("CCTV / cámaras", _) | (_, Some(GRABADOR)) => "camaras",
            ("Servidores / almacenamiento", _) | (_, Some(SERVIDOR_T | ALMACENAMIENTO)) => "servidores",
            ("Telefonía", _) => "voz",
            ("Energía", _) | (_, Some(UPS_T)) => "gestion",
            _ => "datos",
        };
        (c("acceso", id(uso).or(id("datos")), vec![]), if libre { "libre" } else { "deducido" })
    }
}

/// Solo lo que cualquier switch acepta en un nombre: letras sin acento, números y pocos signos. También evita que un
/// nombre que vino de la red meta un renglón propio en la configuración.
fn limpio(texto: &str) -> String {
    let t: String = crate::reglas::sin_tildes(texto).chars().map(|c| if c.is_ascii_alphanumeric() || " ._-/:()+".contains(c) { c } else { ' ' }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect()
}

/// Un nombre de equipo o de VLAN: sin espacios.
fn nombre_corto(texto: &str) -> String {
    limpio(texto).replace([' ', '/', ':', '(', ')', '+'], "-").trim_matches('-').chars().take(32).collect()
}

// ---------- nombres ----------

/// Cómo quedarían los equipos de un rack con el patrón: (id, nombre de ahora, el nuevo), solo los que cambian. Se numeran
/// de arriba hacia abajo por tipo, salteando los nombres que ya usan los equipos de afuera.
pub fn renombres(taller: &Taller, rack: &str) -> Vec<(String, String, String)> {
    let Some(r) = taller.rack(rack) else { return vec![] };
    let mut suyos: Vec<(u32, &Switch)> = r.ids().filter_map(|id| Some((r.equipos.get(id).copied().unwrap_or(0), taller.switch(id)?)))
        .filter(|(_, s)| ![ORGANIZADOR, BANDEJA, CIEGA].contains(&s.tipo.as_str())).collect();
    suyos.sort_by_key(|(u, s)| (*u, r.verticales.get(&s.id).copied(), s.nombre.clone()));
    let clave = |n: &str| archivo(n).to_lowercase();
    // sirve uno que no usa nadie, o el de otro de estos, que también cambia
    let sirve = |n: &str| taller.nombre_libre(n, false) || suyos.iter().any(|(_, s)| clave(&s.nombre) == clave(n));
    let mut usados: BTreeSet<String> = BTreeSet::new();
    let mut v = Vec::new();
    for (u, s) in &suyos {
        let armar = |n: u32| {
            let t = taller.plan.patron.replace("{SITIO}", &nombre_corto(&taller.plan.sitio)).replace("{RACK}", &nombre_corto(rack))
                .replace("{TIPO}", crate::catalogo::sigla(&s.tipo)).replace("{NN}", &format!("{n:02}")).replace("{N}", &n.to_string())
                .replace("{U}", &format!("{u:02}")).replace("{MARCA}", &nombre_corto(s.del_catalogo().map_or("", |m| m.marca)));
            t.trim_matches(['-', ' ', '_', '.']).to_string()
        };
        // un patrón sin número repite: se le agrega
        let nuevo = (1..500).map(|n| if n > 1 && armar(1) == armar(2) { format!("{}-{n}", armar(1)) } else { armar(n) })
            .find(|n| !usados.contains(&clave(n)) && sirve(n));
        let Some(nuevo) = nuevo else { continue };
        usados.insert(clave(&nuevo));
        if clave(&nuevo) != clave(&s.nombre) {
            v.push((s.id.clone(), s.nombre.clone(), nuevo));
        }
    }
    v
}

/// Les cambia el nombre. Uno que va a un nombre todavía ocupado espera a que se libere; si se esperan entre dos, uno pasa
/// por un nombre provisorio: así ningún archivo pisa a otro.
pub fn renombrar(taller: &mut Taller, lista: Vec<(String, String, String)>) {
    let mut faltan = lista;
    while !faltan.is_empty() {
        if let Some(i) = faltan.iter().position(|(.., nuevo)| taller.nombre_libre(nuevo, false)) {
            let (id, _, nuevo) = faltan.remove(i);
            taller.renombrar_switch(&id, &nuevo);
            continue;
        }
        let (id, viejo, nuevo) = faltan[0].clone();
        let lo_tiene = |id: &String| taller.switch(id).is_some_and(|s| archivo(&s.nombre).to_lowercase() == archivo(&nuevo).to_lowercase());
        if !faltan[1..].iter().any(|(otro, ..)| lo_tiene(otro)) {
            // no lo va a liberar ninguno de estos
            taller.mensajes.push(format!("No pude renombrar «{viejo}»: «{nuevo}» ya está usado."));
            faltan.remove(0);
            continue;
        }
        let Some(provisorio) = (1..100).map(|n| format!("{viejo} (cambiando {n})")).find(|n| taller.nombre_libre(n, false)) else { return };
        let antes = taller.switch(&id).map(|s| s.nombre.clone());
        taller.renombrar_switch(&id, &provisorio);
        if taller.switch(&id).map(|s| s.nombre.clone()) == antes {
            return; // no se pudo guardar: ya quedó avisado, y no se da vueltas
        }
    }
}

// ---------- configuraciones ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Idioma {
    ArubaCx,
    ProCurve,
    Cisco,
    Comware,
    Vrp,
    Ruckus,
    Junos,
    RouterOs,
    FortiOs,
    Planilla,
}

pub const IDIOMAS: [(Idioma, &str); 10] = [
    (Idioma::ArubaCx, "Aruba CX"), (Idioma::ProCurve, "Aruba / HP (ProCurve)"), (Idioma::Cisco, "Cisco IOS"), (Idioma::Comware, "HPE Comware"),
    (Idioma::Vrp, "Huawei"), (Idioma::Ruckus, "Ruckus ICX"), (Idioma::Junos, "Juniper"), (Idioma::RouterOs, "MikroTik"), (Idioma::FortiOs, "FortiGate"),
    (Idioma::Planilla, "Planilla (CSV)"),
];

/// El idioma del modelo. Los que se configuran por la web (y los que no se reconocen) llevan planilla.
pub fn idioma(sw: &Switch) -> Idioma {
    let Some(m) = sw.del_catalogo() else { return Idioma::Planilla };
    let empieza = |x: &[&str]| x.iter().any(|x| m.nombre.starts_with(x));
    match (m.marca, m.tipo) {
        ("Aruba", _) if empieza(&["CX"]) => Idioma::ArubaCx,
        ("Aruba", _) if empieza(&["25", "29", "38"]) => Idioma::ProCurve,
        ("HPE", SWITCH_T) if empieza(&["51", "55", "57", "59", "FlexFabric", "OfficeConnect 1950"]) => Idioma::Comware,
        ("Cisco", SWITCH_T) if empieza(&["Catalyst", "Nexus", "IE"]) && !empieza(&["Catalyst 1200", "Catalyst 1300"]) => Idioma::Cisco,
        ("Huawei", SWITCH_T) => Idioma::Vrp,
        ("Ruckus", _) => Idioma::Ruckus,
        ("Juniper", SWITCH_T) => Idioma::Junos,
        ("MikroTik", SWITCH_T) => Idioma::RouterOs,
        ("Fortinet", FIREWALL) if empieza(&["FortiGate"]) => Idioma::FortiOs,
        _ => Idioma::Planilla,
    }
}

/// El nombre de la interfaz: el que se leyó del switch o, si no se leyó, el que le toca por su lugar.
fn interfaz(sw: &Switch, idioma: Idioma, p: i32) -> String {
    if let Some(i) = sw.config.get(&p).map(|c| c.interfaz.trim()).filter(|i| !i.is_empty()) {
        return i.to_string();
    }
    let (n, sfp, i) = (sw.numero(p), p < 0, p.abs());
    let nombre = sw.del_catalogo().map_or("", |m| m.nombre);
    match idioma {
        Idioma::ArubaCx => format!("1/1/{n}"),
        Idioma::ProCurve | Idioma::Planilla | Idioma::FortiOs => n.to_string(),
        Idioma::Cisco if nombre.starts_with("Nexus") => format!("Ethernet1/{n}"),
        Idioma::Cisco if sfp && ["9200", "9300", "3650", "3850", "3750X", "3560X"].iter().any(|x| nombre.contains(x)) => format!("GigabitEthernet1/1/{i}"),
        Idioma::Cisco => format!("GigabitEthernet1/0/{n}"),
        Idioma::Comware if sfp && nombre.contains("SFP+") => format!("Ten-GigabitEthernet1/0/{n}"),
        Idioma::Comware => format!("GigabitEthernet1/0/{n}"),
        Idioma::Vrp if sfp => format!("XGigabitEthernet0/0/{i}"),
        Idioma::Vrp => format!("GigabitEthernet0/0/{n}"),
        Idioma::Ruckus if sfp && nombre.contains("7150") => format!("1/3/{i}"),
        Idioma::Ruckus if sfp => format!("1/2/{i}"),
        Idioma::Ruckus => format!("1/1/{n}"),
        Idioma::Junos if sfp => format!("xe-0/1/{}", i - 1),
        Idioma::Junos => format!("ge-0/0/{}", n - 1),
        Idioma::RouterOs if sfp => format!("sfp-sfpplus{i}"),
        Idioma::RouterOs => format!("ether{n}"),
    }
}

/// «1,10,40-45» → los números.
fn numeros(lista: &str, todas: &[u16]) -> Vec<u16> {
    if lista == "todas" {
        return todas.to_vec();
    }
    lista.split(',').filter_map(|x| {
        let (a, b) = x.split_once('-').unwrap_or((x, x));
        Some((a.trim().parse::<u16>().ok()?, b.trim().parse::<u16>().ok()?))
    }).flat_map(|(a, b)| a..=b.min(4094)).collect()
}

fn lista(v: &[u16], separador: &str) -> String {
    v.iter().map(u16::to_string).collect::<Vec<_>>().join(separador)
}

fn campo_csv(texto: &str) -> String {
    // un texto que empieza así Excel lo toma como fórmula
    let t = if texto.starts_with(['=', '+', '-', '@']) { format!("'{texto}") } else { texto.to_string() };
    if t.contains([';', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t }
}

/// La configuración de arranque de un equipo en ese idioma.
pub fn generar(plan: &PlanRed, rack: &Rack, por_id: &PorId, sw: &Switch, idioma: Idioma) -> String {
    let nombre = nombre_corto(&sw.nombre);
    // las del plan y, si el switch ya tenía otras, esas también: sus puertos las nombran
    let mut vlans: BTreeMap<u16, (String, Option<&Vlan>)> = sw.vlans.iter().filter(|(id, _)| **id > 1).map(|(id, n)| (*id, (nombre_corto(n), None))).collect();
    vlans.extend(plan.vlans.iter().map(|v| (v.id, (nombre_corto(&v.nombre), Some(v)))));
    for (id, (n, _)) in &mut vlans {
        if n.is_empty() {
            *n = format!("VLAN{id}");
        }
    }
    let todas: Vec<u16> = vlans.keys().copied().collect();
    let puertos: Vec<(String, ConfigPuerto, Vec<u16>, i32)> = sw.ids().into_iter().map(|p| {
        let c = plan.puerto(rack, por_id, sw, p).0;
        let etiquetadas = numeros(&c.etiquetadas, &todas).into_iter().filter(|v| Some(*v) != c.vlan).collect();
        (interfaz(sw, idioma, p), c, etiquetadas, p)
    }).collect();
    // IP de gestión: (VLAN, IP, bits, máscara, puerta)
    let gestion = plan.vlan_de_gestion().zip(plan.ips.get(&sw.id).and_then(|x| ip(x))).map(|(v, x)| {
        let bits = red(&v.red).unwrap().1;
        (v.id, Ipv4Addr::from(x), bits, Ipv4Addr::from(mascara(bits)), v.puerta())
    });
    let troncal = |c: &ConfigPuerto, etiquetadas: &[u16]| c.modo == "troncal" || !etiquetadas.is_empty();
    // en un troncal la que va sin etiqueta también tiene que estar permitida
    let permitidas = |c: &ConfigPuerto, etiquetadas: &[u16]| etiquetadas.iter().copied().chain(c.vlan).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let mut t = String::new();
    let signo = match idioma { Idioma::ProCurve => ";", Idioma::ArubaCx | Idioma::Cisco | Idioma::Ruckus => "!", _ => "#" };
    if idioma != Idioma::Planilla {
        let _ = writeln!(t, "{signo} {nombre}: punto de partida hecho por Linko. Revisa cada linea antes de cargarla.\n{signo} Los nombres de las interfaces salen de una \
                             regla por modelo y no hay ninguna clave: agregalas a mano.");
    }
    macro_rules! l { ($($x:tt)*) => { let _ = writeln!(t, $($x)*); } }
    match idioma {
        Idioma::ArubaCx => {
            l!("hostname {nombre}");
            for (id, (n, _)) in &vlans { l!("vlan {id}\n    name {n}"); }
            if let Some((v, x, bits, _, puerta)) = gestion {
                l!("interface vlan {v}\n    ip address {x}/{bits}");
                if let Some(g) = puerta { l!("ip route 0.0.0.0/0 {g}"); }
            }
            for (i, c, etiquetadas, _) in &puertos {
                l!("interface {i}\n    {}shutdown\n    no routing", if c.apagado { "" } else { "no " });
                if !c.descripcion.is_empty() { l!("    description {}", c.descripcion); }
                if troncal(c, etiquetadas) {
                    if let Some(v) = c.vlan { l!("    vlan trunk native {v}"); }
                    let permitidas = permitidas(c, etiquetadas);
                    if !permitidas.is_empty() { l!("    vlan trunk allowed {}", lista(&permitidas, ",")); }
                } else if let Some(v) = c.vlan {
                    l!("    vlan access {v}");
                }
            }
        }
        Idioma::Cisco => {
            l!("hostname {nombre}\n!");
            for (id, (n, _)) in &vlans { l!("vlan {id}\n name {n}\n!"); }
            for (i, c, etiquetadas, _) in &puertos {
                l!("interface {i}");
                if !c.descripcion.is_empty() { l!(" description {}", c.descripcion); }
                if troncal(c, etiquetadas) {
                    l!(" switchport mode trunk");
                    if let Some(v) = c.vlan { l!(" switchport trunk native vlan {v}"); }
                    let permitidas = permitidas(c, etiquetadas);
                    if !permitidas.is_empty() { l!(" switchport trunk allowed vlan {}", lista(&permitidas, ",")); }
                } else {
                    l!(" switchport mode access");
                    if let Some(v) = c.vlan { l!(" switchport access vlan {v}"); }
                    if let Some(v) = c.voz { l!(" switchport voice vlan {v}"); }
                    l!(" spanning-tree portfast");
                }
                l!(" {}shutdown\n!", if c.apagado { "" } else { "no " });
            }
            if let Some((v, x, _, m, puerta)) = gestion {
                l!("interface Vlan{v}\n ip address {x} {m}\n no shutdown\n!");
                if let Some(g) = puerta { l!("ip default-gateway {g}"); }
            }
        }
        Idioma::Comware | Idioma::Vrp => {
            let vrp = idioma == Idioma::Vrp;
            l!("sysname {nombre}\n#");
            for (id, (n, _)) in &vlans { l!("vlan {id}\n {} {n}\n#", if vrp { "description" } else { "name" }); }
            for (i, c, etiquetadas, _) in &puertos {
                l!("interface {i}");
                if !c.descripcion.is_empty() { l!(" description {}", c.descripcion); }
                if troncal(c, etiquetadas) {
                    let permitir = if vrp { "allow-pass" } else { "permit" };
                    let permitidas = permitidas(c, etiquetadas);
                    l!(" port link-type trunk");
                    if !permitidas.contains(&1) { l!(" undo port trunk {permitir} vlan 1"); }
                    if !permitidas.is_empty() { l!(" port trunk {permitir} vlan {}", lista(&permitidas, " ")); }
                    if let Some(v) = c.vlan { l!(" port trunk pvid vlan {v}"); }
                } else {
                    l!(" port link-type access");
                    if let Some(v) = c.vlan { l!(" port {} vlan {v}", if vrp { "default" } else { "access" }); }
                }
                if c.apagado { l!(" shutdown"); }
                l!("#");
            }
            if let Some((v, x, _, m, puerta)) = gestion {
                l!("interface {}{v}\n ip address {x} {m}\n#", if vrp { "Vlanif" } else { "Vlan-interface" });
                if let Some(g) = puerta { l!("ip route-static 0.0.0.0 0.0.0.0 {g}"); }
            }
        }
        Idioma::ProCurve | Idioma::Ruckus => {
            // estos dicen los puertos dentro de cada VLAN
            let ruckus = idioma == Idioma::Ruckus;
            l!("hostname {}", if ruckus { nombre.clone() } else { format!("\"{nombre}\"") });
            for (id, (n, _)) in &vlans {
                if ruckus { l!("vlan {id} name {n} by port"); } else { l!("vlan {id}\n   name \"{n}\""); }
                for (que, suyos) in [("tagged", puertos.iter().filter(|x| x.2.contains(id)).map(|x| x.0.as_str()).collect::<Vec<_>>()),
                                     ("untagged", puertos.iter().filter(|x| x.1.vlan == Some(*id)).map(|x| x.0.as_str()).collect())] {
                    if !suyos.is_empty() {
                        if ruckus { l!(" {que} {}", suyos.iter().map(|i| format!("ethe {}", i.trim_start_matches("ethernet "))).collect::<Vec<_>>().join(" ")); }
                        else { l!("   {que} {}", suyos.join(",")); }
                    }
                }
                if let Some((_, x, _, m, _)) = gestion.filter(|g| g.0 == *id && !ruckus) { l!("   ip address {x} {m}"); }
                l!("{}", if ruckus { "!" } else { "   exit" });
            }
            if let Some((_, x, _, m, puerta)) = gestion {
                if ruckus { l!("ip address {x} {m}"); }
                if let Some(g) = puerta { l!("ip default-gateway {g}"); }
            }
            for (i, c, ..) in puertos.iter().filter(|x| !x.1.descripcion.is_empty() || x.1.apagado) {
                l!("interface {}{i}", if ruckus && !i.starts_with("ethernet") { "ethernet " } else { "" });
                if !c.descripcion.is_empty() { if ruckus { l!(" port-name {}", c.descripcion); } else { l!("   name \"{}\"", c.descripcion); } }
                if c.apagado { l!("{}disable", if ruckus { " " } else { "   " }); }
                l!("{}", if ruckus { "!" } else { "   exit" });
            }
        }
        Idioma::Junos => {
            l!("set system host-name {nombre}");
            for (id, (n, _)) in &vlans { l!("set vlans {n} vlan-id {id}"); }
            let de = |id: &u16| vlans.get(id).map_or(id.to_string(), |v| v.0.clone());
            for (i, c, etiquetadas, _) in &puertos {
                if !c.descripcion.is_empty() { l!("set interfaces {i} description \"{}\"", c.descripcion); }
                if c.apagado { l!("set interfaces {i} disable"); }
                let modo = if troncal(c, etiquetadas) { "trunk" } else { "access" };
                l!("set interfaces {i} unit 0 family ethernet-switching interface-mode {modo}");
                if troncal(c, etiquetadas) {
                    if let Some(v) = c.vlan { l!("set interfaces {i} native-vlan-id {v}"); }
                }
                for v in c.vlan.iter().chain(etiquetadas) { l!("set interfaces {i} unit 0 family ethernet-switching vlan members {}", de(v)); }
            }
            if let Some((v, x, bits, _, puerta)) = gestion {
                l!("set interfaces irb unit {v} family inet address {x}/{bits}\nset vlans {} l3-interface irb.{v}", de(&v));
                if let Some(g) = puerta { l!("set routing-options static route 0.0.0.0/0 next-hop {g}"); }
            }
        }
        Idioma::RouterOs => {
            l!("/system identity set name=\"{nombre}\"\n/interface bridge add name=bridge1 vlan-filtering=no");
            for (i, c, ..) in &puertos {
                l!("/interface bridge port add bridge=bridge1 interface={i}{}", c.vlan.map_or(String::new(), |v| format!(" pvid={v}")));
                if !c.descripcion.is_empty() || c.apagado {
                    l!("/interface set {i} comment=\"{}\"{}", c.descripcion, if c.apagado { " disabled=yes" } else { "" });
                }
            }
            for id in vlans.keys() {
                let de = |f: &dyn Fn(&(String, ConfigPuerto, Vec<u16>, i32)) -> bool| puertos.iter().filter(|x| f(x)).map(|x| x.0.clone()).collect::<Vec<_>>();
                let mut con = de(&|x| x.2.contains(id));
                if gestion.is_some_and(|g| g.0 == *id) { con.insert(0, "bridge1".into()); }
                l!("/interface bridge vlan add bridge=bridge1 vlan-ids={id} tagged={} untagged={}", con.join(","), de(&|x| x.1.vlan == Some(*id)).join(","));
            }
            if let Some((v, x, bits, _, puerta)) = gestion {
                l!("/interface vlan add interface=bridge1 name=vlan{v} vlan-id={v}\n/ip address add address={x}/{bits} interface=vlan{v}");
                if let Some(g) = puerta { l!("/ip route add gateway={g}"); }
            }
            l!("# Al final, y con acceso por consola: esto activa las VLANs y puede dejarte afuera\n/interface bridge set bridge1 vlan-filtering=yes");
        }
        Idioma::FortiOs => {
            l!("config system global\n    set hostname \"{nombre}\"\nend\nconfig system interface");
            for (id, (n, v)) in &vlans {
                // el nombre de una interfaz de FortiGate tiene hasta 15 letras
                let corto: String = n.chars().take(15).collect();
                let Some((g, bits)) = v.and_then(|v| v.puerta().zip(red(&v.red))).map(|(g, r)| (g, r.1)) else { continue };
                l!("    edit \"{corto}\"\n        set vdom \"root\"\n        set interface \"<<puerto hacia el switch>>\"\n        set vlanid {id}\n        \
                    set ip {g} {}\n        set allowaccess ping\n    next", Ipv4Addr::from(mascara(bits)));
            }
            l!("end\n# Las politicas entre VLANs y la salida a Internet no van aca: sin ellas el equipo no deja pasar nada.");
        }
        Idioma::Planilla => {
            l!("Equipo;Puerto;Modo;VLAN sin etiqueta;VLANs etiquetadas;Descripción;Apagado");
            for (i, c, etiquetadas, _) in &puertos {
                l!("{};{};{};{};{};{};{}", campo_csv(&sw.nombre), campo_csv(i), c.modo, c.vlan.map_or(String::new(), |v| v.to_string()), lista(etiquetadas, ","),
                   campo_csv(&c.descripcion), if c.apagado { "sí" } else { "no" });
            }
        }
    }
    t
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn taller(nombre: &str) -> Taller {
        let c = std::env::temp_dir().join(format!("plan-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let mut t = Taller::cargar(&c);
        t.crear_rack("R");
        t.cambiar_unidades("R", 20).unwrap();
        t.plan.vlans = PlanRed::de_ejemplo();
        t
    }

    fn poner(t: &mut Taller, clave: &str) -> String {
        t.agregar_modelo("R", crate::catalogo::buscar(clave).unwrap(), None).unwrap()
    }

    /// Cada idioma que Linko sabe leer tiene que volver igual: lo que se genera es lo que el switch diría.
    #[test]
    fn lo_generado_se_lee_igual() {
        for (n, modelo) in ["Aruba CX 6200F 24G PoE4", "Aruba 2930F 24G PoE+", "Cisco Catalyst 9200L-24P-4G", "HPE 5130 24G 4SFP+ EI", "Ruckus ICX 8200-24P"].into_iter().enumerate() {
            let mut t = taller(&format!("vuelta{n}"));
            let (a, b, srv) = (poner(&mut t, modelo), poner(&mut t, modelo), poner(&mut t, "Genérico Servidor 1U"));
            t.poner(&a, 1, &[("nombre", "Cámara «Portón»\nshutdown".into()), ("grupo", GRUPOS[1].0.into())]);
            t.poner(&a, 2, &[("nombre", "AP hall".into()), ("grupo", "Access point".into())]);
            t.poner(&a, 3, &[("nombre", "PC Juan".into()), ("grupo", GRUPOS[0].0.into())]);
            t.conectar("R", (&a, -1), (&b, -1)).unwrap();
            t.conectar("R", (&a, 5), (&srv, 1)).unwrap();
            t.plan.apagar_libres = true;
            let equipos: Vec<Switch> = equipos_con_ip(&t).into_iter().cloned().collect();
            assert_eq!(t.plan.repartir(&equipos.iter().collect::<Vec<_>>(), "").unwrap(), 3);
            let (r, por_id) = (t.rack("R").unwrap(), t.por_id());
            let sw = por_id[&a];
            assert_ne!(idioma(sw), Idioma::Planilla);
            let texto = generar(&t.plan, r, &por_id, sw, idioma(sw));
            let l = crate::config_switch::leer(&texto, sw.cobre, sw.sfp);
            assert_eq!(l.nombre, sw.nombre, "{modelo}\n{texto}");
            assert_eq!(l.vlans.get(&40).map(String::as_str), Some("CAMARAS"), "{modelo}");
            assert!(l.sin_ubicar.is_empty(), "{modelo}: {:?}", l.sin_ubicar);
            for p in sw.ids() {
                let (quiero, _) = t.plan.puerto(r, &por_id, sw, p);
                let hay = &l.puertos[&p];
                let conjunto = |c: &ConfigPuerto| numeros(&c.etiquetadas, &[]).into_iter().filter(|v| Some(*v) != c.vlan).collect::<BTreeSet<_>>();
                assert_eq!((hay.vlan, conjunto(hay), hay.apagado, &hay.descripcion), (quiero.vlan, conjunto(&quiero), quiero.apagado, &quiero.descripcion), "{modelo}, puerto {p}\n{texto}");
            }
            assert_eq!(l.puertos[&1].vlan, Some(40));
            assert!(!l.puertos[&1].apagado, "un nombre no puede meter renglones: {}", l.puertos[&1].descripcion);
            assert_eq!((l.puertos[&5].vlan, l.puertos[&3].vlan, l.puertos[&9].apagado), (Some(30), Some(20), true));
            assert_eq!(l.puertos[&-1].modo, "troncal");
            assert!(texto.contains("10.0.10.10"), "la IP de gestión");
        }
    }

    #[test]
    fn los_demas_idiomas_nombran_todo() {
        for (n, (modelo, cada)) in [("Juniper EX2300-24P", "ge-0/0/23"), ("MikroTik CRS328-24P-4S+RM", "interface=ether24"), ("Huawei CloudEngine S5735-L24P4X-A1", "GigabitEthernet0/0/24"),
                                    ("Fortinet FortiGate 100F", "set vlanid 20"), ("Ubiquiti USW-24-PoE", ";24;acceso;20;")].into_iter().enumerate() {
            let mut t = taller(&format!("otros{n}"));
            let a = poner(&mut t, modelo);
            let texto = generar(&t.plan, t.rack("R").unwrap(), &t.por_id(), t.switch(&a).unwrap(), idioma(t.switch(&a).unwrap()));
            assert!(texto.contains(cada), "{modelo}: falta «{cada}»\n{texto}");
        }
        assert_eq!(campo_csv("=1+1;x"), "\"'=1+1;x\"");
    }

    #[test]
    fn lo_leido_y_lo_elegido_pesan_mas() {
        let mut t = taller("pesan");
        let a = poner(&mut t, "Aruba CX 6200F 24G PoE4");
        t.aplicar_config(&a, crate::config_switch::leer("vlan 77\n    name RARA\ninterface 1/1/4\n    vlan access 77\n", 24, 4), "prueba");
        let ver = |t: &Taller, p| { let (c, x) = t.plan.puerto(t.rack("R").unwrap(), &t.por_id(), t.switch(&a).unwrap(), p); (c.vlan, x) };
        assert_eq!((ver(&t, 4), ver(&t, 5)), ((Some(77), "leído"), (Some(20), "libre")));
        assert!(generar(&t.plan, t.rack("R").unwrap(), &t.por_id(), t.switch(&a).unwrap(), Idioma::ArubaCx).contains("vlan 77\n    name RARA"));
        t.plan.puertos.entry(a.clone()).or_default().insert(4, Manual::Vlan(30));
        assert_eq!(ver(&t, 4), (Some(30), "a mano"));
        assert_eq!(t.plan.clone().tomar_de_los_switches(&t.switches), 1, "la 77");
        // se guarda y vuelve
        t.guardar_plan();
        assert_eq!(Taller::cargar(&t.campo).plan, t.plan);
    }

    /// Un troncal leído sin lista de VLANs sigue siendo troncal: en Cisco lleva todas, en Comware solo la 1.
    #[test]
    fn un_troncal_sin_lista_no_pasa_a_acceso() {
        let config = |t: &Taller, a: &String| generar(&t.plan, t.rack("R").unwrap(), &t.por_id(), t.switch(a).unwrap(), idioma(t.switch(a).unwrap()));
        let puerto = |texto: &str, nombre: &str| texto.split(&format!("interface {nombre}\n")).nth(1).unwrap().split(['!', '#']).next().unwrap().to_string();
        let mut t = taller("troncal");
        let a = poner(&mut t, "Cisco Catalyst 9200L-24P-4G");
        let leido = "interface GigabitEthernet1/0/1\n switchport mode trunk\n!\ninterface GigabitEthernet1/0/2\n switchport trunk native vlan 99\n switchport mode trunk\n!\n\
                     interface GigabitEthernet1/0/3\n switchport trunk native vlan 99\n switchport trunk allowed vlan none\n switchport mode trunk\n!\n";
        t.aplicar_config(&a, crate::config_switch::leer(leido, 24, 4), "prueba");
        let x = config(&t, &a);
        for (n, lineas) in [(1, " switchport mode trunk\n switchport trunk allowed vlan 10,20,30,40,50,60,999\n"),
                            (2, " switchport mode trunk\n switchport trunk native vlan 99\n switchport trunk allowed vlan 10,20,30,40,50,60,99,999\n"),
                            (3, " switchport mode trunk\n switchport trunk native vlan 99\n switchport trunk allowed vlan 99\n")] {
            let p = puerto(&x, &format!("GigabitEthernet1/0/{n}"));
            assert!(p.contains(lineas) && !p.contains("access") && !p.contains("portfast"), "puerto {n}: {p}");
        }
        t.plan.vlans.clear(); // sin ninguna VLAN conocida no queda una lista vacía
        assert!(puerto(&config(&t, &a), "GigabitEthernet1/0/1").starts_with(" switchport mode trunk\n no shutdown"));

        let mut t = taller("troncal-comware");
        let a = poner(&mut t, "HPE 5130 24G 4SFP+ EI");
        t.aplicar_config(&a, crate::config_switch::leer("interface GigabitEthernet1/0/1\n port link-type trunk\n#\n", 24, 4), "prueba");
        let p = puerto(&config(&t, &a), "GigabitEthernet1/0/1");
        assert!(p.contains(" port link-type trunk\n port trunk permit vlan 1\n"), "{p}");
    }

    #[test]
    fn cambiar_o_sacar_una_vlan_no_deja_puertos_en_la_vieja() {
        let mut t = taller("renumerar");
        let a = poner(&mut t, "Aruba CX 6200F 24G PoE4");
        t.plan.puertos.entry(a.clone()).or_default().extend([(4, Manual::Vlan(30)), (5, Manual::Vlan(40))]);
        let ver = |t: &Taller, p| { let (c, x) = t.plan.puerto(t.rack("R").unwrap(), &t.por_id(), t.switch(&a).unwrap(), p); (c.vlan, x) };
        let i = t.plan.vlans.iter().position(|v| v.id == 30).unwrap();
        assert!(!t.plan.renumerar(i, 40), "la 40 ya está");
        assert_eq!((ver(&t, 4), ver(&t, 5)), ((Some(30), "a mano"), (Some(40), "a mano")));
        assert!(t.plan.renumerar(i, 35));
        assert_eq!((ver(&t, 4), ver(&t, 5)), ((Some(35), "a mano"), (Some(40), "a mano")));
        t.plan.vlans.remove(i);
        assert_eq!(ver(&t, 4), (Some(20), "libre"), "sin esa VLAN vuelve a «Automático»");
    }

    #[test]
    fn ip_y_controles_del_plan() {
        let mut t = taller("ip");
        let (a, b) = (poner(&mut t, "Aruba CX 6200F 24G PoE4"), poner(&mut t, "Aruba CX 6200F 24G PoE4"));
        let equipos: Vec<Switch> = equipos_con_ip(&t).into_iter().cloned().collect();
        let equipos: Vec<&Switch> = equipos.iter().collect();
        assert_eq!(t.plan.repartir(&equipos, "10.0.10.10, 10.0.10.12"), Ok(2));
        assert_eq!((t.plan.ips[&a].as_str(), t.plan.ips[&b].as_str()), ("10.0.10.11", "10.0.10.13"), "saltea las que ya se vieron");
        assert_eq!(t.plan.repartir(&equipos, ""), Ok(0), "las que hay no cambian");
        assert!(t.plan.controles(&t.por_id()).is_empty());
        t.plan.ips.insert(b.clone(), "10.0.10.11".into());
        t.plan.vlans.push(Vlan { id: 20, nombre: "OTRA".into(), uso: "otro".into(), red: "10.0.10.128/25".into(), puerta: "10.0.11.1".into() });
        let c = t.plan.controles(&t.por_id()).into_iter().map(|x| x.1).collect::<Vec<_>>().join("\n");
        for x in ["misma IP", "está dos veces", "se pisan", "no está en 10.0.10.128/25"] {
            assert!(c.contains(x), "falta «{x}»:\n{c}");
        }
        t.plan.vlans[0].red = "10.0.10.0/30".into();
        t.plan.ips.clear();
        t.plan.desde = 2;
        assert!(t.plan.repartir(&equipos, "").is_err(), "en una /30 no entran dos y la puerta");
        t.plan.vlans.clear();
        assert!(t.plan.repartir(&equipos, "").is_err());
    }

    #[test]
    fn nombres_por_patron_sin_pisar_archivos() {
        let mut t = taller("nombres");
        let (a, b) = (poner(&mut t, "Aruba CX 6200F 24G PoE4"), poner(&mut t, "Aruba CX 6200F 24G PoE4"));
        // cruzados: el de arriba se llama como el de abajo tendría que llamarse
        t.renombrar_switch(&a, "x");
        t.renombrar_switch(&b, "SW-01");
        t.renombrar_switch(&a, "SW-02");
        t.poner(&a, 1, &[("nombre", "de a".into())]);
        t.crear_switch("SW-03", 24, 4, SWITCH_T); // afuera del rack
        let l = renombres(&t, "R");
        assert_eq!(l.len(), 2);
        renombrar(&mut t, l);
        assert_eq!((t.switch(&a).unwrap().nombre.as_str(), t.switch(&b).unwrap().nombre.as_str()), ("SW-01", "SW-02"));
        let otra = Taller::cargar(&t.campo);
        assert_eq!((otra.switches.len(), otra.switch(&a).unwrap().puertos.len()), (3, 1), "no se perdió ningún archivo");
        assert!(renombres(&t, "R").is_empty());
        t.plan.sitio = "Planta Norte".into();
        t.plan.patron = "{SITIO}-{TIPO}".into(); // sin número
        assert_eq!(renombres(&t, "R").iter().map(|x| x.2.as_str()).collect::<Vec<_>>(), ["Planta-Norte-SW", "Planta-Norte-SW-2"]);
    }
}
