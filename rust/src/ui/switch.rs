//! Pestaña «Switch»: el frente del switch con sus puertos, las fichas sin asignar arriba (con la rueda del mouse se
//! corren: mejora 11), y las animaciones al asignar, al cambiar de color y al cambiar la cantidad de puertos.

use super::comun::*;
use super::Dialogo;
use crate::modelo::*;
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::collections::HashMap;

const VACIO: Color32 = Color32::from_rgb(0x11, 0x18, 0x27);

#[derive(Default)]
pub struct EstadoSwitch {
    pub elegido: Option<String>,
    /// no mostrar la VLAN sobre cada puerto
    pub ocultar_vlan: bool,
    ed_cobre: u32,
    ed_sfp: u32,
    firma: (String, u32, u32),
    geo: HashMap<i32, Rect>,
    transiciones: HashMap<i32, (Color32, Color32, f64)>,
    vuelo: Option<(Rect, i32, Color32, f64)>,
    chips: HashMap<String, Rect>,
    /// el puerto marcado (por un clic, la lista de abajo o el rack)
    pub seleccionado: Option<i32>,
    pub info: String,
}

impl EstadoSwitch {
    /// Dónde quedó dibujado el puerto en el último cuadro (para las pruebas).
    pub fn rect(&self, p: i32) -> Option<Rect> {
        self.geo.get(&p).copied()
    }

    /// Pinta el puerto con una transición de color (lo llama la ventana después de un cambio desde un diálogo).
    pub fn transicion(&mut self, p: i32, desde: Color32, hasta: Color32, ahora: f64) {
        self.transiciones.insert(p, (desde, hasta, ahora));
    }

    /// Asigna la ficha al puerto, con la ficha volando desde su lugar.
    pub fn asignar(&mut self, taller: &mut Taller, id: &str, p: i32, clave: &str, ahora: f64) {
        let color = taller.fichas().iter().find(|(f, _)| f.clave == clave).map(|(f, _)| color_de_grupo(&f.grupo));
        let origen = self.chips.get(clave).copied();
        let anterior = taller.asignar(id, p, clave);
        let Some(color) = color else { return };
        match origen {
            Some(r) => self.vuelo = Some((r, p, color, ahora)),
            None => {
                let desde = anterior.map(|f| color_de_grupo(&f.grupo)).unwrap_or(VACIO);
                self.transicion(p, desde, color, ahora);
            }
        }
    }
}

pub fn panel(ui: &mut Ui, est: &mut EstadoSwitch, taller: &mut Taller, dialogo: &mut Option<Dialogo>, campo: &std::path::Path) {
    let ahora = ui.ctx().input(|i| i.time);
    if let Some(id) = taller.ir_a.take() {
        // lo eligieron en el rack: se muestra ese equipo, con el puerto que se tocó
        est.seleccionado = taller.foco.as_ref().filter(|(f, _)| *f == id).and_then(|(_, p)| *p);
        est.elegido = Some(id);
    }
    if est.elegido.as_ref().is_some_and(|id| taller.switch(id).is_none()) {
        est.elegido = None;
    }
    if est.elegido.is_none() {
        est.elegido = taller.switches.iter().find(|s| !s.sin_bocas()).map(|s| s.id.clone());
    }

    // ---------- barra ----------
    ui.horizontal(|ui| {
        ui.label("Switch:");
        let actual = est.elegido.as_ref().and_then(|id| taller.switch(id)).map(|s| s.nombre.clone()).unwrap_or_default();
        egui::ComboBox::from_id_salt("switch_elegido").selected_text(actual).width(200.0).show_ui(ui, |ui| {
            for sw in taller.switches.iter().filter(|s| !s.sin_bocas()) {
                let etiqueta = if sw.tipo != SWITCH_T { format!("{} ({})", sw.nombre, sw.tipo) } else { sw.nombre.clone() };
                ui.selectable_value(&mut est.elegido, Some(sw.id.clone()), etiqueta);
            }
        });
        if ui.button("Nuevo…").clicked() {
            *dialogo = Some(Dialogo::NombreSwitch { renombrar: None, nombre: String::new() });
        }
        let hay = est.elegido.clone();
        if ui.add_enabled(hay.is_some(), egui::Button::new("Renombrar…")).clicked() {
            let id = hay.clone().unwrap();
            let nombre = taller.switch(&id).map(|s| s.nombre.clone()).unwrap_or_default();
            *dialogo = Some(Dialogo::NombreSwitch { renombrar: Some(id), nombre });
        }
        if let Some(sw) = hay.as_ref().and_then(|id| taller.switch(id)) {
            ui.add_space(12.0);
            // el switch cambió desde otro lado (el diálogo «Achicar», el rack): la casilla vuelve a mostrar lo que tiene
            if est.firma != (sw.id.clone(), sw.cobre, sw.sfp) || (est.ed_cobre, est.ed_sfp) == (0, 0) {
                est.ed_cobre = sw.cobre;
                est.ed_sfp = sw.sfp;
            }
            let patchera = sw.es_patchera();
            ui.label(if patchera { "Tomas:" } else { "Puertos:" });
            let r1 = ui.add(egui::DragValue::new(&mut est.ed_cobre).range(1..=if patchera { MAX_TOMAS } else { MAX_COBRE }));
            let mut r2 = None;
            if !patchera {
                ui.label("SFP:");
                r2 = Some(ui.add(egui::DragValue::new(&mut est.ed_sfp).range(0..=MAX_SFP)));
            }
            let quieto = |r: &egui::Response| !r.dragged() && !r.has_focus();
            if (est.ed_cobre, est.ed_sfp) != (sw.cobre, sw.sfp) && quieto(&r1) && r2.as_ref().is_none_or(quieto) {
                let sobran = sw.sobran(est.ed_cobre, est.ed_sfp);
                if sobran.is_empty() {
                    let id = sw.id.clone();
                    taller.redimensionar(&id, est.ed_cobre, est.ed_sfp);
                } else {
                    let lista = sobran.iter().map(|p| format!("{}: {}", sw.numero(*p), etiqueta(&sw.puertos[p]))).collect();
                    *dialogo = Some(Dialogo::Achicar { id: sw.id.clone(), cobre: est.ed_cobre, sfp: est.ed_sfp, lista });
                    est.ed_cobre = sw.cobre;
                    est.ed_sfp = sw.sfp;
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(hay.is_some(), egui::Button::new("Exportar a Excel")).clicked() {
                if let Some(sw) = hay.as_ref().and_then(|id| taller.switch(id)) {
                    exportar(sw, dialogo, campo);
                }
            }
        });
    });

    let Some(id) = est.elegido.clone() else {
        ui.add_space(40.0);
        ui.label(egui::RichText::new("Para ir guardando cada equipo en su puerto, creá el switch con «Nuevo…».").font(media(14.0)));
        return;
    };

    // ---------- fichas sin asignar (con la rueda se corren: mejora 11) ----------
    let fichas = taller.fichas();
    est.chips.clear();
    ui.horizontal(|ui| {
        if fichas.is_empty() {
            ui.weak("Acá aparece cada equipo identificado: clic en un puerto y queda guardado ahí. Clic en un puerto sin ficha: cargarlo a mano.");
            return;
        }
        ui.label("Sin asignar:");
        egui::ScrollArea::horizontal().id_salt("fichas").max_height(34.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (f, viva) in &fichas {
                    let color = color_de_grupo(&f.grupo);
                    let marcada = taller.elegida.as_deref() == Some(f.clave.as_str());
                    let pulso = ((ahora * 3.0).sin() * 0.5 + 0.5) as f32;
                    let borde = if marcada { Stroke::new(3.0, mezclar(TINTA, ROJO, pulso)) } else { Stroke::new(1.5, TINTA) };
                    let texto = format!("{}{}", if *viva { "■ " } else { "" }, etiqueta(f));
                    let boton = egui::Button::new(egui::RichText::new(texto).font(negrita(13.0)).color(tinta(color))).fill(color).stroke(borde);
                    let r = ui.add(boton);
                    est.chips.insert(f.clave.clone(), r.rect);
                    if r.clicked() {
                        taller.elegida = if marcada { None } else { Some(f.clave.clone()) };
                    }
                    if !*viva && ui.small_button("×").on_hover_text("Sacar de «Sin asignar»").clicked() {
                        *dialogo = Some(Dialogo::DescartarFicha { clave: f.clave.clone(), texto: etiqueta(f) });
                    }
                    ui.add_space(4.0);
                }
            });
        });
    });

    // ---------- el frente (con las proporciones de un equipo de rack, un poco más alto para leer) ----------
    let Some(sw) = taller.switch(&id).cloned() else { return };
    if est.firma.0 != sw.id {
        est.seleccionado = None;
    }
    est.firma = (sw.id.clone(), sw.cobre, sw.sfp);
    let ancho = ui.available_width();
    let alto = (ancho / 7.5 * sw.alto() as f32).clamp(80.0, (ui.available_height() * 0.5).max(80.0));
    let (respuesta, painter) = ui.allocate_painter(Vec2::new(ancho, alto + 26.0), Sense::click());
    let cara = Rect::from_min_size(respuesta.rect.min + Vec2::new(4.0, 13.0), Vec2::new(ancho - 8.0, alto));
    let mut colores: HashMap<i32, (Color32, String)> = HashMap::new();
    for p in sw.ids() {
        let ficha = sw.puertos.get(&p);
        let mut color = ficha.map(|f| color_de_grupo(&f.grupo));
        if let Some((desde, hasta, inicio)) = est.transiciones.get(&p).copied() {
            let t = ((ahora - inicio) / 0.22) as f32;
            if t >= 1.0 { est.transiciones.remove(&p); } else { color = Some(mezclar(desde, hasta, suave(t))); }
        }
        if est.vuelo.as_ref().is_some_and(|v| v.1 == p) {
            color = None; // la ficha todavía está volando hacia acá
        }
        if let Some(c) = color {
            colores.insert(p, (c, ficha.map(etiqueta).unwrap_or_default()));
        }
    }
    super::dibujo::sombra(&painter, cara, &sw);
    let geo = super::dibujo::cara_con_bocas(&painter, cara, &sw, &|p| colores.get(&p).cloned(), ahora);
    est.geo = geo.clone();
    let puntero = respuesta.hover_pos();
    let sobre = puntero.and_then(|pt| geo.iter().find(|(_, r)| r.expand(2.0).contains(pt)).map(|(p, _)| *p));
    let pulso = ((ahora * 4.0).sin() * 0.5 + 0.5) as f32;
    // lo que se señala en el rack también se marca acá
    let del_rack = taller.foco.as_ref().filter(|(f, _)| *f == sw.id).and_then(|(_, p)| *p);
    for (p, r) in &geo {
        if sobre == Some(*p) {
            painter.rect_stroke(r.expand(3.0), 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
        } else if est.seleccionado == Some(*p) || del_rack == Some(*p) {
            painter.rect_stroke(r.expand(3.0), 0.0, Stroke::new(3.0, mezclar(ROJO, BLANCO, pulso * 0.45)), StrokeKind::Outside);
        }
    }
    // la VLAN de cada puerto (de la configuración del switch): número = acceso, T = troncal (con su nativa), off = apagado
    if !est.ocultar_vlan {
        for (p, r) in &geo {
            let Some(c) = sw.config.get(p) else { continue };
            let troncal = c.modo == "troncal" || c.modo == "híbrido";
            let texto = match (c.apagado, c.vlan) {
                (true, _) => "off".to_string(),
                (false, Some(v)) if troncal => format!("T{v}"),
                (false, Some(v)) => v.to_string(),
                (false, None) if troncal => "T".into(),
                _ => continue,
            };
            let fondo = if c.apagado { Color32::from_rgb(0x7f, 0x1d, 0x1d) } else { color_vlan(c.vlan.unwrap_or(0)) };
            let alto = (r.height() * 0.32).clamp(9.0, 15.0);
            let galera = painter.layout_no_wrap(texto, negrita(alto * 0.8), Color32::WHITE);
            // del lado opuesto a los contactos: arriba en la fila de arriba, abajo en la de abajo (las bocas van espejadas)
            let centro = if r.center().y > cara.center().y { r.center_bottom() - Vec2::new(0.0, alto * 0.5 + 1.0) }
                         else { r.center_top() + Vec2::new(0.0, alto * 0.5 + 1.0) };
            let caja = Rect::from_center_size(centro, Vec2::new(galera.size().x + 6.0, alto));
            painter.rect_filled(caja, alto / 2.0, fondo);
            painter.galley(caja.center() - galera.size() / 2.0, galera, Color32::WHITE);
        }
    }
    if let Some(c) = sobre.and_then(|p| sw.config.get(&p)) {
        let mut texto = format!("Puerto {}", sw.numero(sobre.unwrap()));
        for linea in [c.interfaz.clone(), c.resumen(&sw.vlans), c.descripcion.clone()] {
            if !linea.is_empty() {
                texto.push_str(&format!("\n{linea}"));
            }
        }
        respuesta.clone().on_hover_text_at_pointer(texto); // al lado del puerto, no debajo del dibujo entero
    }

    // la ficha que vuela hasta su puerto, y después se pinta con transición
    if let Some((desde, p, color, inicio)) = est.vuelo {
        let t = suave(((ahora - inicio) / 0.3) as f32);
        if let Some(hasta) = geo.get(&p) {
            let r = Rect::from_min_max(desde.min.lerp(hasta.min, t), desde.max.lerp(hasta.max, t));
            painter.rect_filled(r, 3.0, color);
            painter.rect_stroke(r, 3.0, Stroke::new(2.0, VACIO), StrokeKind::Outside);
        }
        if t >= 1.0 {
            est.vuelo = None;
            est.transicion(p, Color32::WHITE, color, ahora);
        }
    }
    if est.vuelo.is_some() || !est.transiciones.is_empty() || taller.elegida.is_some() {
        ui.ctx().request_repaint();
    } else if !sw.puertos.is_empty() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120)); // LEDs de actividad
    }

    // ---------- mouse ----------
    let marcada = taller.elegida.clone().and_then(|c| fichas.iter().find(|(f, _)| f.clave == c).map(|(f, _)| f.clone()));
    if let Some(p) = sobre {
        let f = sw.puertos.get(&p);
        est.info = format!("Puerto {}: {}", sw.numero(p), match f {
            Some(f) => [f.grupo.clone(), etiqueta(f), f.ip.clone(), f.marca.clone(), f.modelo.clone(), f.mac.clone(), f.nota.clone()]
                .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
            None => "libre".into(),
        });
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    } else if let Some(m) = &marcada {
        est.info = format!("Clic en un puerto: guardar ahí «{}» · clic derecho: ver o corregir el puerto", etiqueta(m));
    } else {
        est.info = "Clic en un puerto: ver, corregir, liberar o cargar a mano · clic en una ficha: marcarla".into();
    }
    if let Some(p) = sobre {
        if respuesta.clicked() {
            match (&marcada, sw.puertos.get(&p)) {
                (Some(m), Some(ocupante)) => {
                    *dialogo = Some(Dialogo::Reemplazar { id: id.clone(), p, clave: m.clave.clone(),
                                                          texto: format!("El puerto {} ya tiene «{}».\n\n¿Lo reemplazo por «{}»? Lo que estaba vuelve a «Sin asignar».",
                                                                         sw.numero(p), etiqueta(ocupante), etiqueta(m)) });
                }
                (Some(m), None) => est.asignar(taller, &id, p, &m.clave.clone(), ahora),
                (None, _) => *dialogo = Some(super::dialogo_puerto(&sw, p)),
            }
        } else if respuesta.secondary_clicked() {
            *dialogo = Some(super::dialogo_puerto(&sw, p));
        }
    }
    if let Some(p) = sobre.filter(|_| respuesta.clicked() && marcada.is_none()) {
        est.seleccionado = Some(p);
    }
    if respuesta.hovered() || respuesta.clicked() {
        taller.foco = Some((id.clone(), sobre.or(est.seleccionado)));
    }
    ui.add_space(2.0);
    ui.weak(&est.info);
    if !sw.config.is_empty() {
        ui.horizontal(|ui| {
            let mut ver = !est.ocultar_vlan;
            if ui.checkbox(&mut ver, "VLAN en cada puerto").on_hover_text("Número: acceso · T: troncal (con su VLAN nativa) · off: apagado")
                .changed() {
                est.ocultar_vlan = !ver;
            }
            ui.weak(format!("Configuración del switch {}", sw.config_leida));
        });
    }

    // ---------- lo que hay en cada puerto (clic en una fila: se marca el puerto, también en el rack) ----------
    if sw.puertos.is_empty() && sw.config.is_empty() {
        return;
    }
    ui.separator();
    let con_config = !sw.config.is_empty();
    let mut lista: Vec<i32> = sw.puertos.keys().chain(sw.config.keys()).copied().collect();
    lista.sort_by_key(|p| (*p < 0, p.abs()));
    lista.dedup();
    egui::ScrollArea::vertical().id_salt(("lista", id.clone())).auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new(("puertos", id.clone())).striped(true).num_columns(if con_config { 8 } else { 5 }).spacing([14.0, 4.0]).show(ui, |ui| {
            let titulos: &[&str] = if con_config { &["Puerto", "Grupo", "Nombre", "IP", "Nota", "VLAN / modo", "En el switch", "Interfaz"] }
                                   else { &["Puerto", "Grupo", "Nombre", "IP", "Nota"] };
            for titulo in titulos {
                ui.label(RichText::new(*titulo).font(negrita(13.0)));
            }
            ui.end_row();
            for p in &lista {
                let vacia = Ficha::default();
                let f = sw.puertos.get(p).unwrap_or(&vacia);
                let marcado = est.seleccionado == Some(*p) || sobre == Some(*p);
                let numero = ui.selectable_label(marcado, RichText::new(format!("{:>3}", sw.numero(*p))).font(negrita(13.0)));
                if f.grupo.is_empty() {
                    ui.weak("libre");
                } else {
                    let color = color_de_grupo(&f.grupo);
                    egui::Frame::new().fill(color).stroke(Stroke::new(1.0, TINTA)).inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| ui.label(RichText::new(&f.grupo).color(tinta(color))));
                }
                let nombre = ui.selectable_label(marcado, etiqueta(f));
                ui.label(&f.ip);
                ui.label(&f.nota);
                if con_config {
                    let c = sw.config.get(p).cloned().unwrap_or_default();
                    let resumen = c.resumen(&sw.vlans);
                    ui.label(if c.apagado { RichText::new(resumen).color(Color32::from_rgb(0xb9, 0x1c, 0x1c)) } else { RichText::new(resumen) });
                    ui.label(&c.descripcion);
                    ui.weak(&c.interfaz);
                }
                ui.end_row();
                if numero.clicked() || nombre.clicked() {
                    est.seleccionado = if est.seleccionado == Some(*p) { None } else { Some(*p) };
                }
                if numero.double_clicked() || nombre.double_clicked() {
                    *dialogo = Some(super::dialogo_puerto(&sw, *p));
                }
            }
        });
    });
}

pub fn exportar(sw: &Switch, dialogo: &mut Option<Dialogo>, carpeta: &std::path::Path) {
    let Some(ruta) = rfd::FileDialog::new().add_filter("Excel", &["xlsx"]).set_directory(carpeta)
        .set_file_name(format!("Switch {}.xlsx", archivo(&sw.nombre).trim_end_matches(".json"))).save_file() else { return };
    match crate::excel::exportar_switch(sw, &ruta) {
        Ok(()) => abrir(&ruta.display().to_string()),
        Err(e) => *dialogo = Some(Dialogo::Mensaje { titulo: "No pude guardar el Excel".into(),
                                                     texto: format!("{e}\n\nSi lo tenés abierto en Excel, cerralo y exportá de nuevo.") }),
    }
}
