//! Rust contra Python: las capturas y la base de pruebas/ las generó `pruebas/generar_casos.py`, con el resultado del
//! motor Python al lado. Rust tiene que dar exactamente lo mismo, campo por campo.

use identificar_equipo::analizador::Analizador;
use identificar_equipo::base::Base;
use identificar_equipo::{carpetas, pcapng, reglas};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

fn pruebas() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/pruebas"))
}

fn volcar(base: &Base) -> Value {
    let n = &base.nombres;
    let mut por_mac = serde_json::Map::new();
    for (k, (a, b, c)) in &n.por_mac {
        por_mac.insert(k.clone(), json!([a, b, c]));
    }
    let mut por_ip = serde_json::Map::new();
    for (k, (a, b, c)) in &n.por_ip {
        por_ip.insert(k.clone(), json!([a, b, c]));
    }
    let todos: Vec<Value> = n.todos.iter()
        .map(|(ip, e)| json!([ip, e.iter().map(|(a, b, c)| json!([a, b, c])).collect::<Vec<_>>()])).collect();
    let grabadores: Vec<Value> = base.grabadores.iter().map(|(ip, c)| json!([ip, c])).collect();
    json!({"por_mac": por_mac, "por_ip": por_ip, "todos": todos, "grabadores": grabadores})
}

fn comparar_base(carpeta: &Path, esperado: &Path) {
    let rust = volcar(&Base::cargar(carpeta));
    let python: Value = serde_json::from_slice(&std::fs::read(esperado).unwrap()).unwrap();
    for clave in ["por_mac", "por_ip", "todos", "grabadores"] {
        assert_eq!(rust[clave], python[clave], "la base difiere en «{clave}»");
    }
}

#[test]
fn la_base_se_lee_igual_que_en_python() {
    comparar_base(&pruebas().join("base"), &pruebas().join("base_esperada.json"));
}

/// La base real de muestras/, solo si se pasa el volcado de Python por variable de entorno.
#[test]
fn la_base_real_si_esta() {
    if let Ok(esperado) = std::env::var("BASE_REAL_JSON") {
        comparar_base(&Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join("muestras"), Path::new(&esperado));
    }
}

#[test]
fn cada_captura_da_lo_mismo_que_en_python() {
    let base = Arc::new(Base::cargar(&pruebas().join("base")));
    let oui = Arc::new(carpetas::cargar_oui());
    let mut capturas: Vec<_> = std::fs::read_dir(pruebas().join("casos")).unwrap()
        .filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "pcapng")).collect();
    capturas.sort();
    assert!(capturas.len() >= 20, "faltan casos: correr python rust/pruebas/generar_casos.py");
    let mut fallas = Vec::new();
    for ruta in &capturas {
        let nombre = ruta.file_name().unwrap().to_string_lossy().into_owned();
        let mac_propia = nombre.split("notebook-").nth(1).map(|m| reglas::normalizar_mac(&m[..12])).unwrap_or_default();
        let mut a = Analizador::new(&mac_propia, oui.clone(), Some(base.clone()), None);
        for (trama, momento) in pcapng::leer(ruta).unwrap() {
            a.procesar(&trama, momento);
        }
        let rust = serde_json::to_value(a.resultado()).unwrap();
        let python: Value = serde_json::from_slice(&std::fs::read(ruta.with_extension("json")).unwrap()).unwrap();
        for (clave, esperado) in python.as_object().unwrap() {
            if rust.get(clave) != Some(esperado) {
                fallas.push(format!("{nombre} · {clave}\n   Python: {esperado}\n   Rust:   {}", rust.get(clave).unwrap_or(&Value::Null)));
            }
        }
    }
    assert!(fallas.is_empty(), "{} diferencias:\n{}", fallas.len(), fallas.join("\n"));
}

/// Con la base real y una captura real del proyecto: solo si se pasan por variables de entorno (no van en las pruebas
/// guardadas, porque tienen datos de la red).
#[test]
fn captura_real_si_esta() {
    let proyecto = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let Ok(esperado) = std::env::var("CAPTURA_REAL_JSON") else { return };
    let ruta = std::env::var("CAPTURA_REAL").unwrap();
    let base = Arc::new(Base::cargar(&proyecto.join("muestras")));
    let mut a = Analizador::new(&reglas::normalizar_mac(&ruta.split("notebook-").nth(1).unwrap()[..12]),
                                Arc::new(carpetas::cargar_oui()), Some(base), None);
    for (trama, momento) in pcapng::leer(Path::new(&ruta)).unwrap() {
        a.procesar(&trama, momento);
    }
    let rust = serde_json::to_value(a.resultado()).unwrap();
    let python: Value = serde_json::from_str(&std::fs::read_to_string(esperado).unwrap()).unwrap();
    for (clave, valor) in python.as_object().unwrap() {
        assert_eq!(rust.get(clave), Some(valor), "captura real · {clave}");
    }
}
