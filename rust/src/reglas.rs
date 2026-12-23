//! Reglas de clasificación: las mismas que usan mapa_red.py y captura_equipo.py (tipos, fabricantes, nombres).

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

pub const CAMARA: &str = "Cámara IP";
pub const RELOJ: &str = "Reloj / control de acceso";
pub const TELEFONO: &str = "Teléfono IP";
pub const IMPRESORA: &str = "Impresora";
pub const AP: &str = "AP wifi";
pub const SERVIDOR: &str = "Servidor / VM";
pub const NAS: &str = "NAS";
pub const INDUSTRIAL: &str = "Equipo industrial";
pub const PC: &str = "PC / estación de trabajo";
pub const RED: &str = "Equipo de red";
pub const SWITCH: &str = "Switch (uplink)";
pub const SWITCH_OCULTO: &str = "Switch sin LLDP";
pub const DESCONOCIDO: &str = "Desconocido";
pub const NVR: &str = "NVR / grabador";
pub const ROUTER: &str = "Router / firewall";
pub const UPS: &str = "UPS";

/// Desde acá, un cable con muchas MACs y sin LLDP de switch es un switch escondido.
pub const MUCHAS_MACS: usize = 5;

/// (tipo, palabras clave en el nombre del fabricante), en el orden en que se evalúan.
pub const FABRICANTES: &[(&str, &[&str])] = &[
    (CAMARA, &["hikvision", "dahua", "uniview", "axis communications", "hanwha", "vivotek", "milesight", "tiandy", "ezviz"]),
    (RELOJ, &["zkteco", "anviz", "suprema", "virdi", "nitgen", "control id", "hid global"]),
    (TELEFONO, &["yealink", "grandstream", "polycom", "fanvil", "snom", "avaya", "mitel", "htek", "gigaset"]),
    (ROUTER, &["watchguard", "fortinet", "sophos", "palo alto", "sonicwall"]),
    (IMPRESORA, &["ricoh", "kyocera", "brother industries", "seiko epson", "lexmark", "xerox", "canon", "konica minolta", "zebra"]),
    (AP, &["cambium", "ubiquiti"]),
    (SERVIDOR, &["vmware"]),
    (NAS, &["qnap", "synology"]),
    (UPS, &["apc", "american power conversion", "mega system", "eaton", "vertiv", "liebert", "tripp lite", "cyberpower"]),
    (INDUSTRIAL, &["siemens", "congatec", "schneider", "rockwell", "allen-bradley", "beckhoff", "wago", "phoenix contact", "moxa", "omron"]),
    (PC, &["realtek", "intel corporate", "micro-star", "giga-byte", "asustek", "biostar", "asrock", "dell", "lenovo",
           "liteon", "pegatron", "apple", "microsoft", "elitegroup", "hon hai", "quanta"]),
    (RED, &["hewlett packard enterprise", "aruba", "ruckus", "commscope", "cisco", "mikrotik", "routerboard", "juniper"]),
];

/// Fabricantes que hacen más de una cosa: (clave, nota).
pub const AMBIGUOS: &[(&str, &str)] = &[
    ("tp-link", "TP-Link hace placas de red y también APs"),
    ("huawei", "Huawei hace routers de proveedor, teléfonos y notebooks"),
    ("hp inc", "HP Inc. hace PCs y también impresoras"),
    ("hewlett packard", "Hewlett Packard (marca vieja) hace PCs, impresoras y switches"),
];

fn re(patron: &str) -> Regex {
    Regex::new(patron).expect("patrón válido")
}

/// Patrones en el nombre DHCP / LLDP, en orden (NVR antes que cámara).
pub static NOMBRES_HOST: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    vec![
        (PC, re(r"(?i)^(desktop|laptop|pc|nb|note|ws|escritorio|win)[-_]?|[-_]pc\d*$")),
        (NVR, re(r"(?i)nvr|dvr|grabador")),
        (CAMARA, re(r"(?i)ipc|cam")),
        (TELEFONO, re(r"(?i)^sip|yealink|^t\d{2}")),
        (IMPRESORA, re(r"(?i)ricoh|epson|brother|kyocera|^prn|impres|printer")),
    ]
});

/// Qué equipo espera cada export según el nombre del archivo (camaras…, nvr…, relojes…, aps…).
pub static ARCHIVOS_BASE: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (re(r"(?i)cam"), CAMARA),
        (re(r"(?i)nvr|dvr|grabador"), NVR),
        (re(r"(?i)reloj|fichad|asisten|control.?id|acceso"), RELOJ),
        (re(r"(?i)(^|[_\-. ])aps?([_\-. ]|$)|wifi|cambium|cnmaestro"), AP),
    ]
});

static FINALES_LLDP: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)SIMATIC|Siemens|VMware|Windows|Linux"));
static PATRON_SWITCH: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)DS-3E|JL6\d\dA|ICX|Instant On|1920S|OfficeConnect|Aruba|Comware|switch"));

/// Capacidades LLDP por número de bit.
pub const CAPACIDADES: [&str; 8] = ["otro", "repetidor", "bridge/switch", "AP wifi", "router", "teléfono", "docsis", "estación"];

/// La palabra corta de cada tipo, para la línea principal.
pub fn corto(tipo: &str) -> &str {
    match tipo {
        SWITCH | SWITCH_OCULTO => "Switch",
        CAMARA => "Cámara",
        NVR => "NVR",
        RELOJ => "Reloj",
        TELEFONO => "Teléfono",
        IMPRESORA => "Impresora",
        AP => "AP",
        PC => "PC",
        SERVIDOR => "Servidor",
        NAS => "NAS",
        INDUSTRIAL => "Equipo industrial",
        UPS => "UPS",
        ROUTER => "Firewall / router",
        RED => "Equipo de red",
        DESCONOCIDO => "Desconocido",
        otro => otro,
    }
}

/// En qué grupo del rack va cada tipo (la columna «Categoría» de lecturas.csv).
pub fn categoria(tipo: &str) -> &'static str {
    match tipo {
        CAMARA | NVR => "Cámaras",
        TELEFONO => "Telefonía",
        AP => "Wifi",
        RELOJ => "Relojes",
        PC | SERVIDOR | NAS | IMPRESORA | INDUSTRIAL => "Equipos",
        UPS => "Energía",
        ROUTER | RED => "Red",
        SWITCH | SWITCH_OCULTO => "Uplink",
        _ => "Sin identificar",
    }
}

/// «Cámara Ñandú» -> «camara nandu». Como `_sin_acentos` de Python.
pub fn sin_acentos(texto: &str) -> String {
    texto.nfkd().filter(|c| c.is_ascii()).collect::<String>().to_ascii_lowercase()
}

/// Sin tildes, con las mayúsculas como están.
pub fn sin_tildes(texto: &str) -> String {
    texto.chars().map(|c| if c.is_uppercase() { sin_acentos(&c.to_string()).to_uppercase() } else { sin_acentos(&c.to_string()) }).collect()
}

/// `str.title()` de Python: mayúscula al principio de cada palabra (las palabras las cortan los no-letras).
pub fn titulo(texto: &str) -> String {
    let mut salida = String::new();
    let mut previa_con_caso = false;
    for c in texto.chars() {
        let con_caso = c.is_lowercase() || c.is_uppercase();
        if con_caso {
            if previa_con_caso {
                salida.extend(c.to_lowercase());
            } else {
                salida.extend(c.to_uppercase());
            }
        } else {
            salida.push(c);
        }
        previa_con_caso = con_caso;
    }
    salida
}

static PALABRAS: LazyLock<HashMap<&'static str, Regex>> = LazyLock::new(|| {
    let mut mapa = HashMap::new();
    for clave in FABRICANTES.iter().flat_map(|(_, c)| c.iter()).chain(AMBIGUOS.iter().map(|(c, _)| c)) {
        mapa.insert(*clave, re(&format!(r"\b{}\b", regex::escape(clave))));
    }
    mapa
});

/// La clave aparece como palabra entera en el texto (ya en minúsculas).
pub fn palabra(clave: &str, texto: &str) -> bool {
    match PALABRAS.get(clave) {
        Some(patron) => patron.is_match(texto),
        None => re(&format!(r"\b{}\b", regex::escape(clave))).is_match(texto),
    }
}

/// (tipo, nota): con las mismas reglas que el mapa. Los fabricantes que hacen de todo dan (None, por qué).
pub fn tipo_por_fabricante(fabricante: &str) -> (Option<&'static str>, &'static str) {
    let org = fabricante.to_lowercase();
    for (clave, nota) in AMBIGUOS {
        if palabra(clave, &org) && !palabra("hewlett packard enterprise", &org) {
            return (None, nota);
        }
    }
    for (tipo, claves) in FABRICANTES {
        if claves.iter().any(|c| palabra(c, &org)) {
            return (Some(tipo), "");
        }
    }
    (None, "")
}

fn como_aparece(clave: &str, fabricante: &str) -> String {
    let patron = re(&format!("(?i){}", regex::escape(clave)));
    patron.find(fabricante).map(|m| m.as_str().replace(' ', "-")).unwrap_or_default()
}

/// «Hangzhou Hikvision Digital Technology» -> «Hikvision»; «Control iD» -> «Control-iD».
pub fn marca_corta(fabricante: &str) -> String {
    let org = fabricante.to_lowercase();
    for (_, claves) in FABRICANTES {
        for c in *claves {
            if palabra(c, &org) {
                return como_aparece(c, fabricante);
            }
        }
    }
    for (c, _) in AMBIGUOS {
        if palabra(c, &org) {
            return como_aparece(c, fabricante);
        }
    }
    if fabricante.is_empty() {
        return String::new();
    }
    titulo(fabricante.split([' ', ',', '(', '.']).next().unwrap_or(""))
}

/// «Hikvision», «Control iD», «Hewlett Packard Enterprise»: la marca corta, con espacios para leer.
pub fn marca(fabricante: &str) -> String {
    if fabricante.is_empty() || fabricante == "Private" {
        return String::new();
    }
    let corta = marca_corta(fabricante);
    let con_espacio = corta.replace('-', " ");
    let minusculas = con_espacio.to_lowercase();
    let mut claves = FABRICANTES.iter().flat_map(|(_, c)| c.iter()).chain(AMBIGUOS.iter().map(|(c, _)| c));
    if claves.any(|c| c.contains(' ') && *c == minusculas) { con_espacio } else { corta }
}

pub struct Vecino<'a> {
    pub nombre: &'a str,
    pub descripcion: &'a str,
    pub capacidades: &'a [&'static str],
}

/// Si un vecino LLDP es un switch (y no un equipo final con switch interno).
pub fn es_switch(v: &Vecino) -> bool {
    let caps = v.capacidades;
    let texto = format!("{} {}", v.nombre, v.descripcion);
    if caps.contains(&"teléfono") || caps.contains(&"AP wifi") {
        return false;
    }
    if PATRON_SWITCH.is_match(&texto) {
        return true;
    }
    if caps.contains(&"estación") || FINALES_LLDP.is_match(&texto) {
        return false;
    }
    caps.contains(&"bridge/switch") || caps.contains(&"router")
}

/// El tipo que espera la base para una IP: por el sistema operativo (dominio), el archivo o el nombre.
pub fn tipo_segun_base(nombre: &str, fuente: &str, sistema: &str) -> Option<&'static str> {
    if !sistema.is_empty() {
        return Some(if sistema.to_lowercase().contains("server") { SERVIDOR } else { PC });
    }
    if let Some((_, tipo)) = ARCHIVOS_BASE.iter().find(|(p, _)| p.is_match(fuente)) {
        return Some(tipo);
    }
    NOMBRES_HOST.iter().find(|(_, p)| p.is_match(nombre)).map(|(t, _)| *t)
}

// ---------- fabricantes por MAC (base OUI de la IEEE) ----------

pub type Oui = HashMap<String, String>;

/// {prefijo hex: fabricante} de oui.csv (y mam.csv / oui36.csv, que tienen el mismo formato).
pub fn cargar_oui(datos: &[u8]) -> Oui {
    let texto = String::from_utf8_lossy(datos);
    let mut base = HashMap::new();
    for fila in crate::csvpy::leer(&texto, ',') {
        if fila.len() >= 3 && (6..=9).contains(&fila[1].len()) && fila[1].chars().all(|c| c.is_ascii_hexdigit()) {
            base.insert(fila[1].to_uppercase(), fila[2].trim().to_string());
        }
    }
    base
}

pub fn buscar_fabricante(mac: &str, base: &Oui) -> String {
    let h = mac.replace(':', "").to_uppercase();
    for largo in [9, 7, 6] {
        if let Some(f) = h.get(..largo).and_then(|p| base.get(p)) {
            return f.clone();
        }
    }
    String::new()
}

pub fn normalizar_mac(texto: &str) -> String {
    let h: String = texto.to_lowercase().chars().filter(|c| c.is_ascii_hexdigit()).collect();
    (0..12).step_by(2).filter_map(|i| h.get(i..i + 2)).collect::<Vec<_>>().join(":")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn marcas_y_tipos() {
        assert_eq!(marca_corta("Hangzhou Hikvision Digital Technology Co.,Ltd."), "Hikvision");
        assert_eq!(marca("Control iD Industria"), "Control iD");
        assert_eq!(marca("Hewlett Packard Enterprise"), "Hewlett Packard Enterprise");
        assert_eq!(marca_corta("INTEL CORP"), "Intel");
        assert_eq!(marca_corta("3com Europe Ltd"), "3Com");
        assert_eq!(tipo_por_fabricante("Ubiquiti Inc"), (Some(AP), ""));
        assert_eq!(tipo_por_fabricante("TP-LINK TECHNOLOGIES").0, None);
        assert_eq!(tipo_por_fabricante("Hewlett Packard Enterprise").0, Some(RED));
        assert_eq!(sin_acentos("Cámara Ñandú"), "camara nandu");
        assert_eq!(normalizar_mac("AA-BB-CC-00-11-22"), "aa:bb:cc:00:11:22");
    }
}
