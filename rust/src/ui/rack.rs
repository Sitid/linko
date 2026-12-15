//! Pestaña «Rack»: el rack dibujado como es (parantes con agujeros, equipos con su frente, cables que cuelgan), en un
//! lienzo con zoom y desplazamiento suaves: al abrir se ve entero (y se reajusta con la ventana mientras no se haga
//! zoom). Ctrl+rueda acerca hacia el mouse, la rueda desplaza, arrastrar el fondo (o con el botón del medio) mueve la
//! vista; F ajusta, + y − acercan y alejan. Los equipos se arrastran a otra unidad (se marca dónde van a quedar) y los
//! cables se tienden con un clic en cada punta. Lo señalado en «Switch» se resalta acá, y al revés.

use super::comun::*;
use super::{dibujo, Dialogo};
use crate::modelo::*;
use egui::epaint::CubicBezierShape;
use egui::{Color32, Key, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use std::collections::HashMap;

const CABLE: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
/// Medidas del mundo (en «puntos de rack»): una unidad de 89 de alto y equipos de 966 de ancho (19" × 1,75").
const ALTO_U: f32 = 89.0;
const ANCHO_EQUIPO: f32 = ALTO_U * dibujo::PROPORCION_1U;
const MARGEN: f32 = 46.0;
const TAPA: f32 = 34.0;

#[derive(Clone, PartialEq)]
enum Objetivo {
    Puerto(String, i32),
    Cable(usize),
    Equipo(String),
}

/// Qué parte del mundo se ve: el punto del centro y el zoom (píxeles por punto de rack).
#[derive(Clone, Copy, PartialEq)]
struct Vista {
    centro: Pos2,
    zoom: f32,
}

#[derive(Default)]
pub struct EstadoRack {
    pub elegido: Option<String>,
    ed_unidades: u32,
    rack_visto: Option<String>,
    origen: Option<(String, i32)>,
    cable_sel: Option<usize>,
    equipo_sel: Option<String>,
    /// equipo que se arrastra y cuánto se movió (en puntos de rack)
    arrastre: Option<(String, f32)>,
    paneo: bool,
    /// equipo -> (desplazamiento con que arranca, momento): vuelve a su lugar con movimiento
    regresos: HashMap<String, (f32, f64)>,
    cable_nuevo: Option<(usize, f64)>,
    menu: Option<Objetivo>,
    vista: Option<Vista>,
    meta: Option<Vista>,
    /// el usuario movió la vista: no se reajusta sola al cambiar el tamaño
    a_mano: bool,
    area_vista: Option<Rect>,
    centros: HashMap<(String, i32), Pos2>,
    cuerpos: HashMap<String, Rect>,
    pub info: String,
}

impl EstadoRack {
    /// El centro de cada puerto en pantalla, en el último cuadro (para las pruebas).
    pub fn centro(&self, id: &str, p: i32) -> Option<Pos2> {
        self.centros.get(&(id.to_string(), p)).copied()
    }

    /// El frente del equipo en pantalla, en el último cuadro (para las pruebas).
    pub fn cuerpo(&self, id: &str) -> Option<Rect> {
        self.cuerpos.get(id).copied()
    }

    /// Cuántos píxeles mide una unidad con el zoom de ahora.
    pub fn alto_unidad(&self) -> f32 {
        self.vista.map(|v| v.zoom * ALTO_U).unwrap_or(ALTO_U)
    }

    pub fn origen(&self) -> Option<&(String, i32)> {
        self.origen.as_ref()
    }

    pub fn marcar_equipo(&mut self, id: &str) {
        self.origen = None;
        self.cable_sel = None;
        self.equipo_sel = Some(id.into());
    }

    fn ajustar(&mut self, area: Rect, alto_mundo: f32) {
        let ancho_mundo = ANCHO_EQUIPO + 2.0 * MARGEN;
        let zoom = (area.width() * 0.97 / ancho_mundo).min(area.height() * 0.97 / alto_mundo).max(0.05);
        self.meta = Some(Vista { centro: Pos2::new(ancho_mundo / 2.0, alto_mundo / 2.0), zoom });
        self.a_mano = false;
    }

    fn zoom_en(&mut self, factor: f32, punto: Pos2) {
        let Some(v) = self.meta.or(self.vista) else { return };
        let zoom = (v.zoom * factor).clamp(0.05, 8.0);
        let Some(area) = self.area_vista else { return };
        let mundo = v.centro + (punto - area.center()) / v.zoom;
        self.meta = Some(Vista { centro: mundo - (punto - area.center()) / zoom, zoom });
        self.a_mano = true;
    }
}

/// Un cable que cuelga: baja por su peso, más cuanto más largo.
fn curva(a: Pos2, b: Pos2, zoom: f32) -> [Pos2; 4] {
    let caida = (18.0 + (a.x - b.x).abs() * 0.12 + (a.y - b.y).abs() * 0.05) * zoom;
    [a, a + Vec2::new(0.0, caida), b + Vec2::new(0.0, caida), b]
}

fn cerca_de_curva(p: [Pos2; 4], punto: Pos2, tolerancia: f32) -> bool {
    (0..=32).any(|i| {
        let t = i as f32 / 32.0;
        let u = 1.0 - t;
        let q = p[0].to_vec2() * u * u * u + p[1].to_vec2() * 3.0 * u * u * t + p[2].to_vec2() * 3.0 * u * t * t + p[3].to_vec2() * t * t * t;
        q.to_pos2().distance(punto) < tolerancia
    })
}

/// Dibuja el rack y atiende el mouse. Devuelve el id de un equipo para abrir en la pestaña «Switch» (doble clic).
pub fn panel(ui: &mut Ui, est: &mut EstadoRack, taller: &mut Taller, dialogo: &mut Option<Dialogo>, campo: &std::path::Path) -> Option<String> {
    let ahora = ui.ctx().input(|i| i.time);
    let mut abrir_en_switch = None;
    if est.elegido.as_ref().is_some_and(|n| taller.rack(n).is_none()) {
        est.elegido = None;
    }
    if est.elegido.is_none() {
        est.elegido = taller.racks.first().map(|r| r.nombre.clone());
    }
    if est.rack_visto != est.elegido {
        // otro rack: se desmarca todo y se ve entero (solo en este caso: mejora 14)
        est.rack_visto = est.elegido.clone();
        est.arrastre = None;
        est.paneo = false;
        est.origen = None;
        est.cable_sel = None;
        est.equipo_sel = None;
        est.ed_unidades = 0;
        est.vista = None;
        est.meta = None;
        est.a_mano = false;
    }

    // ---------- barra ----------
    let mut pedir_ajuste = false;
    let mut pedir_zoom = 1.0f32;
    ui.horizontal(|ui| {
        ui.label("Rack:");
        let actual = est.elegido.clone().unwrap_or_default();
        egui::ComboBox::from_id_salt("rack_elegido").selected_text(actual).width(180.0).show_ui(ui, |ui| {
            for r in &taller.racks {
                ui.selectable_value(&mut est.elegido, Some(r.nombre.clone()), &r.nombre);
            }
        });
        if ui.button("Nuevo…").clicked() {
            *dialogo = Some(Dialogo::NombreRack { renombrar: None, nombre: String::new() });
        }
        let hay = est.elegido.clone();
        if ui.add_enabled(hay.is_some(), egui::Button::new("Renombrar…")).clicked() {
            *dialogo = Some(Dialogo::NombreRack { renombrar: hay.clone(), nombre: hay.clone().unwrap_or_default() });
        }
        if ui.add_enabled(hay.is_some(), egui::Button::new("Eliminar")).clicked() {
            *dialogo = Some(Dialogo::EliminarRack(hay.clone().unwrap()));
        }
        if let Some(rack) = hay.as_ref().and_then(|n| taller.rack(n)) {
            ui.add_space(12.0);
            if est.ed_unidades == 0 {
                est.ed_unidades = rack.unidades;
            }
            ui.label("Unidades:");
            let r = ui.add(egui::DragValue::new(&mut est.ed_unidades).range(1..=MAX_UNIDADES));
            if est.ed_unidades != rack.unidades && !r.dragged() && !r.has_focus() {
                let nombre = rack.nombre.clone();
                match taller.cambiar_unidades(&nombre, est.ed_unidades) {
                    Err(ultima) => {
                        est.info = format!("Hay un equipo en la unidad {ultima}: subilo o sacalo antes de achicar el rack.");
                        est.ed_unidades = taller.rack(&nombre).map(|r| r.unidades).unwrap_or(1);
                    }
                    Ok(()) if !est.a_mano => pedir_ajuste = true,
                    Ok(()) => {}
                }
            }
        }
    });
    let hay = est.elegido.clone();
    ui.horizontal(|ui| {
        for (texto, tipo) in [("+ Switch", SWITCH_T), ("+ Patchera", PATCHERA)] {
            if ui.button(texto).clicked() {
                *dialogo = Some(if hay.is_some() {
                    Dialogo::Equipo { tipo: tipo.into(), editar: None, nombre: String::new(),
                                      cobre: 24, sfp: if tipo == PATCHERA { 0 } else { 4 } }
                } else {
                    Dialogo::Mensaje { titulo: "Falta el rack".into(), texto: "Primero creá el rack con «Nuevo…».".into() }
                });
            }
        }
        if ui.add_enabled(hay.is_some(), egui::Button::new("Exportar a Excel")).clicked() {
            exportar(taller, hay.as_deref().unwrap(), dialogo, campo);
        }
        if hay.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.weak(format!("{:.0} %", est.vista.map(|v| v.zoom * 100.0).unwrap_or(100.0)));
            if ui.button("+").on_hover_text("Acercar (+, o Ctrl + rueda)").clicked() {
                pedir_zoom = 1.25;
            }
            if ui.button("−").on_hover_text("Alejar (−, o Ctrl + rueda)").clicked() {
                pedir_zoom = 1.0 / 1.25;
            }
            if ui.button("Ajustar").on_hover_text("Ver el rack entero (F)").clicked() {
                pedir_ajuste = true;
            }
            });
        }
    });

    let Some(nombre_rack) = est.elegido.clone() else {
        ui.add_space(40.0);
        ui.label(egui::RichText::new("Creá el rack con «Nuevo…» y sumale switches y patcheras con los botones de la derecha.").strong());
        return None;
    };
    let rack = taller.rack(&nombre_rack).cloned().unwrap();
    // referencias, no copias: los cambios (foco, teclado, mouse) se aplican al final, cuando ya no se usan
    let por_id: HashMap<String, &Switch> = taller.switches.iter().map(|s| (s.id.clone(), s)).collect();
    let mut nuevo_foco = None;
    let foco = taller.foco.clone();
    let alto_mundo = 2.0 * TAPA + rack.unidades as f32 * ALTO_U;

    // ---------- el lienzo y su vista ----------
    let alto = (ui.available_height() - 22.0).max(120.0);
    let (respuesta, painter) = ui.allocate_painter(Vec2::new(ui.available_width(), alto), Sense::click_and_drag());
    let area = respuesta.rect;
    let painter = painter.with_clip_rect(area);
    let cambio_area = est.area_vista != Some(area);
    est.area_vista = Some(area);
    if est.meta.is_none() || pedir_ajuste || (cambio_area && !est.a_mano) {
        est.ajustar(area, alto_mundo);
    }
    let (zoom_rueda, rueda, dt) = ui.ctx().input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.stable_dt.min(0.1)));
    let puntero = respuesta.hover_pos();
    if let Some(pt) = puntero {
        if zoom_rueda != 1.0 {
            est.zoom_en(zoom_rueda, pt);
        } else if rueda != Vec2::ZERO {
            if let Some(m) = est.meta.as_mut() {
                m.centro -= rueda / m.zoom;
                est.a_mano = true;
            }
        }
    }
    if pedir_zoom != 1.0 {
        est.zoom_en(pedir_zoom, area.center());
    }
    let sin_foco = ui.ctx().memory(|m| m.focused().is_none());
    if sin_foco && dialogo.is_none() && respuesta.hovered() {
        let (f, mas, menos) = ui.ctx().input(|i| (i.key_pressed(Key::F) || i.key_pressed(Key::Num0),
                                                  i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals), i.key_pressed(Key::Minus)));
        if f { est.ajustar(area, alto_mundo); }
        if mas { est.zoom_en(1.25, area.center()); }
        if menos { est.zoom_en(1.0 / 1.25, area.center()); }
    }
    // la vista va hacia la meta suavemente
    let meta = est.meta.unwrap();
    let vista = match est.vista {
        None => meta,
        Some(v) => {
            let t = 1.0 - (-dt * 16.0).exp();
            let nueva = Vista { centro: v.centro.lerp(meta.centro, t), zoom: v.zoom + (meta.zoom - v.zoom) * t };
            if (nueva.zoom - meta.zoom).abs() < 1e-4 && nueva.centro.distance(meta.centro) < 0.05 { meta } else { nueva }
        }
    };
    est.vista = Some(vista);
    if vista != meta {
        ui.ctx().request_repaint();
    }
    let z = vista.zoom;
    let a_pantalla = |m: Pos2| area.center() + (m - vista.centro) * z;
    let rect_pantalla = |r: Rect| Rect::from_min_max(a_pantalla(r.min), a_pantalla(r.max));

    // ---------- el gabinete ----------
    let ancho_mundo = ANCHO_EQUIPO + 2.0 * MARGEN;
    // la mesa: papel cuadriculado que acompaña al zoom (sin pasar de una línea cada 22 px, para que no se empaste)
    painter.rect_filled(area, 0.0, PAPEL_OSCURO);
    let mut paso = 24.0 * z;
    while paso < 22.0 {
        paso *= 2.0;
    }
    let origen = a_pantalla(Pos2::ZERO);
    let primero = |desde: f32, o: f32| desde + (o - desde).rem_euclid(paso);
    let mut x = primero(area.left(), origen.x);
    while x < area.right() {
        painter.vline(painter.round_to_pixel_center(x), area.y_range(), Stroke::new(1.0, LINEA));
        x += paso;
    }
    let mut y = primero(area.top(), origen.y);
    while y < area.bottom() {
        painter.hline(area.x_range(), painter.round_to_pixel_center(y), Stroke::new(1.0, LINEA));
        y += paso;
    }
    let gabinete = rect_pantalla(Rect::from_min_max(Pos2::ZERO, Pos2::new(ancho_mundo, alto_mundo)));
    dibujo::degrade(&painter, gabinete, Color32::from_rgb(0x2a, 0x2f, 0x37), Color32::from_rgb(0x15, 0x18, 0x1d));
    let interior = rect_pantalla(Rect::from_min_max(Pos2::new(MARGEN, TAPA), Pos2::new(ancho_mundo - MARGEN, alto_mundo - TAPA)));
    painter.rect_filled(interior, 0.0, Color32::from_rgb(0x0c, 0x0e, 0x11));
    for x in [MARGEN - 18.0, ancho_mundo - MARGEN] {
        let parante = rect_pantalla(Rect::from_min_max(Pos2::new(x, TAPA), Pos2::new(x + 18.0, alto_mundo - TAPA)));
        dibujo::degrade(&painter, parante, Color32::from_rgb(0x9a, 0xa0, 0xa8), Color32::from_rgb(0x5d, 0x63, 0x6b));
        let agujeros = (z * 6.0 - 1.0).clamp(0.0, 1.0); // aparecen de a poco al acercar
        if agujeros > 0.0 {
            for u in 0..rack.unidades {
                for k in 0..3 {
                    let y = TAPA + u as f32 * ALTO_U + ALTO_U * (0.2 + k as f32 * 0.3);
                    let agujero = rect_pantalla(Rect::from_center_size(Pos2::new(x + 9.0, y), Vec2::splat(6.0)));
                    painter.rect_filled(agujero, 0.5, mezclar(Color32::from_rgb(0x7b, 0x81, 0x89), Color32::from_rgb(0x1b, 0x1e, 0x23), agujeros));
                }
            }
        }
    }
    let rotulo_u = Rotulo::new((ALTO_U * 0.2 * z).min(14.0), true, 6.0);
    for u in 1..=rack.unidades {
        let y = TAPA + (u as f32 - 0.5) * ALTO_U;
        for x in [MARGEN * 0.3, ancho_mundo - MARGEN * 0.3] {
            rotulo_u.dibujar(&painter, a_pantalla(Pos2::new(x, y)), egui::Align2::CENTER_CENTER, &u.to_string(), Color32::from_rgb(0xc3, 0xc8, 0xcf), false);
        }
        if u > 1 {
            let yl = TAPA + (u - 1) as f32 * ALTO_U;
            painter.line_segment([a_pantalla(Pos2::new(MARGEN, yl)), a_pantalla(Pos2::new(ancho_mundo - MARGEN, yl))],
                                 Stroke::new(1.0, Color32::from_rgb(0x1d, 0x21, 0x27)));
        }
    }

    // ---------- equipos ----------
    let mut centros: HashMap<(String, i32), Pos2> = HashMap::new();
    let mut puertos: Vec<(String, i32, Rect)> = Vec::new();
    let mut cuerpos: Vec<(String, Rect)> = Vec::new();
    let mut equipos: Vec<(&String, &u32)> = rack.equipos.iter().collect();
    equipos.sort_by_key(|(id, u)| (est.arrastre.as_ref().is_some_and(|(a, _)| a == *id), **u)); // el arrastrado, arriba de todo
    let pulso = ((ahora * 4.0).sin() * 0.5 + 0.5) as f32;
    let amarillo = mezclar(Color32::from_rgb(0xfd, 0xe0, 0x47), Color32::from_rgb(0xf9, 0x73, 0x16), pulso);
    for (id, u) in equipos {
        let mut dy = 0.0;
        if let Some((a, movido)) = &est.arrastre {
            if a == id {
                dy = *movido;
                // dónde va a quedar
                let destino = ((*u as f32 + movido / ALTO_U).round() as i64).clamp(1, rack.unidades as i64) as f32;
                let hueco = rect_pantalla(Rect::from_min_size(Pos2::new(MARGEN, TAPA + (destino - 1.0) * ALTO_U), Vec2::new(ANCHO_EQUIPO, ALTO_U)));
                painter.rect_filled(hueco, 3.0, Color32::from_rgba_unmultiplied(0x25, 0x63, 0xeb, 50));
                painter.extend(Shape::dashed_line(&[hueco.left_top(), hueco.right_top(), hueco.right_bottom(), hueco.left_bottom(), hueco.left_top()],
                                                  Stroke::new(2.0, Color32::from_rgb(0x60, 0xa5, 0xfa)), 8.0, 5.0));
            }
        }
        if let Some((desde, inicio)) = est.regresos.get(id).copied() {
            let t = suave(((ahora - inicio) / 0.22) as f32);
            if t >= 1.0 { est.regresos.remove(id); } else { dy = desde * (1.0 - t); }
        }
        let mundo = Rect::from_min_size(Pos2::new(MARGEN, TAPA + (*u - 1) as f32 * ALTO_U + 1.0 + dy), Vec2::new(ANCHO_EQUIPO, ALTO_U - 2.0));
        let caja = rect_pantalla(mundo);
        cuerpos.push((id.clone(), caja));
        let Some(sw) = por_id.get(id) else {
            // mejora 1: el archivo no se pudo leer: se muestra y se puede sacar, pero no se borra solo
            painter.rect_filled(caja, 2.0, Color32::from_rgb(0x6b, 0x72, 0x80));
            Rotulo::new((ALTO_U * 0.16 * z).min(14.0), false, 4.0).dibujar(&painter, caja.center(), egui::Align2::CENTER_CENTER,
                &format!("Equipo que no se pudo leer ({id}) · clic derecho: sacarlo del rack"), Color32::WHITE, false);
            continue;
        };
        let ocupado = |p: i32| -> Option<(Color32, String)> {
            let (texto, color) = lo_que_hay(&rack, &por_id, sw, p);
            color.map(|c| (c32(c), texto))
        };
        let bocas = dibujo::equipo(&painter, caja, sw, &ocupado, ahora);
        let resaltado = foco.as_ref().is_some_and(|(f, _)| f == id);
        if est.equipo_sel.as_deref() == Some(id.as_str()) {
            painter.rect_stroke(caja.expand(2.0), 3.0, Stroke::new(3.0, Color32::from_rgb(0x25, 0x63, 0xeb)), StrokeKind::Outside);
        } else if resaltado {
            painter.rect_stroke(caja.expand(2.0), 3.0, Stroke::new(2.5, amarillo), StrokeKind::Outside);
        }
        for (p, r) in bocas {
            if est.origen.as_ref() == Some(&(id.clone(), p)) || (resaltado && foco.as_ref().is_some_and(|(_, fp)| *fp == Some(p))) {
                painter.rect_stroke(r.expand(2.5), 2.0, Stroke::new(2.5, amarillo), StrokeKind::Outside);
            }
            centros.insert((id.clone(), p), r.center());
            puertos.push((id.clone(), p, r));
        }
    }
    est.centros = centros.clone();
    est.cuerpos = cuerpos.iter().cloned().collect();

    // ---------- cables (con sombra; no se dibujan mientras se arrastra un equipo) ----------
    let grosor = (5.0 * z).clamp(1.5, 7.0);
    let mut curvas: Vec<(usize, [Pos2; 4])> = Vec::new();
    if est.arrastre.is_none() {
        for (n, c) in rack.cables.iter().enumerate() {
            let (Some(a), Some(b)) = (centros.get(&(c.0.clone(), c.1)).copied(), centros.get(&(c.2.clone(), c.3)).copied()) else { continue };
            let (sa, sb) = (por_id.get(&c.0), por_id.get(&c.2));
            let color = if sa.zip(sb).is_some_and(|(x, y)| x.tipo == SWITCH_T && y.tipo == SWITCH_T) { c32(color_grupo(UPLINK)) }
                        else { [(sa, c.1), (sb, c.3)].iter().find_map(|(s, p)| s.and_then(|s| s.puertos.get(p)).map(|f| color_de_grupo(&f.grupo))).unwrap_or(CABLE) };
            let mut fin = b;
            if let Some((i, inicio)) = est.cable_nuevo {
                if i == n {
                    let t = suave(((ahora - inicio) / 0.3) as f32);
                    fin = a.lerp(b, t);
                    if t >= 1.0 { est.cable_nuevo = None; }
                }
            }
            let pts = curva(a, fin, z);
            let sombra = pts.map(|p| p + Vec2::new(2.0, 3.0) * z.min(1.5));
            painter.add(CubicBezierShape::from_points_stroke(sombra, false, Color32::TRANSPARENT, Stroke::new(grosor + 1.0, Color32::from_black_alpha(70))));
            if est.cable_sel == Some(n) {
                painter.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(grosor + 5.0, Color32::WHITE)));
            }
            painter.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(grosor, color)));
            painter.add(CubicBezierShape::from_points_stroke(pts.map(|p| p - Vec2::new(0.0, grosor * 0.25)), false, Color32::TRANSPARENT,
                                                             Stroke::new((grosor * 0.25).max(0.6), mezclar(color, Color32::WHITE, 0.45))));
            for punto in [a, fin] {
                painter.rect_filled(Rect::from_center_size(punto, Vec2::splat(grosor * 1.6)), 1.5, mezclar(color, Color32::BLACK, 0.2));
            }
            curvas.push((n, curva(a, b, z)));
        }
    }

    // ---------- qué hay bajo el mouse ----------
    let objetivo_en = |pt: Pos2| -> Option<Objetivo> {
        if let Some((id, p, _)) = puertos.iter().find(|(_, _, r)| r.expand(2.0).contains(pt)) {
            return Some(Objetivo::Puerto(id.clone(), *p));
        }
        if let Some((n, _)) = curvas.iter().rev().find(|(_, c)| cerca_de_curva(*c, pt, grosor.max(5.0))) {
            return Some(Objetivo::Cable(*n));
        }
        cuerpos.iter().rev().find(|(_, r)| r.contains(pt)).map(|(id, _)| Objetivo::Equipo(id.clone()))
    };
    let hover = puntero.and_then(&objetivo_en);
    if let (Some(origen), Some(pt)) = (&est.origen, puntero) {
        if let Some(a) = centros.get(origen) {
            painter.extend(Shape::dashed_line(&[*a, pt], Stroke::new(2.0, Color32::from_rgb(0xf9, 0x73, 0x16)), 6.0, 4.0));
        }
    }
    if let Some(Objetivo::Puerto(id, p)) = &hover {
        if let Some((_, _, r)) = puertos.iter().find(|(i, q, _)| i == id && q == p) {
            painter.rect_stroke(r.expand(2.0), 2.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
        }
    }
    match &hover {
        Some(Objetivo::Puerto(id, p)) => nuevo_foco = Some((id.clone(), Some(*p))),
        Some(Objetivo::Equipo(id)) => nuevo_foco = Some((id.clone(), None)),
        _ => {}
    }
    if est.origen.is_some() || !est.regresos.is_empty() || est.cable_nuevo.is_some() || est.arrastre.is_some() {
        ui.ctx().request_repaint();
    } else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120)); // LEDs de actividad
    }
    match &hover {
        Some(Objetivo::Puerto(..)) | Some(Objetivo::Cable(_)) => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
        Some(Objetivo::Equipo(_)) => ui.ctx().set_cursor_icon(if est.arrastre.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }),
        None if est.paneo => ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing),
        None => {}
    }

    // ---------- mouse ----------
    let mut accion: Option<Box<dyn FnOnce(&mut Taller, &mut EstadoRack, &mut Option<Dialogo>)>> = None;
    if respuesta.drag_started() {
        // se mira dónde se apretó el botón, no dónde está el mouse cuando egui confirma el arrastre (un poco después)
        let apretado = ui.ctx().input(|i| i.pointer.press_origin()).or(respuesta.interact_pointer_pos());
        match apretado.and_then(&objetivo_en) {
            Some(Objetivo::Equipo(id)) if rack.equipos.contains_key(&id) && respuesta.dragged_by(PointerButton::Primary) => {
                est.marcar_equipo(&id);
                est.arrastre = Some((id, 0.0));
            }
            Some(Objetivo::Puerto(..)) | Some(Objetivo::Cable(_)) if respuesta.dragged_by(PointerButton::Primary) => {}
            _ => est.paneo = true, // fondo, o el botón del medio en cualquier lado: mover la vista
        }
    }
    if respuesta.dragged() {
        let d = respuesta.drag_delta();
        if let Some((_, movido)) = &mut est.arrastre {
            *movido += d.y / z;
        } else if est.paneo {
            let nueva = Vista { centro: vista.centro - d / z, zoom: vista.zoom };
            est.vista = Some(nueva);
            est.meta = Some(nueva);
            est.a_mano = true;
        }
    }
    if respuesta.drag_stopped() {
        est.paneo = false;
        if let Some((id, movido, antes)) = est.arrastre.take().and_then(|(id, m)| rack.equipos.get(&id).map(|&u| (id, m, u))) {
            let unidad = ((antes as f32 + movido / ALTO_U).round() as i64).clamp(1, rack.unidades as i64) as u32;
            let falta = movido - (unidad as f32 - antes as f32) * ALTO_U;
            let nombre = nombre_rack.clone();
            accion = Some(Box::new(move |t: &mut Taller, e: &mut EstadoRack, _| {
                let otro = if unidad != antes { t.mover(&nombre, &id, unidad) } else { None };
                e.regresos.insert(id, (falta, ahora));
                if let Some(o) = otro {
                    e.regresos.insert(o, ((unidad as f32 - antes as f32) * ALTO_U, ahora));
                }
            }));
        }
    }
    if respuesta.double_clicked() {
        if let Some(Objetivo::Equipo(id)) = respuesta.interact_pointer_pos().and_then(&objetivo_en) {
            if por_id.contains_key(&id) {
                abrir_en_switch = Some(id);
            }
        }
    } else if respuesta.clicked() {
        let objetivo = respuesta.interact_pointer_pos().and_then(&objetivo_en);
        let nombre = nombre_rack.clone();
        accion = Some(Box::new(move |t: &mut Taller, e: &mut EstadoRack, _| match objetivo {
            Some(Objetivo::Puerto(id, p)) => {
                t.foco = Some((id.clone(), Some(p)));
                t.ir_a = Some(id.clone());
                let cable = t.rack(&nombre).and_then(|r| r.cable_en(&id, p));
                match (&e.origen, cable) {
                    (None, Some(c)) => { e.origen = None; e.equipo_sel = None; e.cable_sel = Some(c); }
                    (None, None) => { e.cable_sel = None; e.equipo_sel = None; e.origen = Some((id, p)); }
                    (Some(o), _) if *o == (id.clone(), p) => e.origen = None,
                    (Some(_), Some(_)) => e.info = "Ese puerto ya tiene un cable: quitalo primero (clic en el cable y Supr).".into(),
                    (Some(o), None) => {
                        let o = o.clone();
                        if let Err(error) = t.conectar(&nombre, (&o.0, o.1), (&id, p)) {
                            e.info = error.into();
                        } else {
                            e.cable_nuevo = t.rack(&nombre).map(|r| (r.cables.len() - 1, ahora));
                        }
                        e.origen = None;
                    }
                }
            }
            Some(Objetivo::Cable(n)) => { e.origen = None; e.equipo_sel = None; e.cable_sel = Some(n); }
            Some(Objetivo::Equipo(id)) => {
                t.foco = Some((id.clone(), None));
                t.ir_a = Some(id.clone());
                e.marcar_equipo(&id);
            }
            None => { e.origen = None; e.cable_sel = None; e.equipo_sel = None; }
        }));
    }
    if respuesta.secondary_clicked() {
        est.menu = respuesta.interact_pointer_pos().and_then(&objetivo_en);
    }
    let menu = est.menu.clone();
    respuesta.context_menu(|ui| {
        let Some(objetivo) = &menu else { ui.close(); return };
        let (cable, equipo) = match objetivo {
            Objetivo::Cable(n) => (Some(*n), None),
            Objetivo::Puerto(id, p) => (rack.cable_en(id, *p), Some(id.clone())),
            Objetivo::Equipo(id) => (None, Some(id.clone())),
        };
        if let Some(n) = cable {
            if ui.button("Quitar el cable").clicked() {
                let nombre = nombre_rack.clone();
                accion = Some(Box::new(move |t, e, _| { t.quitar_cable(&nombre, n); e.cable_sel = None; }));
                ui.close();
            }
        }
        if let Some(id) = equipo {
            if cable.is_some() { ui.separator(); }
            let conocido = por_id.get(&id).map(|s| (*s).clone());
            if let Some(sw) = &conocido {
                if ui.button("Abrir en la pestaña «Switch»").clicked() {
                    abrir_en_switch = Some(id.clone());
                    ui.close();
                }
                if ui.button("Nombre y puertos…").clicked() {
                    *dialogo = Some(Dialogo::Equipo { tipo: sw.tipo.clone(), editar: Some(sw.id.clone()), nombre: sw.nombre.clone(),
                                                      cobre: sw.cobre, sfp: sw.sfp });
                    ui.close();
                }
                ui.separator();
            }
            if ui.button("Sacar del rack").clicked() {
                *dialogo = Some(Dialogo::Sacar { rack: nombre_rack.clone(), id: id.clone() });
                ui.close();
            }
            if conocido.is_some() && ui.button("Eliminar del todo…").clicked() {
                *dialogo = Some(Dialogo::Eliminar { rack: nombre_rack.clone(), id: id.clone() });
                ui.close();
            }
        }
    });

    // ---------- renglón de ayuda ----------
    let texto_info = match &hover {
        Some(Objetivo::Puerto(id, p)) => {
            let sw = por_id.get(id).copied();
            let mut t = match sw {
                Some(sw) => format!("{} · {} {}: {}", sw.nombre, if sw.es_patchera() { "toma" } else { "puerto" }, sw.numero(*p),
                                    match sw.puertos.get(p) {
                                        Some(f) => [f.grupo.clone(), etiqueta(f), f.ip.clone(), f.nota.clone()].into_iter()
                                            .filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
                                        None => "libre".into(),
                                    }),
                None => String::new(),
            };
            if let Some((o, q)) = rack.otra_punta(id, *p) {
                if let Some(otro) = por_id.get(&o) {
                    t.push_str(&format!(" · cable a {} {}", otro.nombre, otro.numero(q)));
                }
            }
            t
        }
        Some(Objetivo::Cable(n)) => rack.cables.get(*n).map(|c| {
            let nombre = |id: &str, p: i32| por_id.get(id).map(|s| format!("{} {}", s.nombre, s.numero(p))).unwrap_or("(no se pudo leer)".into());
            format!("Cable: {} ↔ {} · clic para marcarlo, Supr o clic derecho para quitarlo", nombre(&c.0, c.1), nombre(&c.2, c.3))
        }).unwrap_or_default(),
        _ if est.origen.is_some() => "Ahora clic en el puerto de la otra punta (Esc o clic afuera: cancelar).".into(),
        _ if !est.info.is_empty() => est.info.clone(),
        _ => "Clic en un puerto y en el de la otra punta: cable · arrastrar un equipo: moverlo · doble clic: abrirlo · clic derecho: más · Ctrl+rueda: zoom · arrastrar el fondo: mover · F: ver entero".into(),
    };
    if hover.is_some() || est.origen.is_some() {
        est.info.clear();
    }
    // ---------- teclado ----------
    if sin_foco && dialogo.is_none() {
        if ui.ctx().input(|i| i.key_pressed(Key::Escape)) {
            est.origen = None;
            est.cable_sel = None;
            est.equipo_sel = None;
        }
        if ui.ctx().input(|i| i.key_pressed(Key::Delete)) {
            if let Some(n) = est.cable_sel.take() {
                let nombre = nombre_rack.clone();
                accion = Some(Box::new(move |t, _, _| t.quitar_cable(&nombre, n)));
            } else if let Some(id) = est.equipo_sel.clone().filter(|id| rack.equipos.contains_key(id)) {
                *dialogo = Some(Dialogo::Sacar { rack: nombre_rack.clone(), id });
            }
        }
    }
    if let Some(f) = nuevo_foco {
        taller.foco = Some(f);
    }
    if let Some(a) = accion {
        a(taller, est, dialogo);
    }

    ui.weak(texto_info);
    abrir_en_switch
}

fn exportar(taller: &Taller, rack: &str, dialogo: &mut Option<Dialogo>, carpeta: &std::path::Path) {
    let Some(r) = taller.rack(rack) else { return };
    let Some(ruta) = rfd::FileDialog::new().add_filter("Excel", &["xlsx"]).set_directory(carpeta)
        .set_file_name(format!("Rack {}.xlsx", archivo(rack).trim_end_matches(".json"))).save_file() else { return };
    match crate::excel::exportar_rack(r, &taller.por_id(), &ruta) {
        Ok(()) => abrir(&ruta.display().to_string()),
        Err(e) => *dialogo = Some(Dialogo::Mensaje { titulo: "No pude guardar el Excel".into(),
                                                     texto: format!("{e}\n\nSi lo tenés abierto en Excel, cerralo y exportá de nuevo.") }),
    }
}
