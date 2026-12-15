//! La base de nombres: los exports de la carpeta de la base (DNS, dominio, DHCP, listados de cámaras, relojes, APs).
//! Es `leer_nombres()` de mapa_red.py y la clase `Base` de captura_equipo.py.

use crate::csvpy;
use crate::reglas::{self, normalizar_mac, sin_acentos};
use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Encabezados posibles de cada dato. Los de 4 letras o menos tienen que coincidir enteros.
const CAMPOS: &[(&str, &[&str])] = &[
    ("ip", &["ipaddress", "ipv4address", "ip address", "ipv4 address", "direccion ip", "client ip", "ip del cliente",
             "ip de la camara", "ip camera address", "camera ip", "ip"]),
    ("mac", &["clientid", "unique id", "identificador unico", "id. unico", "id unico", "macaddress", "mac address",
              "direccion mac"]),
    ("nombre", &["hostname", "dnshostname", "host name", "nombre", "camera name", "channel name", "device name", "name",
                 "host"]),
    ("sistema", &["operatingsystem", "sistema operativo"]),
    ("zona", &["zona", "zone"]),
    ("grabador", &["grabador", "dvr", "nvr"]),
    ("canal", &["canal", "channel no", "channel"]),
];
const NOMBRES_GENERICOS: &[&str] = &["@", "*", "gc", "domaindnszones", "forestdnszones"];

static RELLENO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(sin nombre|s/?n|n/?a|ezviz|hikvision|ip ?camera|(camera|camara|cam|channel|canal)[ _-]?\d*)\n?$").unwrap()
});
static IP_TEXTO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\.\d+\.\d+\.\d+$").unwrap());
static MUESTRA_SNMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\.\d+\.\d+\.\d+_").unwrap());
static DVR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"DVR (\S+)").unwrap());

/// Una tabla leída: encabezados y filas, con la regla de Python `dict(zip(...))` (un encabezado repetido vale el último).
struct Tabla {
    encabezados: Vec<String>,
    filas: Vec<Vec<String>>,
}

impl Tabla {
    fn valor<'a>(&self, fila: &'a [String], columna: &str) -> &'a str {
        let posicion = self.encabezados.iter().rposition(|e| e == columna);
        posicion.and_then(|i| fila.get(i)).map(String::as_str).unwrap_or("")
    }
}

/// La cabecera que corresponde a un dato, respetando el orden de preferencia.
fn columna(cabeceras: &[String], dato: &str) -> Option<String> {
    let mut normal: Vec<(String, String)> = Vec::new();
    for c in cabeceras {
        let n = sin_acentos(c).trim_matches(|x| x == '"' || x == ' ').to_string();
        match normal.iter_mut().find(|(k, _)| *k == n) {
            Some(par) => par.1 = c.clone(),
            None => normal.push((n, c.clone())),
        }
    }
    let opciones = CAMPOS.iter().find(|(d, _)| *d == dato).map(|(_, o)| *o).unwrap_or(&[]);
    for opcion in opciones {
        for (n, original) in &normal {
            if n == opcion || (opcion.chars().count() > 4 && n.contains(opcion)) {
                return Some(original.clone());
            }
        }
    }
    None
}

fn es_cabecera(celdas: &[String]) -> bool {
    columna(celdas, "ip").is_some() && (columna(celdas, "nombre").is_some() || columna(celdas, "mac").is_some())
}

/// Un CSV o TXT exportado, con coma, punto y coma o tabulación. La cabecera puede estar más abajo (texto pegado de
/// una página web, con el menú arriba).
fn tabla_de_texto(ruta: &Path) -> std::io::Result<Vec<Tabla>> {
    let texto = csvpy::decodificar(&std::fs::read(ruta)?);
    let lineas: Vec<&str> = csvpy::renglones(&texto).into_iter().filter(|l| !l.trim().is_empty()).collect();
    for (i, linea) in lineas.iter().enumerate() {
        let separador = ['\t', ';', ','].into_iter().fold(('\t', 0), |mejor, s| {
            let n = linea.matches(s).count();
            if n > mejor.1 { (s, n) } else { mejor }
        });
        let separador = if separador.1 == 0 { '\t' } else { separador.0 };
        if es_cabecera(&csvpy::campos(linea, separador)) {
            let mut filas = lineas[i..].iter().map(|l| csvpy::campos(l, separador)).filter(|f| !f.is_empty());
            let encabezados = filas.next().unwrap_or_default();
            return Ok(vec![Tabla { encabezados, filas: filas.collect() }]);
        }
    }
    Ok(vec![Tabla { encabezados: vec![], filas: vec![] }])
}

/// El texto de una celda de Excel como lo da `str()` sobre lo que devuelve openpyxl.
fn texto_de_celda(dato: &calamine::Data) -> String {
    use calamine::Data;
    match dato {
        Data::Empty => String::new(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Int(n) => n.to_string(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::Float(f) => format!("{f}"),
        Data::Bool(b) => if *b { "True".into() } else { "False".into() },
        Data::DateTime(d) => fecha_excel(d.as_f64()),
        Data::Error(e) => e.to_string(),
    }
}

/// Número de serie de Excel (sistema 1900) a «AAAA-MM-DD HH:MM:SS», como `str(datetime)`.
fn fecha_excel(serie: f64) -> String {
    let dias = serie.floor() as i64;
    let segundos = ((serie - serie.floor()) * 86400.0).round() as i64;
    // 1899-12-30 es el día 0 (contando el 29/02/1900 que Excel inventa)
    let mut z = dias + 693_594 + 306 - 1; // días desde 0000-03-01
    let era = z.div_euclid(146_097);
    z = z.rem_euclid(146_097);
    let anio_era = (z - z / 1460 + z / 36_524 - z / 146_096) / 365;
    let dia_anio = z - (365 * anio_era + anio_era / 4 - anio_era / 100);
    let mes_p = (5 * dia_anio + 2) / 153;
    let dia = dia_anio - (153 * mes_p + 2) / 5 + 1;
    let mes = if mes_p < 10 { mes_p + 3 } else { mes_p - 9 };
    let anio = anio_era + era * 400 + if mes <= 2 { 1 } else { 0 };
    format!("{anio:04}-{mes:02}-{dia:02} {:02}:{:02}:{:02}", segundos / 3600, segundos / 60 % 60, segundos % 60)
}

/// Cada hoja de un Excel: la cabecera es la primera fila con un encabezado conocido.
fn tablas_de_excel(ruta: &Path) -> Result<Vec<Tabla>, calamine::Error> {
    use calamine::Reader;
    let mut libro = calamine::open_workbook_auto(ruta)?;
    let mut tablas = Vec::new();
    for hoja in libro.sheet_names() {
        let Ok(rango) = libro.worksheet_range(&hoja) else { continue };
        let valores: Vec<Vec<String>> =
            rango.rows().map(|f| f.iter().map(|c| texto_de_celda(c).trim().to_string()).collect()).collect();
        if let Some(inicio) = valores.iter().position(|f| es_cabecera(f)) {
            let encabezados = valores[inicio].clone();
            let filas = valores[inicio + 1..].iter().filter(|f| f.iter().any(|c| !c.is_empty())).cloned().collect();
            tablas.push(Tabla { encabezados, filas });
        }
    }
    Ok(tablas)
}

/// Los exports de una carpeta (CSV, TXT y Excel), sin las muestras SNMP ni los temporales de Excel.
pub fn exports(carpeta: &Path) -> Vec<PathBuf> {
    let mut todos: Vec<PathBuf> = std::fs::read_dir(carpeta)
        .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    let clave = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    todos.sort_by_key(clave);
    let mut salida = Vec::new();
    for extension in ["csv", "txt", "xlsx"] {
        for ruta in &todos {
            let nombre = clave(ruta);
            if nombre.ends_with(&format!(".{extension}")) && !nombre.ends_with("_puertos.csv")
                && !MUESTRA_SNMP.is_match(&nombre) && !nombre.starts_with("~$")
            {
                salida.push(ruta.clone());
            }
        }
    }
    salida
}

/// (nombre, fuente, dónde se graba) de cada vez que aparece una IP.
pub type Entrada = (String, String, String);

#[derive(Default)]
pub struct Nombres {
    /// mac -> (ip, nombre, fuente)
    pub por_mac: HashMap<String, (String, String, String)>,
    /// ip -> (nombre, fuente, sistema operativo): la primera que aparece
    pub por_ip: HashMap<String, (String, String, String)>,
    /// ip -> todas las veces que aparece, en el orden en que se leyeron
    pub todos: Vec<(String, Vec<Entrada>)>,
    indice: HashMap<String, usize>,
}

impl Nombres {
    fn agregar(&mut self, ip: &str, entrada: Entrada) {
        let i = *self.indice.entry(ip.to_string()).or_insert_with(|| {
            self.todos.push((ip.to_string(), Vec::new()));
            self.todos.len() - 1
        });
        self.todos[i].1.push(entrada);
    }

    pub fn de(&self, ip: &str) -> &[Entrada] {
        self.indice.get(ip).map(|i| self.todos[*i].1.as_slice()).unwrap_or(&[])
    }
}

/// Lee los nombres de todos los exports de la carpeta.
pub fn leer_nombres(carpeta: &Path) -> Nombres {
    let mut n = Nombres::default();
    for ruta in exports(carpeta) {
        let fuente = ruta.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let es_excel = ruta.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
        let tablas = if es_excel { tablas_de_excel(&ruta).ok() } else { tabla_de_texto(&ruta).ok() };
        for tabla in tablas.unwrap_or_default() {
            if tabla.filas.is_empty() {
                continue;
            }
            let cab = &tabla.encabezados;
            let (Some(c_ip), Some(c_nombre)) = (columna(cab, "ip"), columna(cab, "nombre")) else { continue };
            let (c_mac, c_sistema, c_zona) = (columna(cab, "mac"), columna(cab, "sistema"), columna(cab, "zona"));
            let (c_grabador, c_canal) = (columna(cab, "grabador"), columna(cab, "canal"));
            let valor = |fila: &[String], c: &Option<String>| c.as_deref().map(|c| tabla.valor(fila, c).trim().to_string()).unwrap_or_default();
            for fila in &tabla.filas {
                let ip = tabla.valor(fila, &c_ip).trim().to_string();
                let mut nombre = tabla.valor(fila, &c_nombre).trim().to_string();
                if !nombre.contains(' ') {
                    // «pc01.dominio.local» -> «pc01»; los nombres con espacios son de cámaras
                    nombre = nombre.split('.').next().unwrap_or("").to_string();
                }
                let zona = c_zona.as_deref().map(|c| tabla.valor(fila, c)).unwrap_or("");
                if !IP_TEXTO.is_match(&ip) || nombre.is_empty() || NOMBRES_GENERICOS.contains(&nombre.to_lowercase().as_str())
                    || zona.starts_with('_')
                {
                    continue;
                }
                let (grabador, canal) = (valor(fila, &c_grabador), valor(fila, &c_canal));
                let donde = [
                    if grabador.is_empty() { String::new() } else { format!("DVR {grabador}") },
                    if canal.is_empty() { String::new() } else { format!("canal {canal}") },
                ]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                if RELLENO.is_match(&sin_acentos(&nombre)) {
                    n.agregar(&ip, (String::new(), fuente.clone(), donde));
                    continue;
                }
                let sistema = valor(fila, &c_sistema);
                n.por_ip.entry(ip.clone()).or_insert((nombre.clone(), fuente.clone(), sistema));
                n.agregar(&ip, (nombre.clone(), fuente.clone(), donde));
                let hexa: String = valor(fila, &c_mac).to_lowercase().chars().filter(|c| c.is_ascii_hexdigit()).collect();
                if hexa.len() == 12 {
                    n.por_mac.insert(normalizar_mac(&hexa), (ip.clone(), nombre.clone(), fuente.clone()));
                }
            }
        }
    }
    n
}

/// Lo que dice la base de un equipo.
pub struct Encontrado {
    pub nombre: String,
    pub fuente: String,
    pub tipo: Option<&'static str>,
    pub otros: Vec<String>,
    pub donde: String,
}

/// Nombres por IP y por MAC de los exports: los mismos que lee el mapa (DNS, dominio, NVR, relojes).
#[derive(Default)]
pub struct Base {
    pub nombres: Nombres,
    /// IP de cada grabador -> cuántas cámaras graba, según la columna DVR de los listados (en orden de aparición)
    pub grabadores: Vec<(String, usize)>,
}

impl Base {
    pub fn cargar(carpeta: &Path) -> Base {
        let nombres = if carpeta.exists() { leer_nombres(carpeta) } else { Nombres::default() };
        let mut grabadores: Vec<(String, usize)> = Vec::new();
        for (_, entradas) in &nombres.todos {
            for (_, _, d) in entradas {
                for m in DVR.captures_iter(d) {
                    let ip = m[1].to_string();
                    match grabadores.iter_mut().find(|(g, _)| *g == ip) {
                        Some(g) => g.1 += 1,
                        None => grabadores.push((ip, 1)),
                    }
                }
            }
        }
        Base { nombres, grabadores }
    }

    pub fn len(&self) -> usize {
        self.nombres.todos.len()
    }

    pub fn camaras(&self) -> usize {
        self.nombres.todos.iter().filter(|(_, e)| e.iter().any(|(_, _, d)| d.starts_with("DVR"))).count()
    }

    fn graba(&self, ip: &str) -> Option<usize> {
        self.grabadores.iter().find(|(g, _)| g == ip).map(|(_, n)| *n)
    }

    /// Las IPs de la base y las de los grabadores, sin repetir: lo que pregunta el ARP automático.
    pub fn ips(&self) -> Vec<String> {
        let mut vistas = std::collections::HashSet::new();
        self.nombres.todos.iter().map(|(ip, _)| ip.clone()).chain(self.grabadores.iter().map(|(ip, _)| ip.clone()))
            .filter(|ip| vistas.insert(ip.clone()))
            .collect()
    }

    /// Una cámara cargada con nombre de relleno vuelve con nombre vacío y su DVR y canal. Un grabador que figura en la
    /// columna DVR vuelve con cuántas cámaras graba (y su nombre, si está en otro listado).
    pub fn buscar(&self, ip: &str, mac: &str) -> Option<Encontrado> {
        let entradas = self.nombres.de(ip);
        let mut vistos = Vec::new();
        for (_, _, d) in entradas {
            if !d.is_empty() && !vistos.contains(d) {
                vistos.push(d.clone());
            }
        }
        let mut donde = vistos.join(" / ");
        if donde.is_empty() {
            if let Some(n) = self.graba(ip) {
                donde = format!("graba {n} cámaras");
            }
        }
        let (nombre, fuente, sistema) = if let Some((_, nombre, fuente)) = self.nombres.por_mac.get(mac) {
            (nombre.clone(), fuente.clone(), String::new())
        } else if let Some((nombre, fuente, sistema)) = self.nombres.por_ip.get(ip) {
            (nombre.clone(), fuente.clone(), sistema.clone())
        } else if let Some((_, fuente, _)) = entradas.first() {
            (String::new(), fuente.clone(), String::new())
        } else if let Some(n) = self.graba(ip) {
            return Some(Encontrado { nombre: String::new(), fuente: "listado de cámaras".into(), tipo: Some(reglas::NVR),
                                     otros: vec![], donde: format!("graba {n} cámaras") });
        } else {
            return None;
        };
        let mut otros: Vec<String> = entradas
            .iter()
            .filter(|(n, _, _)| !n.is_empty() && n.to_lowercase() != nombre.to_lowercase())
            .map(|(n, f, _)| format!("{n} ({f})"))
            .collect();
        otros.sort();
        otros.dedup();
        Some(Encontrado { tipo: reglas::tipo_segun_base(&nombre, &fuente, &sistema), nombre, fuente, otros, donde })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn fecha_de_excel() {
        assert_eq!(fecha_excel(45_000.5), "2023-03-15 12:00:00");
        assert_eq!(fecha_excel(1.0), "1899-12-31 00:00:00");
    }

    #[test]
    fn lee_un_export_de_dns() {
        let carpeta = std::env::temp_dir().join(format!("base-prueba-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        std::fs::write(carpeta.join("dns.csv"),
                       "\"Zona\",\"Nombre\",\"IP\"\n\"x\",\"pc01.dominio.local\",\"10.0.0.5\"\n\"_msdcs\",\"dc\",\"10.0.0.9\"\n").unwrap();
        std::fs::write(carpeta.join("camaras_nvr.csv"), "Nombre;IP;DVR;Canal\nSin nombre;10.0.0.7;10.0.0.2;3\n").unwrap();
        let base = Base::cargar(&carpeta);
        assert_eq!(base.buscar("10.0.0.5", "").unwrap().nombre, "pc01");
        assert!(base.buscar("10.0.0.9", "").is_none(), "las zonas que empiezan con _ no cuentan");
        let camara = base.buscar("10.0.0.7", "").unwrap();
        assert_eq!((camara.nombre.as_str(), camara.donde.as_str()), ("", "DVR 10.0.0.2 · canal 3"));
        assert_eq!(base.buscar("10.0.0.2", "").unwrap().donde, "graba 1 cámaras");
        std::fs::remove_dir_all(carpeta).ok();
    }
}
