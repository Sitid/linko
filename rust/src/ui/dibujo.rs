//! El frente de un switch o una patchera como se ve en el rack: orejas con tornillos, placa con nombre y LEDs, bocas
//! RJ45 con traba y contactos, jaulas SFP, y la bota del cable (con el color del grupo) en cada puerto ocupado.
//! Lo usan las dos pestañas: en «Switch» en grande y en «Rack» a la escala del zoom.

use super::comun::*;
use crate::modelo::Switch;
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

/// Dibuja el equipo en `r` y devuelve el rectángulo de la boca de cada puerto (para el mouse).
pub fn equipo(p: &Painter, r: Rect, sw: &Switch, ocupado: Ocupado, ahora: f64) -> HashMap<i32, Rect> {
    let patchera = sw.es_patchera();
    let h = r.height();
    // los detalles chicos (contactos, LEDs, rótulos) aparecen de a poco con el zoom, no de golpe
    let detalle = ((h - 30.0) / 8.0).clamp(0.0, 1.0);
    p.rect_filled(r.translate(Vec2::new(0.0, h * 0.04)), 2.0, Color32::from_black_alpha(60)); // sombra
    let oreja = r.width() * 0.035;
    let (metal_a, metal_b) = if patchera { (Color32::from_rgb(0xdd, 0xe0, 0xe4), Color32::from_rgb(0xb4, 0xb9, 0xc0)) }
                             else { (Color32::from_rgb(0x4a, 0x50, 0x59), Color32::from_rgb(0x23, 0x27, 0x2d)) };
    for x in [r.left(), r.right() - oreja] {
        let o = Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(oreja, h));
        degrade(p, o, mezclar(metal_a, Color32::WHITE, 0.15), metal_b);
        for f in if h > 26.0 { [0.25, 0.75].as_slice() } else { [0.5].as_slice() } {
            let c = Pos2::new(o.center().x, o.top() + h * f);
            let radio = (h * 0.07).clamp(1.0, 5.0);
            p.circle_filled(c, radio, Color32::from_rgb(0x0b, 0x0d, 0x10));
            p.circle_stroke(c, radio, Stroke::new(0.8, Color32::from_rgb(0x9a, 0xa0, 0xa8)));
        }
    }
    let cuerpo = Rect::from_min_max(Pos2::new(r.left() + oreja, r.top()), Pos2::new(r.right() - oreja, r.bottom()));
    degrade(p, cuerpo, metal_a, metal_b);
    p.line_segment([cuerpo.left_top(), cuerpo.right_top()], Stroke::new(1.0, Color32::from_white_alpha(50)));
    p.rect_stroke(cuerpo, 0.0, Stroke::new(1.0, Color32::from_black_alpha(140)), StrokeKind::Inside);

    // placa con el nombre y los LEDs del equipo
    let placa = cuerpo.width() * if patchera { 0.10 } else { 0.13 };
    let tinta_placa = if patchera { Color32::from_rgb(0x1f, 0x29, 0x37) } else { Color32::from_rgb(0xf3, 0xf4, 0xf6) };
    let t_nombre = (h * 0.17).min(22.0);
    let zona_placa = Rect::from_min_size(cuerpo.min + Vec2::new(cuerpo.width() * 0.012, 0.0), Vec2::new(placa, h));
    let rotulo = Rotulo::new(t_nombre, true, 5.0);
    if rotulo.se_ve() {
        let nombre = rotulo.recortar(p, &sw.nombre, placa * 0.95);
        rotulo.dibujar(p, zona_placa.left_center() - Vec2::new(0.0, h * 0.1), Align2::LEFT_CENTER, &nombre, tinta_placa, false);
        let sub = if patchera { format!("Patchera · {} tomas", sw.cobre) }
                  else { format!("{} puertos{}", sw.cobre, if sw.sfp > 0 { format!(" + {} SFP", sw.sfp) } else { String::new() }) };
        let chico = Rotulo::new(t_nombre * 0.62, false, 5.0 * 0.62);
        chico.dibujar(p, zona_placa.left_center() + Vec2::new(0.0, h * 0.14), Align2::LEFT_CENTER, &chico.recortar(p, &sub, placa * 0.95),
                      mezclar(tinta_placa, metal_b, 0.4), false);
    }
    if !patchera {
        for (i, texto) in ["PWR", "SYS"].iter().enumerate() {
            let c = Pos2::new(zona_placa.left() + h * 0.08 + i as f32 * h * 0.32, cuerpo.top() + h * 0.18);
            p.circle_filled(c, (h * 0.035).max(0.8), Color32::from_rgb(0x4a, 0xde, 0x80));
            Rotulo::new(h * 0.08, false, 0.0).por(detalle).dibujar(p, c + Vec2::new(h * 0.06, 0.0), Align2::LEFT_CENTER, texto,
                                                                   mezclar(tinta_placa, metal_b, 0.5), false);
        }
    }

    // bocas, en grupos de 12 (6 columnas) y los SFP aparte
    let derecha = cuerpo.width() * if patchera { 0.02 } else { 0.05 };
    let zona = Rect::from_min_max(Pos2::new(zona_placa.right() + cuerpo.width() * 0.01, cuerpo.top()),
                                  Pos2::new(cuerpo.right() - derecha, cuerpo.bottom()));
    let columnas = sw.columnas() as f32;
    let grupos = (columnas / 6.0).ceil().max(1.0);
    let sfp_col = sw.sfp.div_ceil(2) as f32;
    let unidades = columnas + (grupos - 1.0) * 0.35 + if sfp_col > 0.0 { 0.8 + sfp_col * 1.3 } else { 0.0 };
    let u = zona.width() * 0.98 / unidades;
    let filas = sw.filas() as f32;
    let alto_p = (u * if patchera { 0.62 } else { 0.78 }).min(h * 0.62 / filas).min(h * 0.34);
    let separacion = h * 0.07;
    let arriba = zona.center().y - (filas * alto_p + (filas - 1.0) * separacion) / 2.0 + if patchera { h * 0.06 } else { 0.0 };
    let mut bocas = HashMap::new();
    for puerto in sw.ids() {
        let (col, fila) = sw.lugar(puerto);
        let x = if puerto > 0 { zona.left() + col as f32 * u + (col / 6) as f32 * 0.35 * u }
                else { zona.left() + (columnas + (grupos - 1.0) * 0.35 + 0.8) * u + col as f32 * 1.3 * u };
        let ancho = if puerto > 0 { u * 0.86 } else { u * 1.15 };
        let caja = Rect::from_min_size(Pos2::new(x, arriba + fila as f32 * (alto_p + separacion)), Vec2::new(ancho, alto_p));
        let abajo = fila % 2 == 1 && !patchera;
        let boca = if puerto < 0 { sfp(p, caja, ocupado(puerto)) }
                   else if patchera { keystone(p, caja, ocupado(puerto), detalle) }
                   else { rj45(p, caja, abajo, ocupado(puerto), detalle, ahora + puerto as f64 * 0.37) };
        let t = (alto_p * 0.3).min(11.0);
        let numero = Rotulo::new(t, true, 5.0);
        if numero.se_ve() {
            let pos = if patchera { Pos2::new(caja.center().x, caja.top() - t * 0.9) }
                      else if abajo { Pos2::new(caja.center().x, caja.bottom() + t * 0.75) }
                      else { Pos2::new(caja.center().x, caja.top() - t * 0.75) };
            let color = if patchera { Color32::from_rgb(0x37, 0x41, 0x51) } else { Color32::from_rgb(0xc8, 0xcd, 0xd4) };
            numero.dibujar(p, pos, Align2::CENTER_CENTER, &sw.numero(puerto).to_string(), color, false);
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
