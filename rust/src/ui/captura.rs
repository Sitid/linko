//! Fotos de la ventana sin pantalla, para revisar el diseño: egui arma los triángulos y acá se pintan en la CPU y se
//! guardan como .bmp. `cargo test --lib captura -- --ignored`; la carpeta de datos sale de IDENTIFICAR_EQUIPO_CARPETA
//! (usá una copia) y las fotos van a CAPTURAS.

use super::*;
use eframe::App as _;
use egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId};
use egui::{ColorImage, Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::path::Path;

const ANCHO: usize = 1440;
const ALTO: usize = 860;

fn aplicar(tex: &mut HashMap<TextureId, ColorImage>, delta: &egui::TexturesDelta) {
    for (id, d) in delta.set.iter().flat_map(|(id, lista)| lista.iter().map(move |d| (id, d))) {
        let ImageData::Color(img) = &d.image;
        match d.pos {
            None => { tex.insert(*id, (**img).clone()); }
            Some([x0, y0]) => {
                let t = tex.get_mut(id).expect("textura parcial sin la entera");
                for y in 0..img.size[1] {
                    for x in 0..img.size[0] {
                        t.pixels[(y0 + y) * t.size[0] + x0 + x] = img.pixels[y * img.size[0] + x];
                    }
                }
            }
        }
    }
    for id in &delta.free {
        tex.remove(id);
    }
}

fn muestra(t: &ColorImage, uv: Pos2) -> [f32; 4] {
    let [w, h] = t.size;
    let (x, y) = (uv.x * w as f32 - 0.5, uv.y * h as f32 - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let px = |xi: f32, yi: f32| {
        let (xi, yi) = ((xi as isize).clamp(0, w as isize - 1) as usize, (yi as isize).clamp(0, h as isize - 1) as usize);
        t.pixels[yi * w + xi].to_array().map(|c| c as f32 / 255.0)
    };
    let (a, b, c, d) = (px(x0, y0), px(x0 + 1.0, y0), px(x0, y0 + 1.0), px(x0 + 1.0, y0 + 1.0));
    std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
}

fn pintar(prims: &[ClippedPrimitive], tex: &HashMap<TextureId, ColorImage>) -> Vec<[f32; 3]> {
    let mut px = vec![[1.0f32; 3]; ANCHO * ALTO];
    let borde = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    for cp in prims {
        let Primitive::Mesh(m) = &cp.primitive else { continue };
        let Some(t) = tex.get(&m.texture_id) else { continue };
        let clip = cp.clip_rect.intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(ANCHO as f32, ALTO as f32)));
        for tri in m.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| m.vertices[i as usize]);
            let area = borde(a.pos, b.pos, c.pos);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = a.pos.x.min(b.pos.x).min(c.pos.x).max(clip.min.x).floor() as usize;
            let x1 = a.pos.x.max(b.pos.x).max(c.pos.x).min(clip.max.x).ceil() as usize;
            let y0 = a.pos.y.min(b.pos.y).min(c.pos.y).max(clip.min.y).floor() as usize;
            let y1 = a.pos.y.max(b.pos.y).max(c.pos.y).min(clip.max.y).ceil() as usize;
            for y in y0..y1.min(ALTO) {
                for x in x0..x1.min(ANCHO) {
                    let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let (wa, wb) = (borde(b.pos, c.pos, p) / area, borde(c.pos, a.pos, p) / area);
                    let wc = 1.0 - wa - wb;
                    if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                        continue;
                    }
                    let uv = Pos2::new(a.uv.x * wa + b.uv.x * wb + c.uv.x * wc, a.uv.y * wa + b.uv.y * wb + c.uv.y * wc);
                    let s = muestra(t, uv);
                    let (ca, cb, cc) = (a.color.to_array(), b.color.to_array(), c.color.to_array());
                    let col: [f32; 4] = std::array::from_fn(|i| (ca[i] as f32 * wa + cb[i] as f32 * wb + cc[i] as f32 * wc) / 255.0 * s[i]);
                    let d = &mut px[y * ANCHO + x];
                    for i in 0..3 {
                        d[i] = col[i] + d[i] * (1.0 - col[3]);
                    }
                }
            }
        }
    }
    px
}

fn bmp(ruta: &Path, px: &[[f32; 3]]) {
    let fila = (ANCHO * 3 + 3) & !3;
    let tam = 54 + fila * ALTO;
    let mut b = Vec::with_capacity(tam);
    b.extend(b"BM");
    b.extend((tam as u32).to_le_bytes());
    b.extend([0u8; 4]);
    b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((ANCHO as i32).to_le_bytes());
    b.extend((ALTO as i32).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.extend([0u8; 24]);
    for y in (0..ALTO).rev() {
        for x in 0..ANCHO {
            let [r, g, a] = px[y * ANCHO + x].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            b.extend([a, g, r]);
        }
        b.extend(vec![0u8; fila - ANCHO * 3]);
    }
    std::fs::write(ruta, b).unwrap();
}

#[test]
#[ignore]
fn captura() {
    let carpeta = std::path::PathBuf::from(std::env::var("CAPTURAS").unwrap_or_else(|_| std::env::temp_dir().join("linko-capturas").display().to_string()));
    std::fs::create_dir_all(&carpeta).unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut v = Ventana::new(&cc);
    v.dialogo = None;
    let mut frame = eframe::Frame::_new_kittest();
    let mut tex = HashMap::new();
    let mut t = 1.0;
    let mut sacar = |v: &mut Ventana, nombre: &str| {
        let mut ultima = None;
        for _ in 0..4 {
            t += 0.5;
            let entrada = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(ANCHO as f32, ALTO as f32))),
                                           time: Some(t), ..Default::default() };
            let mut salida = ctx.run_ui(entrada, |ui| {
                v.logic(ui.ctx(), &mut frame);
                v.ui(ui, &mut frame);
            });
            aplicar(&mut tex, &salida.textures_delta);
            salida.textures_delta.clear();
            ultima = Some(salida);
        }
        let s = ultima.unwrap();
        let prims = ctx.tessellate(s.shapes, s.pixels_per_point);
        bmp(&carpeta.join(format!("{nombre}.bmp")), &pintar(&prims, &tex));
    };

    v.pestana = Pestana::Switch;
    sacar(&mut v, "1-esperando");
    v.enlace = "Link: 100 Mbps full".into();
    v.categoria = Some(("Cámara".into(), color_de_grupo(GRUPOS[1].0)));
    v.linea = ("Hikvision DS-2CD1043G0-I · 192.168.1.64".into(), VERDE);
    v.puerto_switch = Some(crate::analizador::InfoPuerto { protocolo: "LLDP".into(), switch: "SW-PISO2-01".into(), ip: "10.0.10.2".into(),
        puerto: "1/1/20".into(), descripcion: "1/1/20".into(), vlan: Some(10), vlans: vec![(10, "DATOS".into())],
        enlace: "1 Gbps full".into(), modelo: "Aruba JL676A".into(), ..Default::default() });
    sacar(&mut v, "2-identificado");
    v.puerto_switch = None;
    v.pestana = Pestana::Rack;
    sacar(&mut v, "3-rack");
    v.pestana = Pestana::Consola;
    sacar(&mut v, "4-consola");
    v.pestana = Pestana::Switch;
    v.dialogo = Some(Dialogo::Ayuda);
    sacar(&mut v, "5-ayuda");
    v.dialogo = v.taller.switches.first().map(|s| dialogo_puerto(s, 1));
    sacar(&mut v, "6-puerto");
}
