//! Pestaña «Rack»: el rack dibujado como es (parantes con agujeros, equipos con su frente, cables que cuelgan), en un
//! lienzo con zoom y desplazamiento suaves: al abrir se ve entero (y se reajusta con la ventana mientras no se haga
//! zoom). Ctrl+rueda acerca hacia el mouse, la rueda desplaza, arrastrar el fondo (o con el botón del medio) mueve la
//! vista; F ajusta, + y − acercan y alejan. Los equipos se arrastran a otra unidad (se marca dónde van a quedar) y los
//! cables se tienden con un clic en cada punta. Lo señalado en «Switch» se resalta acá, y al revés.
//!
//! El mismo rack se ve también en 3D (`rack3d`): arrastrar lo gira y el resto se maneja igual, porque las dos vistas
//! devuelven una `Escena` (qué hay en cada lugar de la pantalla). A los costados, el catálogo y la ficha
//! (`rack_paneles`). Todo cambio del rack se puede deshacer.

use super::comun::*;
use super::rack3d::{self, Camara};
use super::rack_paneles::{self, Solapa};
use super::rack_plan::Optimizador;
use super::{dibujo, Dialogo};
use crate::modelo::*;
use crate::plano;
use egui::epaint::CubicBezierShape;
use egui::{Color32, Key, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use std::collections::HashMap;

const CABLE: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
/// Medidas del mundo (en «puntos de rack»): una unidad de 89 de alto y equipos de 966 de ancho (19" × 1,75").
const ALTO_U: f32 = 89.0;
const ANCHO_EQUIPO: f32 = ALTO_U * dibujo::PROPORCION_1U;
const MARGEN: f32 = 46.0;
const TAPA: f32 = 34.0;
/// Las PDU verticales, en 2D: al lado del gabinete, visto de atrás.
const ANCHO_VERTICAL: f32 = 52.0 / plano::U * ALTO_U;
const AFUERA: f32 = 30.0;

#[derive(Clone, PartialEq)]
enum Objetivo {
    Puerto(String, i32),
    Cable(usize),
    /// un cable de corriente
    Corriente(usize),
    Equipo(String),
    /// una unidad sin equipo
    Hueco(u32),
    /// otro rack de la sala
    Rack(String),
}

/// Lo que se dibujó y dónde quedó en la pantalla, de atrás hacia adelante.
#[derive(Default)]
pub struct Escena {
    pub puertos: Vec<(String, i32, Vec<Pos2>)>,
    pub curvas: Vec<(usize, Vec<Pos2>)>,
    pub corrientes: Vec<(usize, Vec<Pos2>)>,
    pub cuerpos: Vec<(String, Vec<Pos2>)>,
    /// las unidades libres de la cara que se ve, y si es la de atrás
    pub huecos: Vec<(u32, Vec<Pos2>)>,
    pub atras: bool,
    pub otros: Vec<(String, Vec<Pos2>)>,
}

impl Escena {
    fn objetivo(&self, pt: Pos2, grosor: f32) -> Option<Objetivo> {
        if let Some((id, p, _)) = self.puertos.iter().rev().find(|(_, _, v)| adentro(v, pt, 2.0)) {
            return Some(Objetivo::Puerto(id.clone(), *p));
        }
        if let Some((n, _)) = self.curvas.iter().rev().find(|(_, c)| cerca_de_linea(c, pt, grosor.max(5.0))) {
            return Some(Objetivo::Cable(*n));
        }
        if let Some((n, _)) = self.corrientes.iter().rev().find(|(_, c)| cerca_de_linea(c, pt, grosor.max(5.0))) {
            return Some(Objetivo::Corriente(*n));
        }
        self.cuerpos.iter().rev().find(|(_, v)| adentro(v, pt, 0.0)).map(|(id, _)| Objetivo::Equipo(id.clone()))
            .or_else(|| self.huecos.iter().find(|(_, v)| adentro(v, pt, 0.0)).map(|(u, _)| Objetivo::Hueco(*u)))
            .or_else(|| self.otros.iter().rev().find(|(_, v)| adentro(v, pt, 0.0)).map(|(n, _)| Objetivo::Rack(n.clone())))
    }
}

fn esquinas(r: Rect) -> Vec<Pos2> {
    vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

/// Si el punto está dentro del polígono convexo, con esa tolerancia en píxeles.
fn adentro(v: &[Pos2], pt: Pos2, tolerancia: f32) -> bool {
    let lado = |i: usize| (v[i], v[(i + 1) % v.len()]);
    let area: f32 = (0..v.len()).map(|i| { let (a, b) = lado(i); a.x * b.y - b.x * a.y }).sum();
    area.abs() > 1.0 && (0..v.len()).all(|i| {
        let (a, b) = lado(i);
        let d = b - a;
        (d.x * (pt.y - a.y) - d.y * (pt.x - a.x)) * area.signum() >= -tolerancia * d.length()
    })
}

fn cerca_de_linea(v: &[Pos2], pt: Pos2, tolerancia: f32) -> bool {
    v.windows(2).any(|t| {
        let d = t[1] - t[0];
        let f = ((pt - t[0]).dot(d) / d.length_sq().max(1e-6)).clamp(0.0, 1.0);
        (t[0] + d * f).distance(pt) < tolerancia
    })
}

/// Qué parte del mundo se ve: el punto del centro y el zoom (píxeles por punto de rack).
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Vista {
    pub(super) centro: Pos2,
    pub(super) zoom: f32,
}

#[derive(Default)]
pub struct EstadoRack {
    pub elegido: Option<String>,
    /// el número que se está poniendo en «Unidades»; 0: el del rack
    pub ed_unidades: u32,
    rack_visto: Option<String>,
    origen: Option<(String, i32)>,
    pub(super) cable_sel: Option<usize>,
    pub(super) corriente_sel: Option<usize>,
    pub(super) equipo_sel: Option<String>,
    /// la unidad vacía elegida: ahí va el próximo equipo del catálogo
    pub(super) unidad_sel: Option<u32>,
    /// los del catálogo van a los parantes de atrás
    pub(super) montar_atras: bool,
    pub(super) sin_datos: bool,
    pub(super) sin_corriente: bool,
    pub(super) optimizador: Optimizador,
    pub tres_d: bool,
    /// en 3D, todos los racks en fila
    pub(super) sala: bool,
    /// en 2D, el rack visto de atrás
    pub(super) atras: bool,
    pub(super) camara: Option<Camara>,
    pub(super) meta3: Option<Camara>,
    /// los paneles de los costados, cerrados por el usuario
    sin_catalogo: bool,
    sin_ficha: bool,
    pub(super) solapa: Solapa,
    pub(super) filtro: rack_paneles::Filtro,
    /// el rack como quedó en el último cuadro, y las versiones para deshacer y rehacer
    ultimo: Option<Rack>,
    deshacer: Vec<Rack>,
    rehacer: Vec<Rack>,
    /// equipo que se arrastra y cuánto se movió (en puntos de rack)
    arrastre: Option<(String, f32)>,
    paneo: bool,
    /// equipo -> (desplazamiento con que arranca, momento): vuelve a su lugar con movimiento
    regresos: HashMap<String, (f32, f64)>,
    cable_nuevo: Option<(usize, f64)>,
    menu: Option<Objetivo>,
    pub(super) vista: Option<Vista>,
    pub(super) meta: Option<Vista>,
    /// el usuario movió la vista: no se reajusta sola al cambiar el tamaño
    a_mano: bool,
    pub(super) area_vista: Option<Rect>,
    centros: HashMap<(String, i32), Pos2>,
    cuerpos: HashMap<String, Rect>,
    huecos: HashMap<u32, Pos2>,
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

    /// El medio de una unidad vacía, en el último cuadro en 3D o 2D (para las pruebas).
    pub fn hueco(&self, u: u32) -> Option<Pos2> {
        self.huecos.get(&u).copied()
    }

    /// Cuántos píxeles mide una unidad con el zoom de ahora.
    pub fn alto_unidad(&self) -> f32 {
        self.vista.map(|v| v.zoom * ALTO_U).unwrap_or(ALTO_U)
    }

    pub fn origen(&self) -> Option<&(String, i32)> {
        self.origen.as_ref()
    }

    pub fn marcar_equipo(&mut self, id: &str) {
        self.desmarcar();
        self.equipo_sel = Some(id.into());
    }

    pub(super) fn desmarcar(&mut self) {
        self.origen = None;
        self.cable_sel = None;
        self.corriente_sel = None;
        self.equipo_sel = None;
        self.unidad_sel = None;
    }

    /// Anota el rack de antes cuando cambió, sea por lo que sea (el mouse, un diálogo, la otra pestaña).
    fn anotar_cambio(&mut self, rack: &Rack) {
        match &self.ultimo {
            Some(u) if u == rack => return,
            Some(u) if u.nombre == rack.nombre => {
                self.deshacer.push(u.clone());
                if self.deshacer.len() > 60 {
                    self.deshacer.remove(0);
                }
            }
            _ => self.deshacer.clear(), // otro rack, o le cambiaron el nombre
        }
        self.rehacer.clear();
        self.ultimo = Some(rack.clone());
    }

    /// Vuelve un cambio atrás (o adelante). El cambio que hace no se anota como uno nuevo.
    fn volver(&mut self, taller: &mut Taller, adelante: bool) {
        let Some(actual) = self.ultimo.clone() else { return };
        let Some(como) = (if adelante { self.rehacer.pop() } else { self.deshacer.pop() }) else { return };
        if adelante { self.deshacer.push(actual) } else { self.rehacer.push(actual) }
        taller.restaurar_rack(&como);
        self.desmarcar();
        self.ed_unidades = 0; // si no, el número de la barra vuelve a poner las unidades de antes
        self.ultimo = taller.rack(&como.nombre).cloned();
    }

    fn ajustar(&mut self, area: Rect, rack: &Rack) {
        let (ancho_mundo, alto_mundo) = (ANCHO_EQUIPO + 2.0 * MARGEN, 2.0 * TAPA + rack.unidades as f32 * ALTO_U);
        let a_los_costados = if self.atras && !rack.verticales.is_empty() { 2.0 * (AFUERA + ANCHO_VERTICAL + 20.0) } else { 0.0 };
        let zoom = (area.width() * 0.97 / (ancho_mundo + a_los_costados)).min(area.height() * 0.97 / alto_mundo).max(0.05);
        self.meta = Some(Vista { centro: Pos2::new(ancho_mundo / 2.0, alto_mundo / 2.0), zoom });
        self.a_mano = false;
    }

    fn zoom_en(&mut self, factor: f32, punto: Pos2) {
        if self.tres_d {
            if let Some((c, area)) = self.meta3.as_mut().zip(self.area_vista).filter(|_| factor != 1.0) {
                c.acercar(factor, punto, area);
                self.a_mano = true;
            }
            return;
        }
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

fn puntos_de_curva(p: [Pos2; 4]) -> Vec<Pos2> {
    (0..=32).map(|i| {
        let t = i as f32 / 32.0;
        let u = 1.0 - t;
        (p[0].to_vec2() * u * u * u + p[1].to_vec2() * 3.0 * u * u * t + p[2].to_vec2() * 3.0 * u * t * t + p[3].to_vec2() * t * t * t).to_pos2()
    }).collect()
}

/// El color de un cable: rojo de uplink entre equipos de red; si no, el de lo que tiene en alguna punta.
pub fn color_cable(c: &Cable, por_id: &HashMap<String, &Switch>) -> Color32 {
    let puntas = [(por_id.get(&c.0), c.1), (por_id.get(&c.2), c.3)];
    if puntas.iter().all(|(s, _)| s.is_some_and(|s| s.es_red())) {
        return c32(color_grupo(UPLINK));
    }
    puntas.iter().find_map(|(s, p)| s.and_then(|s| s.puertos.get(p)).map(|f| color_de_grupo(&f.grupo)))
        .or_else(|| puntas.iter().find_map(|(s, _)| s.and_then(|s| color_de_equipo(&s.tipo)).map(c32))).unwrap_or(CABLE)
}

/// El color de un cable de corriente, por su alimentación: la A gris oscuro y la B rojo oscuro.
pub fn color_corriente(letra: char) -> Color32 {
    match letra {
        'A' => Color32::from_rgb(0x3b, 0x45, 0x52),
        'B' => Color32::from_rgb(0x9b, 0x1c, 0x1c),
        _ => Color32::from_rgb(0x1f, 0x5f, 0xa8),
    }
}

/// Un cable de 2D: la sombra, el cuerpo, el brillo y las fichas. El marcado lleva un borde blanco.
fn colgar(painter: &egui::Painter, a: Pos2, b: Pos2, z: f32, grosor: f32, color: Color32, marcado: bool) {
    let pts = curva(a, b, z);
    let linea = |pts: [Pos2; 4], ancho: f32, color: Color32| { painter.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(ancho, color))); };
    linea(pts.map(|p| p + Vec2::new(2.0, 3.0) * z.min(1.5)), grosor + 1.0, Color32::from_black_alpha(70));
    if marcado {
        linea(pts, grosor + 5.0, Color32::WHITE);
    }
    linea(pts, grosor, color);
    linea(pts.map(|p| p - Vec2::new(0.0, grosor * 0.25)), (grosor * 0.25).max(0.6), mezclar(color, Color32::WHITE, 0.45));
    for punto in [a, b] {
        painter.rect_filled(Rect::from_center_size(punto, Vec2::splat(grosor * 1.6)), 1.5, mezclar(color, Color32::BLACK, 0.2));
    }
}

/// Un cambio que pidió el mouse, el teclado o un panel: se aplica al final del cuadro, cuando ya nadie mira el taller.
pub(super) type Accion = Box<dyn FnOnce(&mut Taller, &mut EstadoRack)>;

/// La unidad donde queda un equipo que se arrastró `movido` puntos.
fn destino(rack: &Rack, u: u32, alto: u32, movido: f32) -> u32 {
    ((u as f32 + movido / ALTO_U).round() as i64).clamp(1, (rack.unidades as i64 + 1 - alto as i64).max(1)) as u32
}

/// El rack de frente (o de atrás), dibujado como es. Devuelve la escena, el zoom y el grosor de los cables.
#[allow(clippy::too_many_arguments)]
fn lienzo_2d(ui: &Ui, painter: &egui::Painter, area: Rect, est: &mut EstadoRack, rack: &Rack, por_id: &HashMap<String, &Switch>,
             foco: Option<&(String, Option<i32>)>, suavidad: f32, ahora: f64) -> (Escena, f32, f32) {
    // la vista va hacia la meta suavemente
    let meta = est.meta.unwrap();
    let vista = match est.vista {
        None => meta,
        Some(v) => {
            let nueva = Vista { centro: v.centro.lerp(meta.centro, suavidad), zoom: v.zoom + (meta.zoom - v.zoom) * suavidad };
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
    let (ancho_mundo, alto_mundo) = (ANCHO_EQUIPO + 2.0 * MARGEN, 2.0 * TAPA + rack.unidades as f32 * ALTO_U);
    let mut escena = Escena { atras: est.atras, ..Default::default() };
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
    dibujo::degrade(painter, gabinete, Color32::from_rgb(0x2a, 0x2f, 0x37), Color32::from_rgb(0x15, 0x18, 0x1d));
    let interior = rect_pantalla(Rect::from_min_max(Pos2::new(MARGEN, TAPA), Pos2::new(ancho_mundo - MARGEN, alto_mundo - TAPA)));
    painter.rect_filled(interior, 0.0, Color32::from_rgb(0x0c, 0x0e, 0x11));
    for x in [MARGEN - 18.0, ancho_mundo - MARGEN] {
        let parante = rect_pantalla(Rect::from_min_max(Pos2::new(x, TAPA), Pos2::new(x + 18.0, alto_mundo - TAPA)));
        dibujo::degrade(painter, parante, Color32::from_rgb(0x9a, 0xa0, 0xa8), Color32::from_rgb(0x5d, 0x63, 0x6b));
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
            rotulo_u.dibujar(painter, a_pantalla(Pos2::new(x, y)), egui::Align2::CENTER_CENTER, &u.to_string(), Color32::from_rgb(0xc3, 0xc8, 0xcf), false);
        }
        if rack.en_cara(u, est.atras).is_none() {
            let hueco = rect_pantalla(Rect::from_min_size(Pos2::new(MARGEN, y - ALTO_U / 2.0), Vec2::new(ANCHO_EQUIPO, ALTO_U)));
            if est.unidad_sel == Some(u) && est.montar_atras == est.atras {
                painter.rect(hueco, 0.0, Color32::from_rgba_unmultiplied(0x25, 0x63, 0xeb, 60), Stroke::new(2.0, Color32::from_rgb(0x60, 0xa5, 0xfa)), StrokeKind::Inside);
            }
            escena.huecos.push((u, esquinas(hueco)));
        }
        if u > 1 {
            let yl = TAPA + (u - 1) as f32 * ALTO_U;
            painter.line_segment([a_pantalla(Pos2::new(MARGEN, yl)), a_pantalla(Pos2::new(ancho_mundo - MARGEN, yl))],
                                 Stroke::new(1.0, Color32::from_rgb(0x1d, 0x21, 0x27)));
        }
    }

    // ---------- equipos ----------
    let mut centros: HashMap<(String, i32), Pos2> = HashMap::new();
    let (mut enchufes, mut tomas) = (HashMap::<(String, u32), Pos2>::new(), HashMap::<(String, u32), Pos2>::new());
    // los que dan la espalda, primero: quedan detrás de los de esta cara. El arrastrado, arriba de todo
    let da_el_frente = |id: &String| rack.atras.contains(id) == est.atras;
    let mut equipos: Vec<(&String, &u32)> = rack.equipos.iter().collect();
    equipos.sort_by_key(|(id, u)| (est.arrastre.as_ref().is_some_and(|(a, _)| a == *id), da_el_frente(id), **u));
    let pulso = ((ahora * 4.0).sin() * 0.5 + 0.5) as f32;
    let amarillo = mezclar(Color32::from_rgb(0xfd, 0xe0, 0x47), Color32::from_rgb(0xf9, 0x73, 0x16), pulso);
    for (id, u) in equipos {
        let alto = rack.alto(id);
        let mut dy = 0.0;
        if let Some((a, movido)) = &est.arrastre {
            if a == id {
                dy = *movido;
                // dónde va a quedar
                let destino = destino(rack, *u, alto, *movido) as f32;
                let hueco = rect_pantalla(Rect::from_min_size(Pos2::new(MARGEN, TAPA + (destino - 1.0) * ALTO_U), Vec2::new(ANCHO_EQUIPO, ALTO_U * alto as f32)));
                painter.rect_filled(hueco, 3.0, Color32::from_rgba_unmultiplied(0x25, 0x63, 0xeb, 50));
                painter.extend(Shape::dashed_line(&[hueco.left_top(), hueco.right_top(), hueco.right_bottom(), hueco.left_bottom(), hueco.left_top()],
                                                  Stroke::new(2.0, Color32::from_rgb(0x60, 0xa5, 0xfa)), 8.0, 5.0));
            }
        }
        if let Some((desde, inicio)) = est.regresos.get(id).copied() {
            let t = suave(((ahora - inicio) / 0.22) as f32);
            if t >= 1.0 { est.regresos.remove(id); } else { dy = desde * (1.0 - t); }
        }
        let mundo = Rect::from_min_size(Pos2::new(MARGEN, TAPA + (*u - 1) as f32 * ALTO_U + 1.0 + dy), Vec2::new(ANCHO_EQUIPO, ALTO_U * alto as f32 - 2.0));
        let caja = rect_pantalla(mundo);
        let de_frente = da_el_frente(id);
        let costado = if est.atras { caja.left_center() } else { caja.right_center() };
        if !de_frente && (*u..*u + alto).all(|x| rack.en_cara(x, est.atras).is_some()) {
            // tapado del todo por los de esta cara: solo se ven sus cables, por el costado
            if let Some(sw) = por_id.get(id) {
                centros.extend(sw.ids().into_iter().map(|p| ((id.clone(), p), costado)));
                enchufes.extend((1..=sw.fuentes()).map(|f| ((id.clone(), f), costado)));
                tomas.extend((1..=sw.tomas()).map(|n| ((id.clone(), n), costado)));
            }
            continue;
        }
        escena.cuerpos.push((id.clone(), esquinas(caja)));
        let Some(sw) = por_id.get(id) else {
            // mejora 1: el archivo no se pudo leer: se muestra y se puede sacar, pero no se borra solo
            painter.rect_filled(caja, 2.0, Color32::from_rgb(0x6b, 0x72, 0x80));
            Rotulo::new((ALTO_U * 0.16 * z).min(14.0), false, 4.0).dibujar(painter, caja.center(), egui::Align2::CENTER_CENTER,
                &format!("Equipo que no se pudo leer ({id}) · clic derecho: sacarlo del rack"), Color32::WHITE, false);
            continue;
        };
        let ocupado = |p: i32| -> Option<(Color32, String)> {
            let (texto, color) = lo_que_hay(rack, por_id, sw, p);
            color.map(|c| (c32(c), texto))
        };
        dibujo::sombra(painter, caja, sw);
        // de atrás se ve el cuerpo, sin las orejas del frente
        let cuerpo = caja.shrink2(Vec2::new(caja.width() * 0.044, 0.0));
        let bocas = if de_frente { dibujo::equipo(painter, caja, sw, &ocupado, ahora) } else { dibujo::trasera(painter, cuerpo, sw, &ocupado, ahora) };
        // la corriente entra por la cara de atrás; las tomas de una UPS también, y las de una PDU están en su frente
        let entradas = if de_frente { vec![] } else { dibujo::enchufes(sw, cuerpo) };
        enchufes.extend((1..=sw.fuentes()).map(|f| ((id.clone(), f), entradas.get(f as usize - 1).map_or(costado, |r| r.center()))));
        let salidas = if (sw.tipo == UPS_T) != de_frente { dibujo::tomas(sw, if de_frente { caja } else { cuerpo }) } else { vec![] };
        tomas.extend((1..=sw.tomas()).map(|n| ((id.clone(), n), salidas.get(n as usize - 1).map_or(costado, |r| r.center()))));
        let resaltado = foco.is_some_and(|(f, _)| f == id);
        if est.equipo_sel.as_deref() == Some(id.as_str()) {
            painter.rect_stroke(caja.expand(2.0), 3.0, Stroke::new(3.0, Color32::from_rgb(0x25, 0x63, 0xeb)), StrokeKind::Outside);
        } else if resaltado {
            painter.rect_stroke(caja.expand(2.0), 3.0, Stroke::new(2.5, amarillo), StrokeKind::Outside);
        }
        // las bocas de la otra cara: su cable sale por el costado
        for p in sw.ids().into_iter().filter(|p| !bocas.contains_key(p)) {
            centros.insert((id.clone(), p), costado);
        }
        for (p, r) in bocas {
            if est.origen.as_ref() == Some(&(id.clone(), p)) || (resaltado && foco.is_some_and(|(_, fp)| *fp == Some(p))) {
                painter.rect_stroke(r.expand(2.5), 2.0, Stroke::new(2.5, amarillo), StrokeKind::Outside);
            }
            centros.insert((id.clone(), p), r.center());
            escena.puertos.push((id.clone(), p, esquinas(r)));
        }
    }

    // ---------- las PDU verticales, al lado del gabinete ----------
    for (id, lado) in rack.verticales.iter().filter(|_| est.atras) {
        let Some(sw) = por_id.get(id).copied() else { continue };
        let alto_u = rack.unidades as f32 * ALTO_U;
        let largo = (plano::fondo(sw) / plano::U * ALTO_U).min(alto_u);
        // de atrás, la de la derecha queda a la izquierda
        let x = if *lado > 0 { -AFUERA - ANCHO_VERTICAL } else { ancho_mundo + AFUERA };
        let caja = rect_pantalla(Rect::from_min_size(Pos2::new(x, TAPA + (alto_u - largo) / 2.0), Vec2::new(ANCHO_VERTICAL, largo)));
        dibujo::pdu_vertical(painter, caja, sw);
        if est.equipo_sel.as_deref() == Some(id.as_str()) {
            painter.rect_stroke(caja.expand(2.0), 3.0, Stroke::new(3.0, Color32::from_rgb(0x25, 0x63, 0xeb)), StrokeKind::Outside);
        }
        tomas.extend(dibujo::tomas(sw, caja).into_iter().enumerate().map(|(i, r)| ((id.clone(), i as u32 + 1), r.center())));
        enchufes.insert((id.clone(), 1), caja.center_bottom() - Vec2::new(0.0, 8.0 * z));
        escena.cuerpos.push((id.clone(), esquinas(caja)));
    }

    // ---------- cables (no se dibujan mientras se arrastra un equipo) ----------
    let grosor = (5.0 * z).clamp(1.5, 7.0);
    if est.arrastre.is_none() {
        // los de corriente van por atrás: de frente no se ven
        let letras = crate::energia::alimentaciones(rack, por_id);
        for (n, e) in rack.energia.iter().enumerate().filter(|_| est.atras && !est.sin_corriente) {
            let (Some(a), Some(b)) = (enchufes.get(&(e.0.clone(), e.1)).copied(), tomas.get(&(e.2.clone(), e.3)).copied()) else { continue };
            colgar(painter, a, b, z, grosor, color_corriente(crate::energia::letra(&letras, rack, &e.2)), est.corriente_sel == Some(n));
            escena.corrientes.push((n, puntos_de_curva(curva(a, b, z))));
        }
        for (n, c) in rack.cables.iter().enumerate().filter(|_| !est.sin_datos) {
            let (Some(a), Some(b)) = (centros.get(&(c.0.clone(), c.1)).copied(), centros.get(&(c.2.clone(), c.3)).copied()) else { continue };
            let mut fin = b;
            if let Some((i, inicio)) = est.cable_nuevo {
                if i == n {
                    let t = suave(((ahora - inicio) / 0.3) as f32);
                    fin = a.lerp(b, t);
                    if t >= 1.0 { est.cable_nuevo = None; }
                }
            }
            colgar(painter, a, fin, z, grosor, color_cable(c, por_id), est.cable_sel == Some(n));
            escena.curvas.push((n, puntos_de_curva(curva(a, b, z))));
        }
    }
    (escena, z, grosor)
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
        est.desmarcar();
        est.ed_unidades = 0;
        est.vista = None;
        est.meta = None;
        if !est.sala {
            est.camara = None;
            est.meta3 = None;
        }
        est.a_mano = false;
    }
    if let Some(r) = est.elegido.as_ref().and_then(|n| taller.rack(n)) {
        est.anotar_cambio(r);
    }

    // ---------- barra ----------
    let mut pedir_ajuste = false;
    let mut pedir_zoom = 1.0f32;
    let mut pedir_vista: Option<(f32, f32)> = None;
    let mut volver = None;
    // con lugar para el dibujo: el catálogo y la ficha se guardan solos en una ventana angosta (o al lado de «Switch»)
    let ancho = ui.available_width();
    let (entra_catalogo, entra_ficha) = (ancho >= 760.0, ancho >= 1120.0);
    ui.horizontal_wrapped(|ui| {
        ui.label("Rack:");
        let actual = est.elegido.clone().unwrap_or_default();
        egui::ComboBox::from_id_salt("rack_elegido").selected_text(actual).width(180.0).show_ui(ui, |ui| {
            for r in &taller.racks {
                ui.selectable_value(&mut est.elegido, Some(r.nombre.clone()), &r.nombre);
            }
        });
        if est.rack_visto != est.elegido {
            est.ed_unidades = 0; // recién elegido: que no reciba las unidades del rack anterior
        }
        if ui.button("Nuevo…").clicked() {
            *dialogo = Some(Dialogo::NombreRack { renombrar: None, nombre: String::new(), plantilla: 0 });
        }
        let hay = est.elegido.clone();
        if ui.add_enabled(hay.is_some(), egui::Button::new("Renombrar…")).clicked() {
            *dialogo = Some(Dialogo::NombreRack { renombrar: hay.clone(), nombre: hay.clone().unwrap_or_default(), plantilla: 0 });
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
            ui.add_space(12.0);
            if ui.add_enabled(!est.deshacer.is_empty(), egui::Button::new("↶ Deshacer")).on_hover_text("Ctrl+Z").clicked() {
                volver = Some(false);
            }
            if ui.add_enabled(!est.rehacer.is_empty(), egui::Button::new("↷ Rehacer")).on_hover_text("Ctrl+Y").clicked() {
                volver = Some(true);
            }
        }
    });
    let hay = est.elegido.clone();
    ui.horizontal_wrapped(|ui| {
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
            exportar(taller, hay.as_deref().unwrap(), dialogo, campo, false);
        }
        if ui.add_enabled(hay.is_some(), egui::Button::new("Informe PDF")).on_hover_text("El dibujo, los controles, los cables, la red, los materiales y el armado paso a paso").clicked() {
            exportar(taller, hay.as_deref().unwrap(), dialogo, campo, true);
        }
        if ui.add_enabled(hay.is_some(), egui::Button::new("Cablear solo…"))
            .on_hover_text("Propone los cables que faltan: switches entre sí, firewalls, servidores y cada toma al switch más cercano").clicked() {
            let rack = taller.rack(hay.as_deref().unwrap()).unwrap();
            let cables = crate::plano::proponer(rack, &taller.por_id());
            *dialogo = Some(if cables.is_empty() {
                Dialogo::Mensaje { titulo: "Cablear solo".into(), texto: "No hay cables para proponer: hace falta un switch con puertos libres en el rack, y algo sin conectar.".into() }
            } else {
                Dialogo::Cablear { rack: rack.nombre.clone(), cables }
            });
        }
        if ui.add_enabled(hay.is_some(), egui::Button::new("Enchufar solo"))
            .on_hover_text("Conecta lo que falta a las PDU y las UPS: los de dos fuentes, a dos alimentaciones distintas").clicked() {
            let rack = taller.rack(hay.as_deref().unwrap()).unwrap();
            let (nombre, cables) = (rack.nombre.clone(), crate::energia::proponer(rack, &taller.por_id()));
            if cables.is_empty() {
                *dialogo = Some(Dialogo::Mensaje { titulo: "Enchufar solo".into(),
                    texto: "No hay nada para enchufar: hace falta una PDU o una UPS del catálogo con tomas libres, y algo sin enchufar.".into() });
            } else {
                let n = taller.enchufar(&nombre, &cables);
                est.info = format!("Quedaron {n} cables de corriente nuevos: se ven de atrás. Ctrl+Z los saca.");
            }
        }
        if hay.is_some() {
            ui.add_space(12.0);
            let mut abierto = entra_catalogo && !est.sin_catalogo;
            if ui.add_enabled_ui(entra_catalogo, |ui| ui.toggle_value(&mut abierto, "Catálogo")).inner.on_disabled_hover_text("No entra: agrandá la ventana").changed() {
                est.sin_catalogo = !abierto;
            }
            let mut abierto = entra_ficha && !est.sin_ficha;
            if ui.add_enabled_ui(entra_ficha, |ui| ui.toggle_value(&mut abierto, "Ficha")).inner.on_disabled_hover_text("No entra: agrandá la ventana").changed() {
                est.sin_ficha = !abierto;
            }
            ui.add_space(12.0);
            ui.selectable_value(&mut est.tres_d, true, "3D");
            ui.selectable_value(&mut est.tres_d, false, "2D");
            ui.add_space(12.0);
            if est.tres_d {
                for (nombre, giro, altura) in rack3d::VISTAS {
                    if ui.button(nombre).clicked() {
                        pedir_vista = Some((giro, altura));
                    }
                }
                if taller.racks.len() > 1 && ui.toggle_value(&mut est.sala, "Sala").on_hover_text("Todos los racks, uno al lado del otro").changed() {
                    pedir_ajuste = true;
                }
            } else {
                let cambio = ui.selectable_value(&mut est.atras, false, "Frente").changed() | ui.selectable_value(&mut est.atras, true, "Atrás").changed();
                pedir_ajuste |= cambio && !est.a_mano; // de atrás se ven las PDU verticales, a los costados
            }
            ui.add_space(12.0);
            for (oculto, texto, ayuda) in [(&mut est.sin_datos, "Datos", "Mostrar los cables de datos"),
                                           (&mut est.sin_corriente, "Corriente", "Mostrar los cables de corriente (van por atrás)")] {
                let mut se_ve = !*oculto;
                if ui.toggle_value(&mut se_ve, texto).on_hover_text(ayuda).changed() {
                    *oculto = !se_ve;
                }
            }
            ui.add_space(12.0);
            if ui.button("−").on_hover_text("Alejar (−, o Ctrl + rueda)").clicked() {
                pedir_zoom = 1.0 / 1.25;
            }
            if ui.button("+").on_hover_text("Acercar (+, o Ctrl + rueda)").clicked() {
                pedir_zoom = 1.25;
            }
            if ui.button("Ajustar").on_hover_text("Ver el rack entero (F)").clicked() {
                pedir_ajuste = true;
            }
        }
    });

    let Some(nombre_rack) = est.elegido.clone() else {
        ui.add_space(40.0);
        ui.label(egui::RichText::new("Creá el rack con «Nuevo…» y sumale switches y patcheras con los botones de arriba.").font(media(14.0)));
        return None;
    };
    if let Some(adelante) = volver {
        est.volver(taller, adelante);
    }
    let mut accion: Option<Accion> = None;
    if entra_catalogo && !est.sin_catalogo {
        egui::Panel::left("rack_catalogo").exact_size(268.0).resizable(false).show(ui, |ui| rack_paneles::catalogo(ui, est, taller, &nombre_rack, dialogo, &mut accion));
    }
    if entra_ficha && !est.sin_ficha {
        egui::Panel::right("rack_ficha").exact_size(316.0).resizable(false).show(ui, |ui| {
            if let Some(id) = rack_paneles::ficha(ui, est, taller, &nombre_rack, dialogo, &mut accion) {
                abrir_en_switch = Some(id);
            }
        });
    }
    let rack = taller.rack(&nombre_rack).cloned().unwrap();
    // referencias, no copias: los cambios (foco, teclado, mouse) se aplican al final, cuando ya no se usan
    let por_id: HashMap<String, &Switch> = taller.switches.iter().map(|s| (s.id.clone(), s)).collect();
    let mut nuevo_foco = None;
    let foco = taller.foco.clone();

    // ---------- el lienzo y su vista ----------
    let alto = (ui.available_height() - 22.0).max(120.0);
    let (respuesta, painter) = ui.allocate_painter(Vec2::new(ui.available_width(), alto), Sense::click_and_drag());
    let area = respuesta.rect;
    let painter = painter.with_clip_rect(area);
    let cambio_area = est.area_vista != Some(area);
    est.area_vista = Some(area);
    let reajustar = pedir_ajuste || (cambio_area && !est.a_mano);
    if est.meta.is_none() || reajustar {
        est.ajustar(area, &rack);
    }
    let fila = rack3d::en_fila(&taller.racks, taller.rack(&nombre_rack).unwrap(), est.sala && est.tres_d);
    if est.tres_d {
        let antes = est.meta3.map_or((rack3d::VISTAS[0].1, rack3d::VISTAS[0].2), |c| (c.giro, c.altura));
        if est.meta3.is_none() || reajustar || pedir_vista.is_some() {
            let (giro, altura) = pedir_vista.unwrap_or(antes);
            est.meta3 = Some(Camara::que_entre(giro, altura, area, &fila));
            est.a_mano = false;
        }
    }
    let (zoom_rueda, rueda, dt) = ui.ctx().input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.stable_dt.min(0.1)));
    let puntero = respuesta.hover_pos();
    if let Some(pt) = puntero {
        if est.tres_d {
            // en 3D la rueda sola también acerca: no hay para dónde correr la hoja
            let factor = if zoom_rueda != 1.0 { zoom_rueda } else { (rueda.y * 0.004).exp() };
            est.zoom_en(factor, pt);
        } else if zoom_rueda != 1.0 {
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
        if f {
            est.ajustar(area, &rack);
            est.meta3 = est.meta3.map(|c| Camara::que_entre(c.giro, c.altura, area, &fila));
        }
        if mas { est.zoom_en(1.25, area.center()); }
        if menos { est.zoom_en(1.0 / 1.25, area.center()); }
    }
    let suavidad = 1.0 - (-dt * 16.0).exp();
    let (escena, z, grosor) = if est.tres_d {
        let meta = est.meta3.unwrap();
        let camara = est.camara.map_or(meta, |c| c.hacia(meta, suavidad));
        est.camara = Some(camara);
        if camara != meta {
            ui.ctx().request_repaint();
        }
        let marca = rack3d::Resaltado { equipo: est.equipo_sel.as_deref(), cable: est.cable_sel, corriente: est.corriente_sel,
                                        sin_datos: est.sin_datos, sin_corriente: est.sin_corriente, origen: est.origen.as_ref(),
                                        foco: foco.as_ref(), unidad: est.unidad_sel };
        let escena = rack3d::dibujar(&painter, area, camara, &fila, &nombre_rack, &por_id, &marca, ahora);
        (escena, camara.zoom, (6.0 * camara.zoom).clamp(1.2, 14.0))
    } else {
        lienzo_2d(ui, &painter, area, est, &rack, &por_id, foco.as_ref(), suavidad, ahora)
    };
    let centro = |v: &[Pos2]| (v.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / v.len() as f32).to_pos2();
    est.centros = escena.puertos.iter().map(|(id, p, v)| ((id.clone(), *p), centro(v))).collect();
    est.huecos = escena.huecos.iter().map(|(u, v)| (*u, centro(v))).collect();
    est.cuerpos = escena.cuerpos.iter().map(|(id, v)| (id.clone(), Rect::from_points(v))).collect();

    // ---------- qué hay bajo el mouse ----------
    let objetivo_en = |pt: Pos2| escena.objetivo(pt, grosor);
    let hover = puntero.and_then(objetivo_en);
    if let (Some(origen), Some(pt)) = (&est.origen, puntero) {
        if let Some(a) = est.centros.get(origen) {
            painter.extend(Shape::dashed_line(&[*a, pt], Stroke::new(2.0, Color32::from_rgb(0xf9, 0x73, 0x16)), 6.0, 4.0));
        }
    }
    let marcar = match &hover {
        Some(Objetivo::Puerto(id, p)) => escena.puertos.iter().find(|(i, q, _)| i == id && q == p).map(|(_, _, v)| v),
        Some(Objetivo::Hueco(u)) => escena.huecos.iter().find(|(x, _)| x == u).map(|(_, v)| v),
        Some(Objetivo::Rack(n)) => escena.otros.iter().find(|(x, _)| x == n).map(|(_, v)| v),
        _ => None,
    };
    if let Some(v) = marcar {
        let color = if matches!(hover, Some(Objetivo::Puerto(..))) { Color32::WHITE } else { Color32::from_rgb(0x60, 0xa5, 0xfa) };
        painter.add(Shape::closed_line(v.clone(), Stroke::new(2.0, color)));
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
        Some(Objetivo::Equipo(_)) if est.tres_d => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
        Some(Objetivo::Equipo(_)) => ui.ctx().set_cursor_icon(if est.arrastre.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }),
        Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
        None if est.paneo => ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing),
        None => {}
    }

    // ---------- mouse ----------
    if est.tres_d {
        // el botón izquierdo gira; el derecho o el del medio corren la imagen
        if let Some(c) = est.meta3.as_mut().filter(|_| respuesta.dragged()) {
            let d = respuesta.drag_delta();
            if respuesta.dragged_by(PointerButton::Primary) {
                c.giro -= d.x * 0.008;
                c.altura = (c.altura + d.y * 0.008).clamp(-0.1, 1.5);
            } else {
                c.corrido += d;
            }
            est.camara = Some(*c); // sigue al mouse, sin demora
            est.a_mano = true;
        }
    } else if respuesta.drag_started() {
        // se mira dónde se apretó el botón, no dónde está el mouse cuando egui confirma el arrastre (un poco después)
        let apretado = ui.ctx().input(|i| i.pointer.press_origin()).or(respuesta.interact_pointer_pos());
        match apretado.and_then(objetivo_en) {
            Some(Objetivo::Equipo(id)) if rack.equipos.contains_key(&id) && respuesta.dragged_by(PointerButton::Primary) => {
                est.marcar_equipo(&id);
                est.arrastre = Some((id, 0.0));
            }
            Some(Objetivo::Puerto(..) | Objetivo::Cable(_) | Objetivo::Corriente(_)) if respuesta.dragged_by(PointerButton::Primary) => {}
            _ => est.paneo = true, // fondo, o el botón del medio en cualquier lado: mover la vista
        }
    }
    if respuesta.dragged() && !est.tres_d {
        let d = respuesta.drag_delta();
        if let Some((_, movido)) = &mut est.arrastre {
            *movido += d.y / z;
        } else if est.paneo {
            let nueva = Vista { centro: est.vista.unwrap().centro - d / z, zoom: z };
            est.vista = Some(nueva);
            est.meta = Some(nueva);
            est.a_mano = true;
        }
    }
    if respuesta.drag_stopped() {
        est.paneo = false;
        if let Some((id, movido, antes)) = est.arrastre.take().and_then(|(id, m)| rack.equipos.get(&id).map(|&u| (id, m, u))) {
            let unidad = destino(&rack, antes, rack.alto(&id), movido);
            let (nombre, lugares) = (nombre_rack.clone(), rack.equipos.clone());
            accion = Some(Box::new(move |t: &mut Taller, e: &mut EstadoRack| {
                let otro = if unidad != antes { t.mover(&nombre, &id, unidad) } else { None };
                // cada uno vuelve, con movimiento, desde donde se lo veía hasta donde quedó
                let Some(r) = t.rack(&nombre) else { return };
                if unidad != antes && r.equipos.get(&id) == Some(&antes) {
                    e.info = "Ahí no entra: hay más de un equipo, o el que está no cabe en el lugar que queda.".into();
                }
                let queda = |id: &str| r.equipos.get(id).map_or(0.0, |u| *u as f32);
                e.regresos.insert(id.clone(), (movido - (queda(&id) - antes as f32) * ALTO_U, ahora));
                if let Some(o) = otro {
                    let estaba = lugares.get(&o).map_or(0.0, |u| *u as f32);
                    let salto = (estaba - queda(&o)) * ALTO_U;
                    e.regresos.insert(o, (salto, ahora));
                }
            }));
        }
    }
    if respuesta.double_clicked() {
        if let Some(Objetivo::Equipo(id)) = respuesta.interact_pointer_pos().and_then(objetivo_en) {
            if por_id.get(&id).is_some_and(|s| !s.sin_bocas()) {
                abrir_en_switch = Some(id);
            }
        }
    } else if respuesta.clicked() {
        let objetivo = respuesta.interact_pointer_pos().and_then(objetivo_en);
        let (nombre, atras) = (nombre_rack.clone(), escena.atras);
        accion = Some(Box::new(move |t: &mut Taller, e: &mut EstadoRack| match objetivo {
            Some(Objetivo::Puerto(id, p)) => {
                t.foco = Some((id.clone(), Some(p)));
                t.ir_a = Some(id.clone());
                let cable = t.rack(&nombre).and_then(|r| r.cable_en(&id, p));
                match (&e.origen, cable) {
                    (None, Some(c)) => { e.desmarcar(); e.cable_sel = Some(c); }
                    (None, None) => { e.desmarcar(); e.origen = Some((id, p)); }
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
            Some(Objetivo::Cable(n)) => { e.desmarcar(); e.cable_sel = Some(n); }
            Some(Objetivo::Corriente(n)) => { e.desmarcar(); e.corriente_sel = Some(n); }
            Some(Objetivo::Equipo(id)) => {
                t.foco = Some((id.clone(), None));
                if t.switch(&id).is_some_and(|s| !s.sin_bocas()) {
                    t.ir_a = Some(id.clone());
                }
                e.marcar_equipo(&id);
            }
            Some(Objetivo::Hueco(u)) => {
                let estaba = e.unidad_sel == Some(u) || e.origen.is_some(); // a medio cable, un clic afuera lo cancela
                e.desmarcar();
                e.unidad_sel = (!estaba).then_some(u);
                e.montar_atras = atras;
            }
            Some(Objetivo::Rack(n)) => e.elegido = Some(n),
            None => e.desmarcar(),
        }));
    }
    if respuesta.secondary_clicked() {
        est.menu = respuesta.interact_pointer_pos().and_then(objetivo_en);
    }
    let menu = est.menu.clone();
    respuesta.context_menu(|ui| {
        let Some(objetivo) = &menu else { ui.close(); return };
        let (cable, equipo) = match objetivo {
            Objetivo::Cable(n) => (Some(*n), None),
            Objetivo::Puerto(id, p) => (rack.cable_en(id, *p), Some(id.clone())),
            Objetivo::Equipo(id) => (None, Some(id.clone())),
            Objetivo::Corriente(n) => {
                if let Some(c) = rack.energia.get(*n).filter(|_| ui.button("Desenchufar").clicked()) {
                    let (nombre, id, fuente) = (nombre_rack.clone(), c.0.clone(), c.1);
                    accion = Some(Box::new(move |t, e| { t.desenchufar(&nombre, &id, fuente); e.corriente_sel = None; }));
                    ui.close();
                }
                return;
            }
            Objetivo::Hueco(_) | Objetivo::Rack(_) => { ui.close(); return }
        };
        if let Some(n) = cable {
            if ui.button("Quitar el cable").clicked() {
                let nombre = nombre_rack.clone();
                accion = Some(Box::new(move |t, e| { t.quitar_cable(&nombre, n); e.cable_sel = None; }));
                ui.close();
            }
        }
        if let Some(id) = equipo {
            if cable.is_some() { ui.separator(); }
            let conocido = por_id.get(&id).map(|s| (*s).clone());
            if let Some(sw) = &conocido {
                if !sw.sin_bocas() && ui.button("Abrir en la pestaña «Switch»").clicked() {
                    abrir_en_switch = Some(id.clone());
                    ui.close();
                }
                if ui.button(if sw.sin_bocas() { "Nombre…" } else { "Nombre y puertos…" }).clicked() {
                    *dialogo = Some(Dialogo::Equipo { tipo: sw.tipo.clone(), editar: Some(sw.id.clone()), nombre: sw.nombre.clone(),
                                                      cobre: sw.cobre, sfp: sw.sfp });
                    ui.close();
                }
                if ui.button(rack_paneles::texto_dar_vuelta(&rack, &id)).clicked() {
                    accion = Some(rack_paneles::dar_vuelta(&nombre_rack, &id));
                    ui.close();
                }
                ui.separator();
            }
            if ui.button("Sacar del rack").clicked() {
                *dialogo = Some(Dialogo::Sacar { rack: nombre_rack.clone(), id: id.clone() });
                ui.close();
            }
            if conocido.is_some() && ui.button("Eliminar del todo…").clicked() {
                *dialogo = Some(Dialogo::Eliminar(id.clone()));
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
        Some(Objetivo::Corriente(n)) => rack.energia.get(*n).map(|c| {
            let nombre = |id: &str| por_id.get(id).map_or("(no se pudo leer)", |s| s.nombre.as_str());
            let letra = crate::energia::letra(&crate::energia::alimentaciones(&rack, &por_id), &rack, &c.2);
            format!("Corriente: {} fuente {} ↔ {} toma {} · alimentación {letra} · clic para marcarlo, Supr o clic derecho para desenchufarlo", nombre(&c.0), c.1, nombre(&c.2), c.3)
        }).unwrap_or_default(),
        Some(Objetivo::Hueco(u)) if est.origen.is_none() => format!("Unidad {u} libre {} · clic: poner ahí el próximo equipo del catálogo", if escena.atras { "atrás" } else { "adelante" }),
        Some(Objetivo::Rack(n)) => format!("{n} · clic para trabajar en ese rack"),
        _ if est.origen.is_some() => "Ahora clic en el puerto de la otra punta (Esc o clic afuera: cancelar).".into(),
        _ if !est.info.is_empty() => est.info.clone(),
        _ if est.tres_d => "Arrastrar: girar · botón derecho: mover · rueda: zoom · clic en un puerto y en el de la otra punta: cable · clic en una unidad vacía: elegirla · ↑ ↓: mover el equipo marcado · F: ver entero".into(),
        _ => "Clic en un puerto y en el de la otra punta: cable · arrastrar un equipo: moverlo · doble clic: abrirlo · clic derecho: más · Ctrl+rueda: zoom · arrastrar el fondo: mover · F: ver entero".into(),
    };
    if hover.is_some() || est.origen.is_some() {
        est.info.clear();
    }
    // ---------- teclado ----------
    if sin_foco && dialogo.is_none() {
        if ui.ctx().input(|i| i.key_pressed(Key::Escape)) {
            est.desmarcar();
        }
        let (z, y, sube, baja) = ui.ctx().input_mut(|i| (i.consume_key(egui::Modifiers::COMMAND, Key::Z), i.consume_key(egui::Modifiers::COMMAND, Key::Y),
                                                     i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if z || y {
            accion = Some(Box::new(move |t, e| e.volver(t, y)));
        }
        if let Some((id, u)) = est.equipo_sel.as_ref().filter(|_| sube || baja).and_then(|id| rack.equipos.get_key_value(id)) {
            let (nombre, id, u) = (nombre_rack.clone(), id.clone(), if sube { u.saturating_sub(1).max(1) } else { u + 1 });
            accion = Some(Box::new(move |t, _| { t.mover(&nombre, &id, u); }));
        }
        if ui.ctx().input(|i| i.key_pressed(Key::Delete)) {
            if let Some(n) = est.cable_sel.take() {
                let nombre = nombre_rack.clone();
                accion = Some(Box::new(move |t, _| t.quitar_cable(&nombre, n)));
            } else if let Some(c) = est.corriente_sel.take().and_then(|n| rack.energia.get(n)) {
                let (nombre, id, fuente) = (nombre_rack.clone(), c.0.clone(), c.1);
                accion = Some(Box::new(move |t, _| t.desenchufar(&nombre, &id, fuente)));
            } else if let Some(id) = est.equipo_sel.clone().filter(|id| rack.tiene(id)) {
                *dialogo = Some(Dialogo::Sacar { rack: nombre_rack.clone(), id });
            }
        }
    }
    if let Some(f) = nuevo_foco {
        taller.foco = Some(f);
    }
    if let Some(a) = accion {
        a(taller, est);
    }

    ui.add(egui::Label::new(egui::RichText::new(&texto_info).weak()).truncate()).on_hover_text(texto_info);
    abrir_en_switch
}

fn exportar(taller: &Taller, rack: &str, dialogo: &mut Option<Dialogo>, carpeta: &std::path::Path, pdf: bool) {
    let Some(r) = taller.rack(rack) else { return };
    let (que, extension) = if pdf { ("PDF", "pdf") } else { ("Excel", "xlsx") };
    let Some(ruta) = rfd::FileDialog::new().add_filter(que, &[extension]).set_directory(carpeta)
        .set_file_name(format!("Rack {}.{extension}", archivo(rack).trim_end_matches(".json"))).save_file() else { return };
    let guardado = if pdf { crate::informe::guardar(taller, r, &ruta).map_err(|e| e.to_string()) }
                   else { crate::excel::exportar_rack(taller, r, &ruta).map_err(|e| e.to_string()) };
    match guardado {
        Ok(()) => abrir(&ruta.display().to_string()),
        Err(e) => *dialogo = Some(Dialogo::Mensaje { titulo: format!("No pude guardar el {que}"),
                                                     texto: format!("{e}\n\nSi lo tenés abierto en otro programa, cerralo y exportá de nuevo.") }),
    }
}
