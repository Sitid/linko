//! Captura de verdad con Npcap, solo escuchando (no transmite: ni SADP ni ARP). Solo corre con CAPTURA_REAL=1:
//!   set CAPTURA_REAL=1 && cargo test --test captura_real -- --nocapture
//! Escucha 35 s la primera placa cableada con link, guarda la captura en la carpeta temporal de la prueba, y la vuelve a
//! leer con el lector de .pcapng para ver que tiene las mismas tramas.

use identificar_equipo::escucha::Escucha;
use identificar_equipo::{analizador, base, carpetas, npcap, pcapng, red};
use std::sync::Arc;

#[test]
fn escucha_una_placa_real() {
    if std::env::var("CAPTURA_REAL").is_err() {
        return;
    }
    let dispositivos = npcap::dispositivos();
    assert!(!dispositivos.is_empty(), "Npcap no devolvió placas");
    let placa = red::placas(&dispositivos).into_iter()
        .find(|p| !p.secundaria && red::estado_enlace(p).0 == Some(true)).expect("una placa cableada con link");
    eprintln!("placa: {}", placa.texto());
    let carpeta = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("captura-real");
    let _ = std::fs::remove_dir_all(&carpeta);
    let oui = Arc::new(carpetas::cargar_oui());
    let escucha = Escucha::abrir(placa.clone(), Some(Arc::new(base::Base::default())), oui.clone(), carpeta.clone()).unwrap();
    escucha.estado().arp_automatico = false;
    std::thread::sleep(std::time::Duration::from_secs(35));
    let t = escucha.tic(false); // sin consultar: no manda nada
    eprintln!("{}\n{} equipos · enviados: {:?}", t.r.linea, t.r.equipos, t.enviados);
    assert!(t.error_captura.is_none(), "{:?}", t.error_captura);
    assert!(t.enviados.is_empty(), "no tenía que transmitir nada");
    assert!(t.r.equipos > 0, "en 35 s tendría que haber hablado algún equipo");
    let lecturas = escucha.detener();
    let ruta = lecturas.iter().find_map(|l| l.ruta.clone()).expect("se guardó la captura");
    let tramas = pcapng::leer(&ruta).unwrap();
    let mut a = analizador::Analizador::new(&placa.mac, oui, None, None);
    for (trama, momento) in &tramas {
        a.procesar(trama, *momento);
    }
    assert_eq!(a.resultado().equipos, t.r.equipos, "releer la captura da los mismos equipos");
    eprintln!("captura: {} ({} tramas)", ruta.display(), tramas.len());
}
