//! Dónde guarda y de dónde lee: junto al programa si al lado hay una carpeta «muestras» (el proyecto), si no en
//! Documentos\Identificar equipo. La variable IDENTIFICAR_EQUIPO_CARPETA cambia esa carpeta (para pruebas).

use crate::analizador::Resultado;
use crate::reglas::{self, Oui};
use serde_json::{Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct Carpetas {
    pub usuario: PathBuf,
    pub base: PathBuf,
    pub campo: PathBuf,
    /// La base es la carpeta muestras del proyecto: no se le copia nada encima.
    pub es_proyecto: bool,
}

impl Carpetas {
    pub fn lecturas(&self) -> PathBuf {
        self.campo.join("lecturas.csv")
    }
    pub fn config(&self) -> PathBuf {
        self.usuario.join("identificar_equipo.json")
    }
}

pub fn junto_al_programa() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

pub fn carpetas() -> &'static Carpetas {
    static C: OnceLock<Carpetas> = OnceLock::new();
    C.get_or_init(|| {
        if let Some(propia) = std::env::var_os("IDENTIFICAR_EQUIPO_CARPETA") {
            let u = PathBuf::from(propia);
            return Carpetas { base: u.join("base"), campo: u.join("capturas"), usuario: u, es_proyecto: false };
        }
        let aca = junto_al_programa();
        if aca.join("muestras").is_dir() {
            return Carpetas { base: aca.join("muestras"), campo: aca.join("muestras").join("campo"), usuario: aca,
                              es_proyecto: true };
        }
        let u = crate::red::documentos().join("Identificar equipo");
        Carpetas { base: u.join("base"), campo: u.join("capturas"), usuario: u, es_proyecto: false }
    })
}

/// Lo que viene adentro del programa: la base de nombres (armada por build.rs) y la base de fabricantes.
mod incluido {
    include!(concat!(env!("OUT_DIR"), "/base_incluida.rs"));
}
static OUI_INCLUIDO: &[u8] = include_bytes!("../../oui.csv");

/// La base de fabricantes: oui.csv junto al programa, o la que viene adentro.
pub fn cargar_oui() -> Oui {
    let junto = junto_al_programa().join("oui.csv");
    match std::fs::read(&junto) {
        Ok(datos) => reglas::cargar_oui(&datos),
        Err(_) => reglas::cargar_oui(OUI_INCLUIDO),
    }
}

/// Copia a la carpeta de la base los exports que vienen adentro, si faltan o si los de adentro son más nuevos. No toca
/// los que el usuario agregó ni los que actualizó después. Devuelve los nombres copiados.
pub fn preparar_base(c: &Carpetas) -> std::io::Result<Vec<String>> {
    if c.es_proyecto {
        return Ok(vec![]);
    }
    std::fs::create_dir_all(&c.base)?;
    let mut copiados = Vec::new();
    for (nombre, fecha, datos) in incluido::BASE {
        let destino = c.base.join(nombre);
        let fecha_destino = std::fs::metadata(&destino).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64());
        if fecha_destino.is_none_or(|f| f < *fecha - 2.0) {
            std::fs::write(&destino, datos)?;
            let momento = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(*fecha);
            std::fs::File::options().write(true).open(&destino)?.set_modified(momento)?;
            copiados.push(nombre.to_string());
        }
    }
    Ok(copiados)
}

// ---------- configuración (la misma que la versión Python) ----------

pub fn leer_config(c: &Carpetas) -> Map<String, Value> {
    std::fs::read(c.config()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

pub fn guardar_config(c: &Carpetas, valores: &Map<String, Value>) {
    let mut todo = leer_config(c);
    for (k, v) in valores {
        todo.insert(k.clone(), v.clone());
    }
    let _ = crate::modelo::escribir_json(&c.config(), &todo); // entero o nada, como los switches: un corte no lo deja a medias
}

// ---------- lecturas.csv ----------

pub const COLUMNAS_LECTURA: [&str; 14] = ["Fecha", "Categoría", "Resultado", "IP", "Nombre", "Tipo", "Marca", "Modelo", "MAC",
                                          "Fuente del nombre", "DVR y canal", "Avisos", "Nota", "Captura"];

/// Un texto que Excel tomaría por fórmula (empieza con = + - @) va con un apóstrofo adelante.
pub fn sin_formula(texto: &str) -> String {
    if texto.starts_with(['=', '+', '-', '@']) { format!("'{texto}") } else { texto.to_string() }
}

fn campo_csv(texto: &str) -> String {
    let texto = sin_formula(texto);
    if texto.contains([';', '"', '\r', '\n']) { format!("\"{}\"", texto.replace('"', "\"\"")) } else { texto }
}

/// Al final del archivo, con los títulos si es nuevo. Se abre y se cierra cada vez: si está abierto en Excel, falla.
fn agregar_filas(ruta: &Path, filas: &str) -> std::io::Result<()> {
    let titulos = if ruta.exists() { String::new() } else { format!("\u{FEFF}{}\r\n", COLUMNAS_LECTURA.map(campo_csv).join(";")) };
    std::fs::OpenOptions::new().create(true).append(true).open(ruta)?.write_all((titulos + filas).as_bytes())
}

fn pendientes(ruta: &Path) -> PathBuf {
    ruta.with_file_name("lecturas_pendientes.txt")
}

/// Pasa a lecturas.csv las filas que esperaban porque estaba abierto en Excel.
pub fn guardar_pendientes(ruta: &Path) -> std::io::Result<()> {
    let espera = pendientes(ruta);
    if !espera.exists() {
        return Ok(());
    }
    agregar_filas(ruta, &std::fs::read_to_string(&espera)?)?;
    std::fs::remove_file(espera)
}

/// Agrega una fila a lecturas.csv (separado por «;» para Excel en español). Si no se puede (está abierto en Excel), la fila
/// queda en un archivo aparte y entra con la próxima. Devuelve si ya está en lecturas.csv.
pub fn guardar_lectura(ruta: &Path, r: &Resultado, resultado: &str, nota: &str, captura: Option<&Path>) -> std::io::Result<bool> {
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    let captura = captura.and_then(|c| c.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let fila = [crate::red::hora_local("%Y-%m-%d %H:%M"), r.categoria.clone(), resultado.to_string(), r.ip.clone(),
                r.nombre.clone(), r.tipo.clone(), r.marca.clone(), r.modelo.clone(), r.mac.clone(), r.fuente_nombre.clone(),
                r.grabado.clone(), r.avisos.join(" | "), nota.to_string(), captura];
    let fila = fila.iter().map(|c| campo_csv(c)).collect::<Vec<_>>().join(";") + "\r\n";
    if guardar_pendientes(ruta).and_then(|_| agregar_filas(ruta, &fila)).is_ok() {
        return Ok(true);
    }
    std::fs::OpenOptions::new().create(true).append(true).open(pendientes(ruta))?.write_all(fila.as_bytes())?;
    Ok(false)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn csv_sin_formulas() {
        assert_eq!(campo_csv("=1+1"), "'=1+1");
        assert_eq!(campo_csv("a;b"), "\"a;b\"");
        assert_eq!(campo_csv("10.0.0.1"), "10.0.0.1");
        let ruta = std::env::temp_dir().join(format!("lecturas-{}.csv", std::process::id()));
        let r = Resultado { nombre: "@cmd".into(), ..Default::default() };
        guardar_lectura(&ruta, &r, "x", "", None).unwrap();
        guardar_lectura(&ruta, &r, "y", "", None).unwrap();
        let texto = std::fs::read_to_string(&ruta).unwrap();
        assert!(texto.starts_with("\u{FEFF}Fecha;Categoría;"));
        assert_eq!(texto.matches("'@cmd").count(), 2);
        std::fs::remove_file(ruta).ok();
    }

    #[test]
    fn con_excel_abierto_la_fila_espera() {
        use std::os::windows::fs::OpenOptionsExt;
        let c = std::env::temp_dir().join(format!("pendientes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        let ruta = c.join("lecturas.csv");
        let guardar = |nombre: &str| guardar_lectura(&ruta, &Resultado { nombre: nombre.into(), ..Default::default() }, "x", "", None).unwrap();
        assert!(guardar("UNO"));
        let excel = std::fs::OpenOptions::new().read(true).share_mode(1).open(&ruta).unwrap();
        assert!(!guardar("DOS") && !guardar("TRES"), "avisa que esperan");
        assert!(guardar_pendientes(&ruta).is_err());
        drop(excel);
        assert!(guardar("CUATRO"));
        let texto = std::fs::read_to_string(&ruta).unwrap();
        let orden: Vec<_> = ["Fecha;", "UNO", "DOS", "TRES", "CUATRO"].iter().map(|x| texto.find(x).unwrap_or_else(|| panic!("falta {x}: {texto}"))).collect();
        assert!(orden.is_sorted() && texto.lines().count() == 5, "{texto}");
        assert!(!pendientes(&ruta).exists());
        std::fs::remove_dir_all(c).ok();
    }
}
