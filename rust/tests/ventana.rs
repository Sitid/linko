//! Las pestañas Switch y Rack sin pantalla: egui corre los cuadros en memoria y el mouse y el teclado son eventos
//! armados. Prueba el camino completo de la ventana (dibujo + clics + modelo + guardado), no solo el modelo.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use identificar_equipo::modelo::*;
use identificar_equipo::ui::{rack, switch, Dialogo};
use std::path::PathBuf;

struct Banco {
    ctx: egui::Context,
    t: f64,
}

impl Banco {
    fn new() -> Banco {
        Banco { ctx: egui::Context::default(), t: 1.0 }
    }

    fn cuadro(&mut self, eventos: Vec<Event>, mut dibujar: impl FnMut(&mut egui::Ui)) {
        self.t += 0.6; // lejos entre sí: dos clics no cuentan como doble clic
        let entrada = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 900.0))), events: eventos,
                                 time: Some(self.t), ..Default::default() };
        let mut salida = self.ctx.run_ui(entrada, |ui| {
            egui::CentralPanel::default_margins().show(ui, |ui| dibujar(ui));
        });
        salida.textures_delta.clear(); // sin pantalla no hay quien suba las texturas
    }

    fn clic(&mut self, pos: Pos2, boton: PointerButton, dibujar: &mut impl FnMut(&mut egui::Ui)) {
        let apretar = |pressed| Event::PointerButton { pos, button: boton, pressed, modifiers: Modifiers::default() };
        self.cuadro(vec![Event::PointerMoved(pos)], &mut *dibujar);
        self.cuadro(vec![apretar(true)], &mut *dibujar);
        self.cuadro(vec![apretar(false)], &mut *dibujar);
        self.cuadro(vec![], &mut *dibujar);
    }
}

fn carpeta(nombre: &str) -> PathBuf {
    let c = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(nombre);
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(&c).unwrap();
    c
}

#[test]
fn rack_con_el_mouse_cables_supr_y_arrastre() {
    let c = carpeta("ventana-rack");
    let mut t = Taller::cargar(&c);
    let a = t.crear_switch("SW-A", 24, 4, SWITCH_T);
    let b = t.crear_switch("SW-B", 24, 4, SWITCH_T);
    t.crear_rack("R");
    t.agregar("R", &a);
    t.agregar("R", &b);
    let mut est = rack::EstadoRack::default();
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    let mut abrir = None;
    let mut dibujar = |ui: &mut egui::Ui| {
        if let Some(id) = rack::panel(ui, &mut est, &mut t, &mut dialogo, &c) {
            abrir = Some(id);
        }
    };
    banco.cuadro(vec![], &mut dibujar);
    drop(dibujar);

    // un clic en SFP 25 de SW-A y otro en SFP 26 de SW-B: cable tendido, y los dos quedan como uplink
    let pa = est.centro(&a, -1).expect("se dibujó el SFP 25 de SW-A");
    let mut dibujar = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    banco.clic(pa, PointerButton::Primary, &mut dibujar);
    drop(dibujar);
    assert_eq!(est.origen(), Some(&(a.clone(), -1)), "el primer clic empieza el cable");
    let pb = est.centro(&b, -2).unwrap();
    let mut dibujar = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    banco.clic(pb, PointerButton::Primary, &mut dibujar);
    drop(dibujar);
    assert_eq!(t.rack("R").unwrap().cables, vec![Cable(a.clone(), -1, b.clone(), -2)]);
    assert_eq!(t.switch(&a).unwrap().puertos[&-1].nombre, "SW-B (26)");

    // clic en un puerto con cable: lo marca; Supr lo quita
    let mut dibujar = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    banco.clic(pa, PointerButton::Primary, &mut dibujar);
    banco.cuadro(vec![Event::Key { key: Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::default() }],
                 &mut dibujar);
    drop(dibujar);
    assert!(t.rack("R").unwrap().cables.is_empty(), "Supr quita el cable marcado");
    assert!(!t.switch(&a).unwrap().puertos.contains_key(&-1), "y el uplink automático");

    // arrastrar SW-B (unidad 2) dos unidades para abajo, agarrándolo por el nombre
    let caja = est.cuerpo(&b).unwrap();
    let agarre = Pos2::new(caja.left() + caja.width() * 0.08, caja.center().y); // por la placa con el nombre
    let unidad = est.alto_unidad();
    let mut dibujar = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    banco.cuadro(vec![Event::PointerMoved(agarre)], &mut dibujar);
    banco.cuadro(vec![Event::PointerButton { pos: agarre, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }], &mut dibujar);
    for paso in 1..=6 {
        banco.cuadro(vec![Event::PointerMoved(agarre + Vec2::new(0.0, unidad * 2.0 * paso as f32 / 6.0))], &mut dibujar);
    }
    banco.cuadro(vec![Event::PointerButton { pos: agarre + Vec2::new(0.0, unidad * 2.0), button: PointerButton::Primary, pressed: false,
                                             modifiers: Modifiers::default() }], &mut dibujar);
    banco.cuadro(vec![], &mut dibujar);
    drop(dibujar);
    assert_eq!(t.rack("R").unwrap().equipos[&b], 4, "SW-B pasó de la unidad 2 a la 4");
    let guardado = Rack::cargar(&c.join("racks").join("R.json")).unwrap();
    assert_eq!(guardado.equipos[&b], 4, "y quedó guardado");

    // clic derecho en un equipo: el menú no rompe nada; sin diálogos abiertos
    assert!(dialogo.is_none());
    assert!(abrir.is_none());
}

#[test]
fn switch_con_el_mouse_asignar_y_cuadro_del_puerto() {
    let c = carpeta("ventana-switch");
    let mut t = Taller::cargar(&c);
    let sw = t.crear_switch("SW", 48, 4, SWITCH_T);
    t.mostrar(vec![Ficha { clave: "L1".into(), grupo: "Access point".into(), nombre: "AP14".into(), tipo: "AP wifi".into(),
                           ..Default::default() }]);
    let mut est = switch::EstadoSwitch::default();
    est.elegido = Some(sw.clone());
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    let mut dibujar = |ui: &mut egui::Ui| switch::panel(ui, &mut est, &mut t, &mut dialogo, &c);
    banco.cuadro(vec![], &mut dibujar);
    banco.cuadro(vec![], &mut dibujar);
    drop(dibujar);
    let p3 = est.rect(3).expect("se dibujó el puerto 3").center();
    let mut dibujar = |ui: &mut egui::Ui| switch::panel(ui, &mut est, &mut t, &mut dialogo, &c);
    banco.clic(p3, PointerButton::Primary, &mut dibujar);
    for _ in 0..3 {
        banco.cuadro(vec![], &mut dibujar); // termina el vuelo de la ficha y la transición de color
    }
    drop(dibujar);
    assert_eq!(t.switch(&sw).unwrap().puertos[&3].nombre, "AP14", "la ficha marcada quedó en el puerto 3");
    assert!(t.vivas.is_empty());
    let mut dibujar = |ui: &mut egui::Ui| switch::panel(ui, &mut est, &mut t, &mut dialogo, &c);
    banco.clic(p3, PointerButton::Secondary, &mut dibujar);
    drop(dibujar);
    assert!(matches!(dialogo, Some(Dialogo::Puerto { p: 3, ocupado: true, .. })), "clic derecho abre el cuadro del puerto");
}

/// Revisión n.º 1: achicar un switch desde afuera del panel (el diálogo «Achicar», el rack) no se tiene que deshacer.
#[test]
fn achicar_con_el_panel_abierto_no_se_deshace() {
    let c = carpeta("ventana-achicar");
    let mut t = Taller::cargar(&c);
    let sw = t.crear_switch("SW", 48, 4, SWITCH_T);
    t.switch_mut(&sw).unwrap().puertos.insert(40, Ficha { clave: "X".into(), grupo: "Access point".into(), nombre: "AP".into(),
                                                          ..Default::default() });
    let mut est = switch::EstadoSwitch::default();
    est.elegido = Some(sw.clone());
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    let mut dibujar = |ui: &mut egui::Ui| switch::panel(ui, &mut est, &mut t, &mut dialogo, &c);
    banco.cuadro(vec![], &mut dibujar);
    drop(dibujar);
    t.switch_mut(&sw).unwrap().config.insert(40, identificar_equipo::modelo::ConfigPuerto { vlan: Some(10), ..Default::default() });
    t.redimensionar(&sw, 24, 4); // lo que hace «Achicar» después de confirmar
    let mut dibujar = |ui: &mut egui::Ui| switch::panel(ui, &mut est, &mut t, &mut dialogo, &c);
    for _ in 0..3 {
        banco.cuadro(vec![], &mut dibujar);
    }
    drop(dibujar);
    assert_eq!(t.switch(&sw).unwrap().cobre, 24, "el panel no lo vuelve a agrandar");
    assert_eq!(t.bandeja.len(), 1, "lo del puerto 40 quedó en «Sin asignar»");
    assert!(!t.switch(&sw).unwrap().config.contains_key(&40), "la configuración de una boca que ya no existe se va (auditoría 2)");
}

/// Revisión 2.2 n.º 4: renombrar un grupo propio cambia los puertos y «Sin asignar», y queda guardado.
#[test]
fn renombrar_un_grupo_cambia_los_puertos_y_queda_guardado() {
    use identificar_equipo::modelo::{color_grupo, grupos, poner_grupos};
    let c = carpeta("ventana-grupos");
    let mut t = Taller::cargar(&c);
    let sw = t.crear_switch("SW", 24, 4, SWITCH_T);
    t.switch_mut(&sw).unwrap().puertos.insert(3, Ficha { clave: "A".into(), grupo: "Mío".into(), nombre: "PC".into(), ..Default::default() });
    t.guardar_switch(&sw);
    t.bandeja.push(Ficha { clave: "B".into(), grupo: "Mío".into(), nombre: "AP".into(), ..Default::default() });
    t.guardar_bandeja();
    let mut paleta = grupos();
    paleta.push(("Nuevo".into(), 0x123456));
    t.guardar_grupos(paleta, &[("Mío".into(), "Nuevo".into())]);
    poner_grupos(Vec::new());
    let otra = Taller::cargar(&c);
    assert_eq!(otra.switch(&sw).unwrap().puertos[&3].grupo, "Nuevo");
    assert_eq!(otra.bandeja[0].grupo, "Nuevo");
    otra.cargar_grupos();
    assert_eq!(color_grupo("Nuevo"), 0x123456);
    poner_grupos(Vec::new());
}

/// El zoom del rack no inventa un tamaño de letra por cuadro: al volver por los mismos tamaños no se dibujan letras
/// nuevas, y el atlas de letras no se llena (lleno, egui lo borra entero y el zoom va a tirones).
#[test]
fn el_zoom_del_rack_reusa_las_letras() {
    let c = carpeta("ventana-zoom");
    let mut t = Taller::cargar(&c);
    t.crear_rack("R");
    for i in 0..4 {
        let id = t.crear_switch(&format!("SW-PISO-{i}"), 48, 4, SWITCH_T);
        t.agregar("R", &id);
        for p in 1..=48 {
            t.poner(&id, p, &[("nombre", format!("Cámara pasillo norte {p}"))]);
        }
    }
    let ctx = egui::Context::default();
    let (mut est, mut dialogo, mut reloj) = (rack::EstadoRack::default(), None::<Dialogo>, 1.0);
    let centro = Pos2::new(550.0, 450.0);
    // devuelve cuánta textura de letras subió el cuadro
    let mut cuadro = |eventos: Vec<Event>| -> usize {
        reloj += 1.0 / 60.0;
        let entrada = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 900.0))), events: eventos,
                                 time: Some(reloj), ..Default::default() };
        let mut salida = ctx.run_ui(entrada, |ui| {
            egui::CentralPanel::default_margins().show(ui, |ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); });
        });
        let subido = salida.textures_delta.set.iter().flat_map(|(_, v)| v.iter()).map(|d| d.image.width() * d.image.height()).sum();
        salida.textures_delta.clear();
        subido
    };
    cuadro(vec![Event::PointerMoved(centro)]);
    let ida: usize = (0..60).map(|_| cuadro(vec![Event::PointerMoved(centro), Event::Zoom(1.04)])).sum();
    let vuelta: usize = (0..60).map(|_| cuadro(vec![Event::PointerMoved(centro), Event::Zoom(1.0 / 1.04)])).sum();
    // sin redondear, la vuelta subía casi lo mismo que la ida (6,3 MB contra 7,6); ahora solo lo que no se había visto
    assert!(vuelta * 10 < ida, "al alejar pasa por los mismos tamaños y no dibuja las letras de nuevo: ida {ida}, vuelta {vuelta}");
    assert!(ctx.fonts(|f| f.font_atlas_fill_ratio()) < 0.3, "el atlas de letras no se llena");
}
