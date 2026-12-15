//! Linko (antes «Identificar equipo 2»): qué hay en la punta de un cable, y en qué puerto de qué switch y rack va.
//!
//! Sin argumentos abre la ventana. Por terminal:
//!   Linko --analizar <captura.pcapng> [--base <carpeta>] [--json]   reanaliza una captura guardada

#![cfg_attr(not(test), windows_subsystem = "windows")]

use identificar_equipo::{analizador, base, carpetas, pcapng, reglas};

use std::path::PathBuf;
use std::sync::Arc;

/// Lo mismo que `python captura_equipo.py <archivo>`: el resultado de una captura guardada.
fn analizar(argumentos: &[String]) -> Result<String, String> {
    let ruta = argumentos.iter().skip_while(|a| *a != "--analizar").nth(1).ok_or("falta la captura")?;
    let carpeta_base = argumentos.iter().skip_while(|a| *a != "--base").nth(1).map(PathBuf::from)
        .unwrap_or_else(|| carpetas::carpetas().base.clone());
    let base = Arc::new(base::Base::cargar(&carpeta_base));
    let oui = Arc::new(carpetas::cargar_oui());
    let nombre = std::path::Path::new(ruta).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mac_propia = regex::Regex::new(r"notebook-([0-9a-fA-F]{12})").unwrap().captures(&nombre)
        .map(|m| reglas::normalizar_mac(&m[1])).unwrap_or_default();
    let mut a = analizador::Analizador::new(&mac_propia, oui, Some(base), None);
    for (trama, momento) in pcapng::leer(std::path::Path::new(ruta))? {
        a.procesar(&trama, momento);
    }
    let r = a.resultado();
    if argumentos.iter().any(|a| a == "--json") {
        return serde_json::to_string(&r).map_err(|e| e.to_string());
    }
    let mut salida = if r.linea.is_empty() { "Ningún equipo mandó nada.".to_string() } else { r.linea.clone() };
    for aviso in &r.avisos {
        salida.push_str(&format!("\n  ! {aviso}"));
    }
    salida.push_str("\n\n");
    salida.push_str(&r.detalle.join("\n"));
    Ok(salida)
}

fn main() {
    let argumentos: Vec<String> = std::env::args().collect();
    if argumentos.iter().any(|a| a == "--analizar") {
        // sin consola propia (subsistema windows): se escribe en la del que llamó, si hay
        unsafe { windows_sys::Win32::System::Console::AttachConsole(u32::MAX) }; // ATTACH_PARENT_PROCESS
        match analizar(&argumentos) {
            Ok(texto) => println!("{texto}"),
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // mejora 8: una sola copia abierta (dos copias guardando los mismos archivos se pisan)
    if !identificar_equipo::red::primera_copia() {
        identificar_equipo::red::cartel("Linko",
            "Ya hay otra copia de Linko abierta.\n\nUsá esa: si se abren dos, la que guarda última borra lo que cargó la otra.");
        return;
    }
    if let Err(e) = identificar_equipo::ui::ejecutar() {
        identificar_equipo::red::cartel("Linko", &format!("No pude abrir la ventana: {e}"));
    }
}
