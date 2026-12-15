//! Mete adentro del programa la base de nombres de ../muestras (los exports, sin las muestras SNMP ni las tablas
//! ARP/DHCP del firewall), igual que construir_identificar.py. Si no hay carpeta muestras, va vacía.

use std::io::Write;
use std::path::Path;

fn main() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let muestras = raiz.join("muestras");
    println!("cargo:rerun-if-changed={}", muestras.display());
    println!("cargo:rerun-if-changed=build.rs");
    let mut archivos: Vec<_> = std::fs::read_dir(&muestras)
        .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    archivos.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let snmp = |n: &str| {
        let partes: Vec<&str> = n.splitn(2, '_').collect();
        partes.len() == 2 && partes[0].split('.').count() == 4
            && partes[0].split('.').all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
    };
    let mut salida = String::from("pub static BASE: &[(&str, f64, &[u8])] = &[\n");
    for ruta in archivos {
        let nombre = ruta.file_name().unwrap().to_string_lossy().into_owned();
        let minus = nombre.to_lowercase();
        let tallo = ruta.file_stem().unwrap().to_string_lossy().to_lowercase();
        let extension_ok = minus.ends_with(".csv") || minus.ends_with(".txt") || minus.ends_with(".xlsx");
        if !extension_ok || minus.ends_with("_puertos.csv") || snmp(&minus) || minus.starts_with("~$")
            || ["arp", "dhcp", "lease"].iter().any(|x| tallo.contains(x))
        {
            continue;
        }
        let fecha = std::fs::metadata(&ruta).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let absoluta = std::fs::canonicalize(&ruta).unwrap();
        salida.push_str(&format!("    ({nombre:?}, {fecha:?}, include_bytes!({:?})),\n", absoluta.display().to_string()));
    }
    salida.push_str("];\n");
    let destino = Path::new(&std::env::var("OUT_DIR").unwrap()).join("base_incluida.rs");
    std::fs::File::create(destino).unwrap().write_all(salida.as_bytes()).unwrap();
}
