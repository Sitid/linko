//! El frente de un switch o una patchera como se ve en el rack: orejas con tornillos, placa con nombre y LEDs, bocas
//! RJ45 con traba y contactos, jaulas SFP, y la bota del cable (con el color del grupo) en cada puerto ocupado.
//! Lo usan las dos pestañas: en «Switch» en grande y en «Rack» a la escala del zoom, en 2D y en 3D (`rack3d` proyecta
//! este mismo dibujo). Con un modelo del catálogo lleva los colores de su marca; los servidores, las UPS y lo demás
//! tienen su propio frente, y todos, una cara de atrás.

use super::comun::*;
use crate::modelo::*;
use egui::epaint::Mesh;
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;

/// Ancho / alto de una unidad de rack (19" por 1,75").
pub const PROPORCION_1U: f32 = 10.86;

/// Rectángulo con degradado de arriba hacia abajo.
pub fn degrade(p: &Painter, r: Rect, arriba: Color32, abajo: Color32) {
    let mut m = Mesh::default();
    for (pos, c) in [(r.left_top(), arriba), (r.right_top(), arriba), (r.right_bottom(), abajo), (r.left_bottom(), abajo)] {
        m.colored_vertex(pos, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

fn oscurecer(c: Color32, f: f32) -> Color32 {
    mezclar(c, Color32::BLACK, f)
}

/// Qué tiene enchufado un puerto: el color del grupo y el nombre a escribir (vacío: no se escribe nada).
pub type Ocupado<'a> = &'a dyn Fn(i32) -> Option<(Color32, String)>;

/// La sombra de un equipo sobre la mesa (en 3D no va: ahí el equipo tiene cuerpo).
pub fn sombra(p: &Painter, r: Rect, sw: &Switch) {
    p.rect_filled(r.translate(Vec2::new(0.0, r.height() * 0.04 / sw.alto() as f32)), 2.0, Color32::from_black_alpha(60));
}

/// Los colores con que se dibuja: (chapa arriba, chapa abajo, acento). Sin modelo, los de siempre.
fn chapa(sw: &Switch) -> (Color32, Color32, Option<Color32>) {
    match sw.del_catalogo() {
        Some(m) if m.marca != "Genérico" => {
            let (cuerpo, acento) = crate::catalogo::colores(m.marca);
            (mezclar(c32(cuerpo), Color32::WHITE, 0.10), oscurecer(c32(cuerpo), 0.22), Some(c32(acento)))
        }
        _ if sw.es_patchera() => (Color32::from_rgb(0xdd, 0xe0, 0xe4), Color32::from_rgb(0xb4, 0xb9, 0xc0), None),
        _ => (Color32::from_rgb(0x4a, 0x50, 0x59), Color32::from_rgb(0x23, 0x27, 0x2d), None),
    }
}

/// El color de la tapa y los costados, para el cuerpo en 3D.
pub fn color_cuerpo(sw: &Switch) -> Color32 {
    let (a, b, _) = chapa(sw);
    if sw.sin_bocas() || sw.es_patchera() { Color32::from_rgb(0x55, 0x5b, 0x63) } else { mezclar(mezclar(a, b, 0.5), Color32::from_rgb(0x8a, 0x90, 0x98), 0.35) }
}

struct Reparto {
    cuerpo: Rect,
    placa: Rect,
    derecha: f32,
    cajas: Vec<(i32, Rect)>,
}

/// Dónde va cada cosa en el frente de un equipo con bocas: la placa del nombre y las bocas, en grupos de 12 (6 columnas),
/// con los SFP aparte.
fn reparto(sw: &Switch, r: Rect) -> Reparto {
    let patchera = sw.es_patchera();
    let h = r.height();
    let oreja = r.width() * 0.035;
    let cuerpo = Rect::from_min_max(Pos2::new(r.left() + oreja, r.top()), Pos2::new(r.right() - oreja, r.bottom()));
    let ancho_placa = cuerpo.width() * if patchera { 0.10 } else { 0.13 };
    let placa = Rect::from_min_size(cuerpo.min + Vec2::new(cuerpo.width() * 0.012, 0.0), Vec2::new(ancho_placa, h));
    let derecha = cuerpo.width() * if patchera { 0.02 } else { 0.05 };
    let zona = Rect::from_min_max(Pos2::new(placa.right() + cuerpo.width() * 0.01, cuerpo.top()),
                                  Pos2::new(cuerpo.right() - derecha, cuerpo.bottom()));
    let columnas = sw.columnas() as f32;
    let grupos = (columnas / 6.0).ceil().max(1.0);
    let sfp_col = sw.sfp.div_ceil(2) as f32;
    let unidades = columnas + (grupos - 1.0) * 0.35 + if sfp_col > 0.0 { 0.8 + sfp_col * 1.3 } else { 0.0 };
    // con pocas bocas no se agrandan más que las de un equipo de 24
    let u = zona.width() * 0.98 / unidades.max(18.0);
    let filas = sw.filas() as f32;
    let alto_p = (u * if patchera { 0.62 } else { 0.78 }).min(h * 0.62 / filas).min(h * 0.34);
    let separacion = h * 0.07;
    let arriba = zona.center().y - (filas * alto_p + (filas - 1.0) * separacion) / 2.0 + if patchera { h * 0.06 } else { 0.0 };
    let cajas = sw.ids().into_iter().map(|puerto| {
        let (col, fila) = sw.lugar(puerto);
        let x = if puerto > 0 { zona.left() + col as f32 * u + (col / 6) as f32 * 0.35 * u }
                else { zona.left() + (columnas + (grupos - 1.0) * 0.35 + 0.8) * u + col as f32 * 1.3 * u };
        let ancho = if puerto > 0 { u * 0.86 } else { u * 1.15 };
        (puerto, Rect::from_min_size(Pos2::new(x, arriba + fila as f32 * (alto_p + separacion)), Vec2::new(ancho, alto_p)))
    }).collect();
    Reparto { cuerpo, placa, derecha, cajas }
}

/// Dónde está cada boca en la cara que las tiene: el frente, o la de atrás (vista desde atrás) en los que las llevan ahí.
pub fn cajas(sw: &Switch, r: Rect) -> Vec<(i32, Rect)> {
    if !sw.bocas_atras() {
        return if sw.sin_bocas() { vec![] } else { reparto(sw, r).cajas };
    }
    let hu = r.height() / sw.alto() as f32; // una unidad
    let lado = hu * 0.40;
    let paso = (hu * 0.5).min(r.width() * 0.42 / (sw.cobre as f32 + sw.sfp as f32 * 1.25).max(1.0));
    sw.ids().into_iter().map(|p| {
        let x = r.left() + r.width() * 0.30
            + if p > 0 { (p - 1) as f32 * paso } else { sw.cobre as f32 * paso + hu * 0.15 + (-p - 1) as f32 * paso * 1.25 };
        let ancho = if p > 0 { (paso * 0.86).min(lado * 1.1) } else { paso * 1.12 };
        (p, Rect::from_min_size(Pos2::new(x, r.bottom() - hu * 0.68), Vec2::new(ancho, lado)))
    }).collect()
}

/// Las entradas de corriente en la cara de atrás: de a dos por fila, desde abajo a la derecha.
pub fn enchufes(sw: &Switch, r: Rect) -> Vec<Rect> {
    let hu = r.height() / sw.alto() as f32;
    let cuantas = sw.fuentes().max((sw.tipo == UPS_T) as u32).min(2 * sw.alto());
    (0..cuantas).map(|i| Rect::from_center_size(Pos2::new(r.right() - hu * (0.6 + (i % 2) as f32 * 1.1), r.bottom() - hu * (0.5 + (i / 2) as f32)),
                                                Vec2::new(hu * 0.62, hu * 0.46))).collect()
}

/// Las tomas de una PDU (en su frente) o de una UPS (en la cara de atrás).
pub fn tomas(sw: &Switch, r: Rect) -> Vec<Rect> {
    let n = sw.tomas();
    if n == 0 {
        return vec![];
    }
    let en_filas = |zona: Rect, columnas: u32, tam: Vec2| (0..n).map(|i| {
        let paso = Vec2::new(zona.width() / columnas as f32, zona.height() / n.div_ceil(columnas) as f32);
        Rect::from_center_size(zona.min + Vec2::new(((i % columnas) as f32 + 0.5) * paso.x, ((i / columnas) as f32 + 0.5) * paso.y), tam.min(paso * 0.86))
    }).collect();
    if sw.vertical() {
        let zona = Rect::from_min_max(r.min + Vec2::new(r.width() * 0.1, r.width() * 1.6), r.max - Vec2::new(r.width() * 0.1, r.width() * 0.9));
        return en_filas(zona, if n > 24 { 2 } else { 1 }, Vec2::new(r.width() * 0.5, r.width() * 0.6));
    }
    let hu = r.height() / sw.alto() as f32;
    let zona = match (sw.tipo.as_str(), sw.alto()) {
        (UPS_T, 1) => Rect::from_min_max(r.min + Vec2::new(r.width() * 0.38, hu * 0.2), Pos2::new(r.right() - hu * 3.1, r.bottom() - hu * 0.2)),
        (UPS_T, _) => Rect::from_min_size(r.min + Vec2::new(r.width() * 0.25, hu * 0.12), Vec2::new(r.width() * 0.73, hu * 0.76)),
        _ => Rect::from_min_max(r.min + Vec2::new(r.width() * 0.18, hu * 0.12), r.max - Vec2::new(r.width() * 0.035 + hu * 0.45, hu * 0.12)),
    };
    en_filas(zona, n, Vec2::new(hu * 0.72, hu * 0.56))
}

/// Una toma C13: el hueco y sus tres contactos.
fn toma(p: &Painter, t: Rect) {
    p.rect_filled(t, 0.0, Color32::from_rgb(0x0b, 0x0d, 0x10));
    p.rect_stroke(t, 0.0, Stroke::new((t.height() * 0.05).clamp(0.4, 1.0), Color32::from_rgb(0x6b, 0x72, 0x7b)), StrokeKind::Inside);
    if t.height() > 7.0 {
        for (dx, dy) in [(-0.24, 0.1), (0.24, 0.1), (0.0, -0.18)] {
            p.rect_filled(Rect::from_center_size(t.center() + Vec2::new(dx * t.width(), dy * t.height()), Vec2::new(t.width() * 0.08, t.height() * 0.27)), 0.0,
                          Color32::from_rgb(0xb8, 0xbd, 0xc4));
        }
    }
}

/// Una PDU vertical, vista desde atrás: el nombre arriba, las tomas en columna y la entrada abajo.
pub fn pdu_vertical(p: &Painter, r: Rect, sw: &Switch) {
    let (a, b, acento) = chapa(sw);
    degrade(p, r, a, b);
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_black_alpha(140)), StrokeKind::Inside);
    if let Some(c) = acento {
        p.rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width(), r.width() * 0.08)), 0.0, c);
    }
    let rotulo = Rotulo::new((r.width() * 0.24).min(20.0), true, 5.0);
    rotulo.dibujar(p, Pos2::new(r.center().x, r.top() + r.width() * 0.45), Align2::CENTER_CENTER, &rotulo.recortar(p, &sw.nombre, r.width() * 0.96), tinta(a), false);
    let pantalla = Rect::from_center_size(Pos2::new(r.center().x, r.top() + r.width() * 1.05), Vec2::new(r.width() * 0.6, r.width() * 0.5));
    p.rect_filled(pantalla, 0.0, Color32::from_rgb(0x16, 0x3a, 0x5f));
    Rotulo::new((r.width() * 0.2).min(16.0), true, 5.0).dibujar(p, pantalla.center(), Align2::CENTER_CENTER,
        &format!("{} A", sw.del_catalogo().map_or(0, |m| (m.entrega as f32 / 230.0).round() as u32)), Color32::from_rgb(0xbf, 0xe3, 0xff), false);
    for t in tomas(sw, r) {
        toma(p, t);
    }
}

/// La cara donde están las bocas (la pestaña «Switch» muestra esa).
pub fn cara_con_bocas(p: &Painter, r: Rect, sw: &Switch, ocupado: Ocupado, ahora: f64) -> HashMap<i32, Rect> {
    if sw.bocas_atras() { trasera(p, r, sw, ocupado, ahora) } else { equipo(p, r, sw, ocupado, ahora) }
}

/// Dibuja el frente en `r` y devuelve el rectángulo de la boca de cada puerto (para el mouse).
pub fn equipo(p: &Painter, r: Rect, sw: &Switch, ocupado: Ocupado, ahora: f64) -> HashMap<i32, Rect> {
    let patchera = sw.es_patchera();
    let h = r.height();
    let hu = h / sw.alto() as f32; // lo que mide una unidad: los tamaños salen de acá
    // los detalles chicos (contactos, LEDs, rótulos) aparecen de a poco con el zoom, no de golpe
    let detalle = ((hu - 30.0) / 8.0).clamp(0.0, 1.0);
    let (metal_a, metal_b, acento) = chapa(sw);
    let Reparto { cuerpo, placa, derecha, cajas } = reparto(sw, r);
    for x in [r.left(), cuerpo.right()] {
        let o = Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(r.width() * 0.035, h));
        degrade(p, o, mezclar(metal_a, Color32::WHITE, 0.15), metal_b);
        for f in if h > 26.0 { [0.25, 0.75].as_slice() } else { [0.5].as_slice() } {
            let c = Pos2::new(o.center().x, o.top() + h * f);
            let radio = (hu * 0.07).clamp(1.0, 5.0);
            p.circle_filled(c, radio, Color32::from_rgb(0x0b, 0x0d, 0x10));
            p.circle_stroke(c, radio, Stroke::new(0.8, Color32::from_rgb(0x9a, 0xa0, 0xa8)));
        }
    }
    degrade(p, cuerpo, metal_a, metal_b);
    p.line_segment([cuerpo.left_top(), cuerpo.right_top()], Stroke::new(1.0, Color32::from_white_alpha(50)));
    p.rect_stroke(cuerpo, 0.0, Stroke::new(1.0, Color32::from_black_alpha(140)), StrokeKind::Inside);
    if let Some(a) = acento {
        // la franja de la marca, contra la oreja
        p.rect_filled(Rect::from_min_size(cuerpo.min, Vec2::new(cuerpo.width() * 0.006, h)), 0.0, a);
    }
    if sw.sin_bocas() || sw.bocas_atras() {
        frente_sin_bocas(p, r, cuerpo, placa, sw, hu, detalle);
        return HashMap::new();
    }
    nombre_en_placa(p, placa, sw, hu, tinta(mezclar(metal_a, metal_b, 0.5)), mezclar(metal_a, metal_b, 0.5), acento);
    if !patchera {
        for (i, texto) in ["PWR", "SYS"].iter().enumerate() {
            let c = Pos2::new(placa.left() + hu * 0.08 + i as f32 * hu * 0.32, cuerpo.top() + hu * 0.15);
            p.circle_filled(c, (hu * 0.035).max(0.8), Color32::from_rgb(0x4a, 0xde, 0x80));
            Rotulo::new(hu * 0.08, false, 0.0).por(detalle).dibujar(p, c + Vec2::new(hu * 0.06, 0.0), Align2::LEFT_CENTER, texto,
                                                                    mezclar(tinta(metal_a), metal_b, 0.4), false);
        }
    }
    let alto_p = cajas.first().map_or(0.0, |(_, c)| c.height());
    let color_numero = if patchera && acento.is_none() { Color32::from_rgb(0x37, 0x41, 0x51) } else { mezclar(tinta(metal_a), metal_b, 0.2) };
    let mut bocas = HashMap::new();
    for (puerto, caja) in cajas {
        let abajo = sw.lugar(puerto).1 % 2 == 1 && !patchera;
        let boca = if puerto < 0 { sfp(p, caja, ocupado(puerto)) }
                   else if patchera { keystone(p, caja, ocupado(puerto), detalle) }
                   else { rj45(p, caja, abajo, ocupado(puerto), detalle, ahora + puerto as f64 * 0.37) };
        let t = (alto_p * 0.3).min(11.0);
        let numero = Rotulo::new(t, true, 5.0);
        if numero.se_ve() {
            let pos = if patchera { Pos2::new(caja.center().x, caja.top() - t * 0.9) }
                      else if abajo { Pos2::new(caja.center().x, caja.bottom() + t * 0.75) }
                      else { Pos2::new(caja.center().x, caja.top() - t * 0.75) };
            numero.dibujar(p, pos, Align2::CENTER_CENTER, &sw.numero(puerto).to_string(), color_numero, false);
        }
        bocas.insert(puerto, boca);
    }
    if !patchera && detalle > 0.0 {
        let c = Rect::from_center_size(Pos2::new(cuerpo.right() - derecha * 0.5, cuerpo.center().y), Vec2::new(derecha * 0.5, alto_p * 0.8));
        p.rect_filled(c, 1.0, Color32::from_rgb(0x1d, 0x4e, 0xd8).gamma_multiply(detalle)); // consola
        p.rect_filled(c.shrink(c.width() * 0.18), 0.0, Color32::from_rgb(0x05, 0x06, 0x08).gamma_multiply(detalle));
    }
    bocas
}

/// La placa: el nombre del equipo y abajo la marca y el modelo (o cuántas bocas tiene, si es genérico).
fn nombre_en_placa(p: &Painter, placa: Rect, sw: &Switch, hu: f32, letra: Color32, fondo: Color32, acento: Option<Color32>) {
    let t = (hu * 0.17).min(22.0);
    let rotulo = Rotulo::new(t, true, 5.0);
    if !rotulo.se_ve() {
        return;
    }
    let ancho = placa.width() * 0.95;
    let centro = placa.left_center();
    rotulo.dibujar(p, centro - Vec2::new(0.0, hu * 0.1), Align2::LEFT_CENTER, &rotulo.recortar(p, &sw.nombre, ancho), letra, false);
    let chico = Rotulo::new(t * 0.62, false, 5.0 * 0.62);
    let renglon = |n: f32, texto: &str, color: Color32, r: &Rotulo| {
        r.dibujar(p, centro + Vec2::new(0.0, hu * (0.08 + n * 0.14)), Align2::LEFT_CENTER, &r.recortar(p, texto, ancho), color, false);
    };
    let apagada = mezclar(letra, fondo, 0.25);
    match sw.del_catalogo() {
        Some(m) if acento.is_some() => {
            // el acento sobre la chapa no siempre se lee: la marca va con la letra de la placa y la franja da el color
            renglon(0.0, &m.marca.to_uppercase(), letra, &Rotulo::new(t * 0.62, true, 5.0 * 0.62));
            renglon(1.0, m.nombre, apagada, &chico);
        }
        _ if sw.es_patchera() => renglon(0.45, &format!("Patchera · {} tomas", sw.cobre), apagada, &chico),
        Some(m) => renglon(0.45, m.nombre, apagada, &chico),
        None => renglon(0.45, &format!("{} puertos{}", sw.cobre, if sw.sfp > 0 { format!(" + {} SFP", sw.sfp) } else { String::new() }), apagada, &chico),
    }
}

/// Ranuras de ventilación.
fn rejilla(p: &Painter, r: Rect, paso: f32, color: Color32) {
    let mut x = r.left() + paso * 0.5;
    while x < r.right() && paso > 1.5 {
        p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], Stroke::new(paso * 0.45, color));
        x += paso;
    }
}

/// El frente de lo que no tiene bocas adelante: servidores, discos, UPS, zapatillas, organizadores, bandejas y tapas.
#[allow(clippy::too_many_arguments)]
fn frente_sin_bocas(p: &Painter, orejas: Rect, cuerpo: Rect, placa: Rect, sw: &Switch, hu: f32, detalle: f32) {
    let (metal_a, metal_b, acento) = chapa(sw);
    let (fondo, letra) = (mezclar(metal_a, metal_b, 0.5), tinta(mezclar(metal_a, metal_b, 0.5)));
    let negro = Color32::from_rgb(0x0b, 0x0d, 0x10);
    let zona = Rect::from_min_max(Pos2::new(placa.right() + hu * 0.1, cuerpo.top() + hu * 0.1), cuerpo.max - Vec2::new(hu * 0.45, hu * 0.1));
    match sw.tipo.as_str() {
        SERVIDOR_T | ALMACENAMIENTO | GRABADOR => {
            nombre_en_placa(p, placa, sw, hu, letra, fondo, acento);
            let (cols, filas) = match (sw.tipo.as_str(), sw.alto()) {
                (GRABADOR, _) => (0, 0), // liso, con su lectora de USB
                (ALMACENAMIENTO, 1) => (4, 1),
                (ALMACENAMIENTO, _) => (4, 3),
                (_, 1) => (8, 1),
                (_, 2) => (16, 1),
                _ => (4, 5),
            };
            let bahia = Vec2::new(zona.width() / cols.max(1) as f32, zona.height() / filas.max(1) as f32);
            for (c, f) in (0..cols).flat_map(|c| (0..filas).map(move |f| (c, f))) {
                let b = Rect::from_min_size(zona.min + Vec2::new(c as f32 * bahia.x, f as f32 * bahia.y), bahia).shrink(hu * 0.02);
                p.rect_filled(b, 0.0, negro);
                let b = b.shrink(hu * 0.015);
                degrade(p, b, Color32::from_rgb(0x5a, 0x60, 0x69), Color32::from_rgb(0x2e, 0x33, 0x3a));
                // la manija, del lado angosto, y la luz del disco
                let parada = b.height() > b.width();
                let manija = if parada { Rect::from_min_size(b.min, Vec2::new(b.width(), hu * 0.12)) }
                             else { Rect::from_min_size(b.min, Vec2::new(hu * 0.12, b.height())) };
                p.rect_filled(manija, 0.0, acento.map_or(Color32::from_rgb(0x9a, 0xa0, 0xa8), |a| mezclar(a, metal_b, 0.25)));
                if detalle > 0.0 {
                    let malla = if parada { Rect::from_min_max(b.min + Vec2::new(b.width() * 0.2, hu * 0.2), b.max - Vec2::splat(b.width() * 0.2)) }
                                else { Rect::from_min_max(b.min + Vec2::new(hu * 0.2, b.height() * 0.3), b.max - Vec2::new(hu * 0.25, b.height() * 0.3)) };
                    rejilla(p, malla, hu * 0.05, negro.gamma_multiply(detalle * 0.7));
                    p.circle_filled(b.max - Vec2::splat(hu * 0.06), hu * 0.022, Color32::from_rgb(0x4a, 0xde, 0x80).gamma_multiply(detalle));
                }
            }
            let botones = Pos2::new(cuerpo.right() - hu * 0.22, cuerpo.top() + hu * 0.3);
            p.circle_filled(botones, hu * 0.08, negro);
            p.circle_stroke(botones, hu * 0.08, Stroke::new((hu * 0.02).max(0.6), Color32::from_rgb(0x4a, 0xde, 0x80)));
            if cols == 0 {
                rejilla(p, Rect::from_min_max(Pos2::new(zona.center().x, zona.bottom() - hu * 0.35), zona.max), hu * 0.09, negro.gamma_multiply(0.6));
                p.rect_filled(Rect::from_min_size(Pos2::new(zona.left(), zona.bottom() - hu * 0.3), Vec2::new(hu * 0.32, hu * 0.14)), 0.0, negro);
            }
        }
        UPS_T => {
            nombre_en_placa(p, placa, sw, hu, letra, fondo, acento);
            let pantalla = Rect::from_center_size(cuerpo.center(), Vec2::new(hu * 1.9, hu * 0.72));
            for v in [Rect::from_min_max(zona.min, Pos2::new(pantalla.left() - hu * 0.3, zona.bottom())),
                      Rect::from_min_max(Pos2::new(pantalla.right() + hu * 0.3, zona.top()), zona.max)] {
                rejilla(p, v, hu * 0.1, negro.gamma_multiply(0.75));
            }
            p.rect_filled(pantalla.expand(hu * 0.05), 0.0, negro);
            p.rect_filled(pantalla, 0.0, Color32::from_rgb(0x16, 0x3a, 0x5f));
            let texto = sw.del_catalogo().map_or(String::new(), |m| format!("{} W", m.entrega));
            Rotulo::new((hu * 0.3).min(28.0), true, 6.0).dibujar(p, pantalla.center(), Align2::CENTER_CENTER, &texto, Color32::from_rgb(0xbf, 0xe3, 0xff), false);
        }
        PDU => {
            nombre_en_placa(p, placa, sw, hu, letra, fondo, acento);
            for t in tomas(sw, orejas) {
                toma(p, t);
            }
            p.rect_filled(Rect::from_center_size(Pos2::new(cuerpo.right() - hu * 0.22, zona.center().y), Vec2::new(hu * 0.2, hu * 0.36)), 0.0, Color32::from_rgb(0xd6, 0x28, 0x28));
        }
        ORGANIZADOR => {
            // un canal con dedos, para bajar los cables
            let canal = cuerpo.shrink2(Vec2::new(hu * 0.2, hu * 0.16));
            p.rect_filled(canal, 0.0, negro);
            let paso = canal.width() / 24.0;
            for i in 0..=24 {
                let dedo = Rect::from_center_size(Pos2::new(canal.left() + i as f32 * paso, canal.center().y), Vec2::new(paso * 0.42, canal.height()));
                degrade(p, dedo, Color32::from_rgb(0x55, 0x5b, 0x64), Color32::from_rgb(0x30, 0x35, 0x3c));
            }
        }
        BANDEJA => {
            // se ve el hueco y, abajo, el borde de la bandeja
            let alto = sw.alto() as f32 * hu;
            p.rect_filled(Rect::from_min_max(cuerpo.min, cuerpo.max - Vec2::new(0.0, hu * 0.34)), 0.0, negro);
            rejilla(p, Rect::from_min_max(Pos2::new(cuerpo.left() + hu, cuerpo.top() + alto - hu * 0.24), cuerpo.max - Vec2::new(hu, hu * 0.1)), hu * 0.16, negro);
        }
        _ => {
            // tapa ciega: lisa, con los dobleces marcados
            for y in [cuerpo.top() + hu * 0.12, cuerpo.bottom() - hu * 0.12] {
                p.line_segment([Pos2::new(cuerpo.left(), y), Pos2::new(cuerpo.right(), y)], Stroke::new(1.0, Color32::from_black_alpha(70)));
            }
        }
    }
}

/// La cara de atrás, vista desde atrás: la entrada de corriente, los ventiladores y, en los que las llevan ahí, las bocas.
pub fn trasera(p: &Painter, r: Rect, sw: &Switch, ocupado: Ocupado, ahora: f64) -> HashMap<i32, Rect> {
    let hu = r.height() / sw.alto() as f32;
    let detalle = ((hu - 30.0) / 8.0).clamp(0.0, 1.0);
    let negro = Color32::from_rgb(0x0b, 0x0d, 0x10);
    let (a, b) = (Color32::from_rgb(0x8d, 0x93, 0x9b), Color32::from_rgb(0x63, 0x69, 0x71));
    degrade(p, r, a, b);
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_black_alpha(140)), StrokeKind::Inside);
    if sw.es_patchera() {
        // las regletas donde se impactan los cables
        let zona = r.shrink2(Vec2::new(hu * 0.4, hu * 0.2));
        let paso = zona.width() / sw.columnas() as f32;
        for i in 0..sw.columnas() {
            let bloque = Rect::from_min_size(zona.min + Vec2::new(i as f32 * paso, 0.0), Vec2::new(paso * 0.8, zona.height()));
            p.rect_filled(bloque, 0.0, Color32::from_rgb(0xe8, 0xea, 0xed));
            for (k, c) in [0xf28c28, 0x2f9e44, 0x2f75b5, 0x8a5a2b].into_iter().enumerate() {
                let y = bloque.top() + bloque.height() * (0.18 + k as f32 * 0.21);
                p.line_segment([Pos2::new(bloque.left(), y), Pos2::new(bloque.right(), y)], Stroke::new((hu * 0.05).max(0.5), c32(c)));
            }
        }
    } else if !sw.sin_bocas() || sw.tipo == PDU {
        // el rótulo con el nombre: atrás es lo que dice qué equipo es
        let papel = Rect::from_min_size(r.min + Vec2::new(hu * 0.15, hu * 0.24), Vec2::new(r.width() * 0.2, hu * 0.46));
        p.rect_filled(papel, 0.0, Color32::from_rgb(0xfa, 0xfa, 0xf6));
        let rotulo = Rotulo::new((hu * 0.24).min(20.0), true, 5.0);
        rotulo.dibujar(p, papel.center(), Align2::CENTER_CENTER, &rotulo.recortar(p, &sw.nombre, papel.width() * 0.92), TINTA, false);
        let entradas = enchufes(sw, r);
        for e in &entradas {
            toma(p, *e);
        }
        for t in if sw.tipo == UPS_T { tomas(sw, r) } else { vec![] } {
            toma(p, t);
        }
        let fuentes = entradas.len().min(2);
        // en una UPS alta los ventiladores van abajo: arriba están las tomas
        let alto_ventilador = if sw.tipo == UPS_T { r.bottom() - hu * 0.5 } else { r.top() + hu * 0.5 };
        for i in 0..2 {
            let c = Pos2::new(r.right() - hu * (0.65 + fuentes as f32 * 1.1 + i as f32 * 0.85), alto_ventilador);
            p.circle_filled(c, hu * 0.36, negro);
            for k in 1..4 {
                p.circle_stroke(c, hu * 0.09 * k as f32, Stroke::new((hu * 0.02).max(0.5), Color32::from_rgb(0x7b, 0x81, 0x89)));
            }
        }
    }
    if !sw.bocas_atras() {
        return HashMap::new();
    }
    cajas(sw, r).into_iter().map(|(puerto, caja)| {
        let boca = if puerto < 0 { sfp(p, caja, ocupado(puerto)) } else { rj45(p, caja, false, ocupado(puerto), detalle, ahora + puerto as f64 * 0.37) };
        let numero = Rotulo::new((caja.height() * 0.34).min(11.0), true, 5.0);
        numero.dibujar(p, caja.center_top() - Vec2::new(0.0, caja.height() * 0.25), Align2::CENTER_CENTER, &sw.numero(puerto).to_string(), TINTA, false);
        (puerto, boca)
    }).collect()
}

/// Boca RJ45: marco, abertura con la traba hacia afuera, contactos, LEDs y, si está ocupada, la bota del cable.
fn rj45(p: &Painter, caja: Rect, abajo: bool, ocupado: Option<(Color32, String)>, detalle: f32, fase: f64) -> Rect {
    p.rect_filled(caja, 1.5, Color32::from_rgb(0x2b, 0x2f, 0x36));
    let boca = caja.shrink2(Vec2::new(caja.width() * 0.1, caja.height() * 0.12));
    let negro = Color32::from_rgb(0x05, 0x06, 0x08);
    p.rect_filled(boca, 0.5, negro);
    let traba = Rect::from_center_size(Pos2::new(boca.center().x, if abajo { boca.bottom() } else { boca.top() }),
                                       Vec2::new(boca.width() * 0.38, boca.height() * 0.3));
    p.rect_filled(traba, 0.0, negro);
    let contactos = detalle * ((boca.width() - 14.0) / 4.0).clamp(0.0, 1.0);
    if contactos > 0.0 && ocupado.is_none() {
        let y = if abajo { boca.top() + boca.height() * 0.2 } else { boca.bottom() - boca.height() * 0.2 };
        for i in 0..8 {
            let x = boca.left() + boca.width() * (0.18 + i as f32 * 0.09);
            p.line_segment([Pos2::new(x, y - boca.height() * 0.08), Pos2::new(x, y + boca.height() * 0.08)],
                           Stroke::new(1.0, Color32::from_rgb(0xd4, 0xa5, 0x2c).gamma_multiply(contactos)));
        }
    }
    if detalle > 0.0 {
        let y = if abajo { caja.bottom() - caja.height() * 0.06 } else { caja.top() + caja.height() * 0.06 };
        let lado = (caja.width() * 0.12).clamp(1.5, 5.0);
        let link = ocupado.is_some();
        let actividad = link && (fase * 3.1).sin() > 0.2;
        let verde = if link { Color32::from_rgb(0x4a, 0xde, 0x80) } else { Color32::from_rgb(0x1f, 0x2a, 0x22) };
        let ambar = if actividad { Color32::from_rgb(0xfb, 0xbf, 0x24) } else { Color32::from_rgb(0x2a, 0x25, 0x1c) };
        for (x, color) in [(caja.left() + caja.width() * 0.13, verde), (caja.right() - caja.width() * 0.13, ambar)] {
            p.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::splat(lado)), 0.5, color.gamma_multiply(detalle));
        }
    }
    if let Some((color, texto)) = ocupado {
        bota(p, boca, color, &texto, abajo);
    }
    boca
}

/// La bota del cable enchufado: el color del grupo, con la traba más oscura y el nombre si entra.
fn bota(p: &Painter, boca: Rect, color: Color32, texto: &str, abajo: bool) {
    let b = boca.expand2(Vec2::new(boca.width() * 0.04, boca.height() * 0.02));
    degrade(p, b, mezclar(color, Color32::WHITE, 0.25), oscurecer(color, 0.25));
    let clip = Rect::from_min_size(Pos2::new(b.center().x - b.width() * 0.2, if abajo { b.bottom() - b.height() * 0.22 } else { b.top() }),
                                   Vec2::new(b.width() * 0.4, b.height() * 0.22));
    p.rect_filled(clip, 0.0, oscurecer(color, 0.45));
    let rotulo = Rotulo::new((b.height() * 0.3).min(13.0), false, 6.0);
    if texto.is_empty() || !rotulo.se_ve() {
        return;
    }
    let parado = b.width() < b.height() * 0.9 && b.width() < 44.0;
    let t = rotulo.recortar(p, texto, if parado { b.height() * 0.95 } else { b.width() * 0.94 });
    rotulo.dibujar(p, b.center(), Align2::CENTER_CENTER, &t, tinta(color), parado);
}

/// Jaula SFP: marco plateado, ranura oscura y, si hay módulo, su manija con el color del grupo.
fn sfp(p: &Painter, caja: Rect, ocupado: Option<(Color32, String)>) -> Rect {
    degrade(p, caja, Color32::from_rgb(0xd6, 0xd9, 0xde), Color32::from_rgb(0x86, 0x8c, 0x94));
    let ranura = caja.shrink2(Vec2::new(caja.width() * 0.1, caja.height() * 0.16));
    p.rect_filled(ranura, 0.0, Color32::from_rgb(0x0b, 0x0d, 0x10));
    if let Some((color, texto)) = ocupado {
        degrade(p, ranura.shrink(ranura.height() * 0.08), Color32::from_rgb(0xb8, 0xbd, 0xc4), Color32::from_rgb(0x6b, 0x72, 0x7b));
        let manija = Rect::from_min_size(Pos2::new(ranura.left(), ranura.bottom() - ranura.height() * 0.34),
                                         Vec2::new(ranura.width(), ranura.height() * 0.34));
        p.rect_filled(manija, 0.0, color);
        let rotulo = Rotulo::new((ranura.height() * 0.3).min(12.0), false, 6.0);
        if rotulo.se_ve() && !texto.is_empty() {
            let t = rotulo.recortar(p, &texto, ranura.width() * 0.92);
            rotulo.dibujar(p, ranura.center() - Vec2::new(0.0, ranura.height() * 0.12), Align2::CENTER_CENTER, &t,
                           Color32::from_rgb(0x11, 0x18, 0x27), false);
        }
    }
    ranura
}

/// Toma de patchera (keystone): marco, boca y, si tiene algo del otro lado del cable, el marco con el color del grupo.
fn keystone(p: &Painter, caja: Rect, ocupado: Option<(Color32, String)>, detalle: f32) -> Rect {
    let marco = ocupado.as_ref().map(|(c, _)| *c).unwrap_or(Color32::from_rgb(0xf4, 0xf5, 0xf6));
    p.rect_filled(caja, 1.0, marco);
    p.rect_stroke(caja, 1.0, Stroke::new(1.0, Color32::from_black_alpha(90)), StrokeKind::Inside);
    let boca = caja.shrink2(Vec2::new(caja.width() * 0.2, caja.height() * 0.2));
    p.rect_filled(boca, 0.5, Color32::from_rgb(0x08, 0x09, 0x0b));
    let traba = detalle * ((boca.width() - 10.0) / 4.0).clamp(0.0, 1.0);
    if traba > 0.0 {
        let r = Rect::from_center_size(Pos2::new(boca.center().x, boca.top()), Vec2::new(boca.width() * 0.4, boca.height() * 0.25));
        p.rect_filled(r, 0.0, Color32::from_rgb(0x08, 0x09, 0x0b).gamma_multiply(traba));
    }
    if let Some((color, texto)) = ocupado {
        let tam = (caja.height() * 0.22).min(11.0);
        let rotulo = Rotulo::new(tam, false, 6.0);
        if rotulo.se_ve() && !texto.is_empty() {
            let t = rotulo.recortar(p, &texto, caja.width() * 1.1);
            rotulo.dibujar(p, Pos2::new(caja.center().x, caja.bottom() + tam * 0.8), Align2::CENTER_CENTER, &t, oscurecer(color, 0.5), false);
        }
    }
    boca
}
