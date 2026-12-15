//! Los Excel de Rust contra los de Python: arma un rack de prueba con el modelo de Rust, exporta el switch y el rack,
//! y `pruebas/comparar_excel.py` genera los mismos con vista_switch.py / vista_rack.py y compara celda por celda
//! (texto, color, negrita, celdas combinadas, impresión). Si no hay Python, la comparación se saltea y lo avisa.

use identificar_equipo::excel;
use identificar_equipo::modelo::*;
use std::path::PathBuf;

#[test]
fn excel_igual_que_python() {
    let carpeta = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("excel");
    let _ = std::fs::remove_dir_all(&carpeta);
    std::fs::create_dir_all(&carpeta).unwrap();
    let mut t = Taller::cargar(&carpeta);
    let a = t.crear_switch("SW-A", 24, 4, SWITCH_T);
    let b = t.crear_switch("SW-B", 48, 4, SWITCH_T);
    let p = t.crear_switch("Patchera 1", 30, 0, PATCHERA);
    let ficha = |grupo: &str, nombre: &str, ip: &str| Ficha { clave: format!("X{nombre}"), grupo: grupo.into(), nombre: nombre.into(),
                                                             ip: ip.into(), fecha: "2026-12-13 10:00".into(), ..Default::default() };
    for (puerto, f) in [(1, ficha("Servidores / almacenamiento", "SRV-FILE", "")), (3, ficha("Access point", "AP14", "10.0.0.14")),
                        (5, ficha("CCTV / cámaras", "Cámara portón", "192.168.20.205")), (8, ficha("Datos / estaciones", "=1+1", ""))] {
        t.switch_mut(&a).unwrap().puertos.insert(puerto, f);
    }
    t.switch_mut(&b).unwrap().puertos.insert(2, ficha("Relojes biométricos", "Reloj comedor", ""));
    t.switch_mut(&b).unwrap().puertos.insert(7, ficha("Telefonía", "Teléfono 204", ""));
    t.crear_rack("Rack Prueba");
    for id in [&p, &a, &b] {
        t.agregar("Rack Prueba", id);
    }
    t.cambiar_unidades("Rack Prueba", 8).unwrap();
    t.conectar("Rack Prueba", (&a, -1), (&b, -2)).unwrap();
    t.conectar("Rack Prueba", (&p, 5), (&a, 3)).unwrap();
    t.conectar("Rack Prueba", (&p, 26), (&b, 30)).unwrap();
    for id in [&a, &b, &p] {
        t.guardar_switch(id);
    }
    assert!(t.error_guardado().is_none());
    excel::exportar_switch(t.switch(&a).unwrap(), &carpeta.join("rust_switch.xlsx")).unwrap();
    excel::exportar_switch(t.switch(&p).unwrap(), &carpeta.join("rust_patchera.xlsx")).unwrap();
    excel::exportar_rack(t.rack("Rack Prueba").unwrap(), &t.por_id(), &carpeta.join("rust_rack.xlsx")).unwrap();

    // la versión Python de referencia (../Viejo) no viaja con el repositorio: sin ella no hay contra qué comparar
    if !PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("Viejo").join("vista_switch.py").exists() {
        eprintln!("sin la versión Python: no se comparan los Excel");
        return;
    }
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("pruebas").join("comparar_excel.py");
    let salida = match std::process::Command::new("python").arg(&script).arg(&carpeta).output() {
        Ok(s) => s,
        Err(_) => {
            eprintln!("sin Python: no se comparan los Excel");
            return;
        }
    };
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned() + &String::from_utf8_lossy(&salida.stderr);
    assert!(salida.status.success(), "los Excel difieren:\n{texto}");
    assert!(texto.contains("iguales"), "{texto}");
}
