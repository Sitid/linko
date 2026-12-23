//! Las pestañas Switch y Rack sin pantalla: egui corre los cuadros en memoria y el mouse y el teclado son eventos
//! armados. Prueba el camino completo de la ventana (dibujo + clics + modelo + guardado), no solo el modelo.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use identificar_equipo::modelo::*;
use identificar_equipo::ui::{rack, switch, Dialogo};
use std::path::PathBuf;

struct Banco {
    ctx: egui::Context,
    t: f64,
    tam: Vec2,
    /// los textos que se vieron en el último cuadro y dónde
    textos: Vec<(String, Pos2)>,
}

fn textos(forma: &egui::Shape, visible: Rect, van: &mut Vec<(String, Pos2)>) {
    match forma {
        egui::Shape::Vec(v) => v.iter().for_each(|f| textos(f, visible, van)),
        egui::Shape::Text(t) if visible.contains(t.visual_bounding_rect().center()) => van.push((t.galley.text().to_string(), t.visual_bounding_rect().center())),
        _ => {}
    }
}

impl Banco {
    fn new() -> Banco {
        Banco { ctx: egui::Context::default(), t: 1.0, tam: Vec2::new(1100.0, 900.0), textos: Vec::new() }
    }

    fn cuadro(&mut self, eventos: Vec<Event>, mut dibujar: impl FnMut(&mut egui::Ui)) {
        self.t += 0.6; // lejos entre sí: dos clics no cuentan como doble clic
        let entrada = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.tam)), events: eventos,
                                 time: Some(self.t), ..Default::default() };
        let mut salida = self.ctx.run_ui(entrada, |ui| {
            egui::CentralPanel::default_margins().show(ui, |ui| dibujar(ui));
        });
        salida.textures_delta.clear(); // sin pantalla no hay quien suba las texturas
        self.textos.clear();
        for f in &salida.shapes {
            textos(&f.shape, f.clip_rect, &mut self.textos);
        }
    }

    /// Clic en el primer botón, casilla o solapa que diga eso.
    fn tocar(&mut self, texto: &str, dibujar: &mut impl FnMut(&mut egui::Ui)) {
        self.cuadro(vec![], &mut *dibujar);
        let pos = self.textos.iter().find(|(t, _)| t == texto).unwrap_or_else(|| panic!("no se ve «{texto}»: {:?}", self.textos)).1;
        self.clic(pos, PointerButton::Primary, dibujar);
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

/// El mismo rack en 3D: los puertos dibujados en perspectiva se cablean con el mouse, el catálogo pone el equipo en la
/// unidad elegida, arrastrar gira en vez de mover equipos, y Ctrl+Z deshace.
#[test]
fn rack_en_3d_con_el_mouse_catalogo_y_deshacer() {
    let c = carpeta("ventana-3d");
    let mut t = Taller::cargar(&c);
    let a = t.crear_switch("SW-A", 24, 4, SWITCH_T);
    let b = t.crear_switch("SW-B", 24, 4, SWITCH_T);
    t.crear_rack("R");
    t.agregar("R", &a);
    t.agregar("R", &b);
    let mut est = rack::EstadoRack::default();
    est.tres_d = true;
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    macro_rules! con { ($banco:ident, $d:ident => $($que:tt)*) => {{
        let mut $d = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
        $($que)*
    }}}
    let tecla = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    con!(banco, d => banco.cuadro(vec![], &mut d); banco.cuadro(vec![], &mut d););

    let pa = est.centro(&a, 3).expect("se ve el puerto 3 de SW-A");
    con!(banco, d => banco.clic(pa, PointerButton::Primary, &mut d););
    let pb = est.centro(&b, 7).unwrap();
    con!(banco, d => banco.clic(pb, PointerButton::Primary, &mut d););
    assert_eq!(t.rack("R").unwrap().cables, vec![Cable(a.clone(), 3, b.clone(), 7)]);

    // girar no mueve el equipo que quedó bajo el mouse
    let (antes, agarre) = (t.rack("R").unwrap().equipos.clone(), est.cuerpo(&b).unwrap().center());
    let boton = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::default() };
    con!(banco, d =>
        banco.cuadro(vec![Event::PointerMoved(agarre)], &mut d);
        banco.cuadro(vec![boton(agarre, true)], &mut d);
        for i in 1..=5 { banco.cuadro(vec![Event::PointerMoved(agarre + Vec2::new(12.0 * i as f32, 0.0))], &mut d); }
        banco.cuadro(vec![boton(agarre + Vec2::new(60.0, 0.0), false)], &mut d);
        banco.cuadro(vec![], &mut d););
    assert_eq!(t.rack("R").unwrap().equipos, antes);
    assert!(est.centro(&b, 7).unwrap().distance(pb) > 3.0, "el rack giró");

    // unidad 6 y después un modelo del catálogo
    let hueco = est.hueco(6).expect("se ve la unidad 6 vacía");
    con!(banco, d => banco.clic(hueco, PointerButton::Primary, &mut d););
    con!(banco, d => banco.tocar("Aruba CX 4100i 12G PoE4", &mut d););
    let r = t.rack("R").unwrap();
    let nuevo = r.equipos.iter().find(|(id, _)| **id != a && **id != b).expect("el catálogo puso un equipo");
    assert_eq!(*nuevo.1, 6, "en la unidad elegida");
    assert!(t.switch(nuevo.0).unwrap().del_catalogo().is_some());

    // deshacer: primero sale el equipo, después el cable; rehacer lo tiende de nuevo
    con!(banco, d => banco.cuadro(vec![tecla(Key::Z, Modifiers::COMMAND)], &mut d); banco.cuadro(vec![], &mut d););
    assert_eq!(t.rack("R").unwrap().equipos.len(), 2);
    con!(banco, d => banco.cuadro(vec![tecla(Key::Z, Modifiers::COMMAND)], &mut d); banco.cuadro(vec![], &mut d););
    assert!(t.rack("R").unwrap().cables.is_empty());
    con!(banco, d => banco.cuadro(vec![tecla(Key::Y, Modifiers::COMMAND)], &mut d); banco.cuadro(vec![], &mut d););
    assert_eq!(t.rack("R").unwrap().cables.len(), 1);

    // deshacer las unidades: el número de la barra no las vuelve a poner
    est.ed_unidades = 20;
    con!(banco, d => banco.cuadro(vec![], &mut d););
    assert_eq!(t.rack("R").unwrap().unidades, 20);
    con!(banco, d => banco.cuadro(vec![], &mut d); banco.cuadro(vec![tecla(Key::Z, Modifiers::COMMAND)], &mut d); banco.cuadro(vec![], &mut d); banco.cuadro(vec![], &mut d););
    assert_eq!(t.rack("R").unwrap().unidades, 12);
}

/// Elegir otro rack en la lista no le pone las unidades del que se estaba viendo.
#[test]
fn elegir_otro_rack_no_le_cambia_las_unidades() {
    let c = carpeta("ventana-unidades");
    let mut t = Taller::cargar(&c);
    t.crear_rack("Chico");
    t.crear_rack("Grande");
    t.cambiar_unidades("Grande", 42).unwrap();
    let mut est = rack::EstadoRack::default();
    est.elegido = Some("Grande".into());
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    let mut dibujar = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    banco.tocar("Grande", &mut dibujar);
    banco.tocar("Chico", &mut dibujar);
    drop(dibujar);
    assert_eq!(est.elegido.as_deref(), Some("Chico"));
    assert_eq!((t.rack("Chico").unwrap().unidades, t.rack("Grande").unwrap().unidades), (12, 42));
}

/// El número de una VLAN se cambia recién al terminar de escribirlo, con los puertos que la tenían; uno repetido se rechaza.
#[test]
fn cambiar_el_numero_de_una_vlan_escribiendo() {
    use identificar_equipo::plan_red::{Manual, PlanRed};
    let c = carpeta("ventana-vlan");
    let mut t = Taller::cargar(&c);
    t.crear_rack("R");
    let a = t.crear_switch("SW-A", 24, 4, SWITCH_T);
    t.agregar("R", &a);
    t.plan.vlans = PlanRed::de_ejemplo();
    t.plan.puertos.entry(a.clone()).or_default().extend([(4, Manual::Vlan(20)), (5, Manual::Vlan(30))]);
    let mut est = rack::EstadoRack::default();
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    banco.tam = Vec2::new(1500.0, 1300.0);
    let enter = Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::default() };
    macro_rules! escribir { ($numero:expr, $letras:expr) => {{
        let mut d = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
        banco.tocar($numero, &mut d);
        for x in $letras { banco.cuadro(vec![Event::Text(x.to_string())], &mut d); }
        banco.cuadro(vec![enter.clone()], &mut d);
        banco.cuadro(vec![], &mut d);
        banco.cuadro(vec![], &mut d);
    }}}
    {
        let mut d = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
        banco.tocar("Red", &mut d);
    }
    escribir!("20", ["3", "0", "1"]); // a mitad de camino dice 30, que es otra
    let ids: Vec<u16> = t.plan.vlans.iter().map(|v| v.id).collect();
    assert_eq!(ids, [10, 301, 30, 40, 50, 60, 999]);
    assert_eq!((t.plan.puertos[&a][&4], t.plan.puertos[&a][&5]), (Manual::Vlan(301), Manual::Vlan(30)));
    assert_eq!(Taller::cargar(&c).plan, t.plan, "quedó guardado");
    assert!(dialogo.is_none());
    escribir!("301", ["4", "0"]);
    assert_eq!(t.plan.vlans[1].id, 301, "la 40 ya está: no cambia");
    assert!(dialogo.is_some(), "y avisa");
}

/// Lo de diseñar el rack, tocando los botones por su nombre: enchufar, el plan de VLAN, los precios, el optimizador, el
/// modo instalador y dar vuelta un equipo. Cada cambio queda guardado y Ctrl+Z deshace los del rack.
#[test]
fn energia_red_optimizar_instalar_y_atras_por_sus_botones() {
    use identificar_equipo::catalogo::buscar;
    let c = carpeta("ventana-plan");
    let mut t = Taller::cargar(&c);
    t.crear_rack("R");
    t.cambiar_unidades("R", 42).unwrap();
    let sw = t.agregar_modelo_en("R", buscar("Aruba CX 6200F 48G PoE4").unwrap(), Some(1), false).unwrap();
    let srv = t.agregar_modelo_en("R", buscar("Dell PowerEdge R650").unwrap(), Some(40), false).unwrap();
    for _ in 0..2 {
        t.agregar_modelo_en("R", buscar("Genérico Vertical 24 tomas 16A").unwrap(), None, false).unwrap();
    }
    t.conectar("R", (&sw, 1), (&srv, 1)).unwrap();
    let mut est = rack::EstadoRack::default();
    let mut dialogo: Option<Dialogo> = None;
    let mut banco = Banco::new();
    banco.tam = Vec2::new(1500.0, 1300.0);
    macro_rules! tocar { ($($que:expr),+) => {{
        let mut d = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
        $(banco.tocar($que, &mut d);)+
    }}}

    tocar!("Enchufar solo", "Energía");
    let r = t.rack("R").unwrap();
    assert_eq!(r.energia.len(), 3, "el switch por una fuente y el servidor por las dos");
    assert!(banco.textos.iter().any(|(s, _)| s.contains("alimentación B")), "el panel muestra las dos alimentaciones");
    let mut d = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    banco.cuadro(vec![Event::Key { key: Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }], &mut d);
    banco.cuadro(vec![], &mut d);
    drop(d);
    assert!(t.rack("R").unwrap().energia.is_empty(), "Ctrl+Z los saca");

    tocar!("Red", "Un plan de ejemplo", "Direcciones de gestión", "Repartir IP");
    assert!(t.plan.vlans.len() > 3 && t.plan.ips.contains_key(&sw), "plan de VLAN e IP del switch: {:?}", t.plan);

    let antes = t.rack("R").unwrap().equipos.clone();
    tocar!("Optimizar", "Todo arriba", "Buscar");
    assert_eq!(t.rack("R").unwrap().equipos, antes, "buscar no mueve nada");
    tocar!("Aplicar");
    assert!(t.rack("R").unwrap().equipos[&srv] < 5, "el servidor subió al lado del switch");

    tocar!("Instalar");
    let casilla = banco.textos.iter().find(|(s, _)| s.starts_with("Nivelar")).expect("el primer paso").1;
    let izquierda = banco.textos.iter().find(|(s, _)| s.starts_with("0 de ")).expect("la cuenta de pasos").1;
    let mut d = |ui: &mut egui::Ui| { rack::panel(ui, &mut est, &mut t, &mut dialogo, &c); };
    let mut x = izquierda.x - 60.0;
    while !banco.textos.iter().any(|(s, _)| s.starts_with("1 de ")) && x < casilla.x {
        banco.clic(Pos2::new(x, casilla.y), PointerButton::Primary, &mut d);
        x += 8.0;
    }
    drop(d);
    assert_eq!(t.rack("R").unwrap().hecho.len(), 1, "el paso quedó marcado");

    est.marcar_equipo(&srv);
    tocar!("Equipo", "Pasar atrás");
    assert!(t.rack("R").unwrap().atras.contains(&srv), "el servidor quedó en los parantes de atrás");
    assert!(dialogo.is_none());

    let otra = Taller::cargar(&c);
    assert_eq!(otra.rack("R"), t.rack("R"), "el rack quedó guardado");
    assert_eq!(otra.plan, t.plan, "y el plan");
}
