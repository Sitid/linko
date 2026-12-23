//! Los paneles a los costados del rack: a la izquierda el catálogo (se elige un equipo y entra en el rack) y a la derecha
//! la ficha: el equipo marcado, los controles, los cables con su largo y los materiales. Lo que planea está en `rack_plan`.

use super::comun::*;
use super::dibujo;
use super::rack::{Accion, EstadoRack};
use super::{rack_plan, Dialogo};
use crate::catalogo::{self, Modelo, TIPOS};
use crate::modelo::*;
use crate::plano::{self, metros, Nivel};
use egui::{Align2, RichText, Sense, Stroke, Ui, Vec2};

#[derive(Default)]
pub struct Filtro {
    texto: String,
    marca: Option<&'static str>,
    tipo: Option<&'static str>,
}

#[derive(Default, PartialEq, Clone, Copy)]
pub enum Solapa {
    #[default]
    Equipo,
    Controles,
    Cables,
    Energia,
    Red,
    Materiales,
    Optimizar,
    Instalar,
}

fn bocas(m: &Modelo) -> String {
    match (m.cobre, m.sfp) {
        (0, 0) => String::new(),
        (c, 0) => format!("{c} bocas"),
        (c, s) => format!("{c} + {s} SFP"),
    }
}

/// «1 U · 24 + 4 SFP · PoE 370 W»
fn resumen(m: &Modelo) -> String {
    let entrega = match (m.entrega, m.tipo) { (0, _) => String::new(), (w, UPS_T | PDU) => format!("{w} W"), (w, _) => format!("PoE {w} W") };
    let tomas = if m.tomas > 0 { format!("{} tomas", m.tomas) } else { String::new() };
    [if m.u == 0 { "vertical".into() } else { format!("{} U", m.u) }, bocas(m), tomas, entrega].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn coincide(m: &Modelo, f: &Filtro) -> bool {
    let nombre = m.clave().to_lowercase();
    f.marca.is_none_or(|x| x == m.marca) && f.tipo.is_none_or(|x| x == m.tipo)
        && f.texto.to_lowercase().split_whitespace().all(|p| nombre.contains(p))
}

pub fn catalogo(ui: &mut Ui, est: &mut EstadoRack, taller: &Taller, rack: &str, dialogo: &mut Option<Dialogo>, accion: &mut Option<Accion>) {
    ui.label(rubro("Catálogo"));
    ui.add(egui::TextEdit::singleline(&mut est.filtro.texto).desired_width(f32::INFINITY).hint_text("Buscar marca o modelo"));
    let todos = catalogo::todos();
    let mut marcas: Vec<&str> = todos.iter().map(|m| m.marca).collect();
    marcas.sort_unstable_by_key(|m| m.to_lowercase());
    marcas.dedup();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("cat_marca").width(108.0).selected_text(est.filtro.marca.unwrap_or("Marcas")).show_ui(ui, |ui| {
            ui.selectable_value(&mut est.filtro.marca, None, "Todas las marcas");
            for m in marcas {
                ui.selectable_value(&mut est.filtro.marca, Some(m), m);
            }
        });
        let elegido = est.filtro.tipo.and_then(|t| TIPOS.iter().find(|x| x.0 == t)).map_or("Tipos", |t| t.1);
        egui::ComboBox::from_id_salt("cat_tipo").width(118.0).selected_text(elegido).truncate().show_ui(ui, |ui| {
            ui.selectable_value(&mut est.filtro.tipo, None, "Todos los tipos");
            for (t, nombre, _) in TIPOS {
                ui.selectable_value(&mut est.filtro.tipo, Some(t), nombre);
            }
        });
    });
    let hallados: Vec<&'static Modelo> = todos.into_iter().filter(|m| coincide(m, &est.filtro)).collect();
    ui.horizontal(|ui| {
        ui.label("Montar:");
        for (atras, texto) in [(false, "Adelante"), (true, "Atrás")] {
            if ui.selectable_value(&mut est.montar_atras, atras, texto).changed() {
                est.unidad_sel = None; // era de la otra cara
            }
        }
    });
    if ui.button("Modelo propio…").on_hover_text("Cargar uno que no está en la lista").clicked() {
        *dialogo = Some(Dialogo::ModeloPropio { modelo: Default::default(), error: String::new() });
    }
    let donde = est.unidad_sel.map_or("la primera unidad libre".to_string(), |u| format!("la unidad {u}"));
    ui.add(egui::Label::new(RichText::new(format!("{} modelos · van a {donde}", hallados.len())).weak()).wrap());
    let r = taller.rack(rack);
    let (atras, unidad) = (est.montar_atras, est.unidad_sel);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // los que ya existen y no están en ningún rack: vuelven con todo lo cargado
        let puestos: std::collections::HashSet<&String> = taller.racks.iter().flat_map(|r| r.ids()).collect();
        let sueltos: Vec<&Switch> = taller.switches.iter().filter(|s| !puestos.contains(&s.id)).filter(|s| {
            let nombre = format!("{} {}", s.nombre, s.modelo).to_lowercase();
            est.filtro.marca.is_none_or(|m| s.del_catalogo().is_some_and(|x| x.marca == m)) && est.filtro.tipo.is_none_or(|t| t == s.tipo)
                && est.filtro.texto.to_lowercase().split_whitespace().all(|p| nombre.contains(p))
        }).collect();
        if !sueltos.is_empty() {
            ui.add_space(8.0);
            ui.label(rubro("Ya cargados, sin rack"));
            ui.add_space(3.0);
        }
        for s in sueltos {
            let boton = egui::Button::new(if s.modelo.is_empty() { s.nombre.clone() } else { format!("{} · {}", s.nombre, s.modelo) }).truncate();
            if ui.add_sized(Vec2::new(ui.available_width(), 24.0), boton).clicked() {
                let (rack, id) = (rack.to_string(), s.id.clone());
                *accion = Some(Box::new(move |t, e| {
                    if t.agregar_en(&rack, &id, unidad, atras) { e.marcar_equipo(&id); } else { e.info = "No entra: no hay lugar libre en esa cara del rack.".into(); }
                }));
            }
        }
        for (tipo, nombre, _) in TIPOS {
            let de_tipo: Vec<_> = hallados.iter().filter(|m| m.tipo == tipo).collect();
            if de_tipo.is_empty() {
                continue;
            }
            ui.add_space(10.0);
            ui.label(rubro(nombre));
            ui.add_space(3.0);
            for m in de_tipo {
                if renglon(ui, m).clicked() {
                    if m.u == 0 && r.is_none_or(|r| r.lado_libre().is_none()) {
                        est.info = "Ya hay una PDU vertical en cada costado.".into();
                        continue;
                    }
                    if m.u > 0 && r.is_none_or(|r| r.libre(m.u, atras).is_none()) {
                        est.info = format!("No hay {} unidades seguidas libres {}: agrandá el rack con «Unidades».", m.u, if atras { "atrás" } else { "adelante" });
                        continue;
                    }
                    let (rack, m) = (rack.to_string(), *m);
                    *accion = Some(Box::new(move |t, e| {
                        if let Some(id) = t.agregar_modelo_en(&rack, m, unidad, atras) {
                            e.marcar_equipo(&id);
                        }
                    }));
                }
            }
        }
        if hallados.is_empty() {
            ui.add_space(10.0);
            ui.label("Ningún modelo coincide. Uno que no está se carga con «Modelo propio…».");
        }
    });
}

/// Un modelo de la lista: la muestra de su marca, el nombre y lo que tiene. Con el mouse encima se ve su frente.
fn renglon(ui: &mut Ui, m: &'static Modelo) -> egui::Response {
    let (caja, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("Agregar {}", m.clave())));
    if !ui.is_rect_visible(caja) {
        return r;
    }
    let p = ui.painter();
    let (fondo, letra) = if r.is_pointer_button_down_on() { (TINTA, BLANCO) } else if r.hovered() || r.has_focus() { (super::comun::GRIS, TINTA) } else { (PAPEL, TINTA) };
    p.rect_filled(caja, 0.0, fondo);
    p.hline(caja.x_range(), p.round_to_pixel_center(caja.bottom()), Stroke::new(1.0, LINEA));
    let (cuerpo, acento) = catalogo::colores(m.marca);
    let muestra = egui::Rect::from_min_size(caja.min + Vec2::new(4.0, 8.0), Vec2::new(12.0, 22.0));
    p.rect(muestra, 0.0, c32(cuerpo), Stroke::new(1.0, TINTA), egui::StrokeKind::Inside);
    p.rect_filled(egui::Rect::from_min_size(muestra.min + Vec2::splat(1.0), Vec2::new(3.0, 20.0)), 0.0, c32(acento));
    let ancho = caja.width() - 30.0;
    p.text(caja.min + Vec2::new(24.0, 4.0), Align2::LEFT_TOP, recortar(p, &m.clave(), &media(13.0), ancho), media(13.0), letra);
    let tenue = if letra == BLANCO { BLANCO } else { TENUE };
    p.text(caja.min + Vec2::new(24.0, 20.0), Align2::LEFT_TOP, recortar(p, &resumen(m), &self::letra(12.0), ancho), self::letra(12.0), tenue);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
        ui.set_max_width(440.0);
        ui.label(RichText::new(m.clave()).font(media(14.0)));
        let sw = Switch { modelo: m.clave(), ..Switch::nuevo(m.marca, m.cobre, m.sfp, m.tipo) };
        let ancho = 420.0;
        if m.u > 0 {
            let (dibujo_en, _) = ui.allocate_exact_size(Vec2::new(ancho, ancho / dibujo::PROPORCION_1U * m.u as f32), Sense::hover());
            dibujo::equipo(ui.painter(), dibujo_en, &sw, &|_| None, 0.0);
        }
        ui.weak(medidas(m));
    })
}

fn medidas(m: &Modelo) -> String {
    let consumo = if m.watts > 0 { format!(" · hasta {} W", m.watts) } else { String::new() };
    format!("Aproximado: {} mm de {} · {} kg{consumo}", m.fondo, if m.u == 0 { "largo" } else { "fondo" }, m.peso).replace('.', ",")
}

/// El panel de la derecha. Devuelve el equipo que hay que abrir en «Switch».
pub fn ficha(ui: &mut Ui, est: &mut EstadoRack, taller: &Taller, rack: &str, dialogo: &mut Option<Dialogo>, accion: &mut Option<Accion>) -> Option<String> {
    let r = taller.rack(rack)?;
    let por_id = taller.por_id();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for (s, texto) in [(Solapa::Equipo, "Equipo"), (Solapa::Controles, "Controles"), (Solapa::Cables, "Cables"), (Solapa::Energia, "Energía"),
                           (Solapa::Red, "Red"), (Solapa::Materiales, "Materiales"), (Solapa::Optimizar, "Optimizar"), (Solapa::Instalar, "Instalar")] {
            if solapa(ui, texto, est.solapa == s).clicked() {
                est.solapa = s;
            }
        }
    });
    ui.add_space(4.0);
    let mut abrir = None;
    egui::ScrollArea::vertical().id_salt(est.solapa as u8).auto_shrink([false, false]).show(ui, |ui| match est.solapa {
        Solapa::Equipo => match est.equipo_sel.as_ref().and_then(|id| por_id.get(id)).filter(|s| r.tiene(&s.id)) {
            Some(sw) => abrir = equipo(ui, est, taller, r, sw, &por_id, dialogo, accion),
            None => gabinete(ui, r, &plano::totales(r, &por_id), accion),
        },
        Solapa::Controles => {
            for (nivel, texto, id) in plano::controles(r, &por_id) {
                let color = rack_plan::color_nivel(nivel);
                let marca = ui.horizontal_top(|ui| {
                    let (c, _) = ui.allocate_exact_size(Vec2::new(12.0, 18.0), Sense::hover());
                    led(ui.painter(), c.center(), 9.0, color);
                    ui.add(egui::Label::new(RichText::new(&texto).color(if nivel == Nivel::Dato { TINTA } else { color })).wrap()
                        .sense(if id.is_some() { Sense::click() } else { Sense::hover() }))
                }).inner;
                if let Some(id) = id.filter(|_| marca.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Marcarlo en el rack").clicked()) {
                    est.marcar_equipo(&id);
                }
                ui.separator();
            }
            ui.weak("El consumo, el peso y el fondo son los aproximados del catálogo.");
        }
        Solapa::Cables => {
            let lista = plano::cables(r, &por_id);
            if lista.is_empty() {
                ui.label("Todavía no hay cables. Clic en un puerto y después en el de la otra punta, o «Cablear solo…».");
            }
            for (n, c) in lista.iter().enumerate() {
                let largo = c.pedir.map_or(if c.mm > 0.0 { "a medida".to_string() } else { "—".into() }, metros);
                let texto = format!("{} · {largo}{}\n{} ↔ {}", c.etiqueta, if c.fibra { " · fibra o DAC" } else { "" }, c.puntas[0], c.puntas[1]);
                if ui.add(egui::Button::selectable(est.cable_sel == Some(n), texto).min_size(Vec2::new(ui.available_width(), 0.0)))
                    .on_hover_text(format!("Recorre {} y se pide con un 10 % de sobra", metros((c.mm / 10.0).round() / 100.0))).clicked() {
                    est.desmarcar();
                    est.cable_sel = Some(n);
                }
            }
        }
        Solapa::Energia => rack_plan::energia(ui, est, r, &por_id),
        Solapa::Red => rack_plan::red(ui, est, taller, r, &por_id, dialogo, accion),
        Solapa::Optimizar => rack_plan::optimizar(ui, est, r, &por_id, accion),
        Solapa::Instalar => rack_plan::instalar(ui, est, r, &por_id, accion),
        Solapa::Materiales => materiales(ui, taller, r, &por_id, accion),
    });
    abrir
}

/// La lista de compras, con lugar para el precio de cada cosa. Los precios los pone el usuario.
fn materiales(ui: &mut Ui, taller: &Taller, r: &Rack, por_id: &std::collections::HashMap<String, &Switch>, accion: &mut Option<Accion>) {
    let mut precios = taller.precios.clone();
    let lista = plano::materiales(r, por_id);
    let ancho = ui.available_width();
    let mut anterior = "";
    for (que, item, n) in &lista {
        if que != anterior {
            ui.add_space(6.0);
            ui.label(rubro(que));
            anterior = que;
        }
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(28.0, 18.0), egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(n.to_string()).font(media(14.0))));
            ui.allocate_ui_with_layout(Vec2::new(ancho - 122.0, 18.0), egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                ui.set_min_width(ancho - 122.0);
                ui.add(egui::Label::new(item).wrap());
            });
            let mut precio = precios.cada_uno.get(item).copied().unwrap_or(0.0);
            let campo = egui::DragValue::new(&mut precio).range(0.0..=1e9).max_decimals(2).speed(1.0)
                .custom_formatter(|x, _| if x > 0.0 { format!("{x:.2}").trim_end_matches('0').trim_end_matches('.').to_string() } else { "precio".into() });
            if ui.add(campo).on_hover_text(format!("Cuánto sale cada uno, en {}. Clic para escribirlo; 0: sin precio.", precios.moneda)).changed() {
                if precio > 0.0 { precios.cada_uno.insert(item.clone(), precio); } else { precios.cada_uno.remove(item); }
            }
        });
    }
    ui.add_space(8.0);
    let (total, faltan) = precios.total(&lista);
    ui.horizontal(|ui| {
        ui.label("Moneda:");
        ui.add(egui::TextEdit::singleline(&mut precios.moneda).desired_width(50.0));
        ui.label(RichText::new(precios.plata(total)).font(media(16.0)));
    });
    if faltan > 0 && total > 0.0 {
        ui.colored_label(AVISO, format!("Faltan los precios de {faltan} renglones: el total es parcial."));
    }
    ui.weak("Linko no trae precios: se cargan acá, valen para todos los racks y salen en el Excel y en el PDF.");
    if precios != taller.precios {
        *accion = Some(Box::new(move |t, _| { t.precios = precios; t.guardar_precios(); }));
    }
}

/// Pasarlo a la otra cara (o al otro costado).
pub(super) fn texto_dar_vuelta(r: &Rack, id: &str) -> &'static str {
    if r.verticales.contains_key(id) { "Pasar al otro costado" } else if r.atras.contains(id) { "Pasar adelante" } else { "Pasar atrás" }
}

pub(super) fn dar_vuelta(rack: &str, id: &str) -> Accion {
    let (rack, id) = (rack.to_string(), id.to_string());
    Box::new(move |t, e| if !t.dar_vuelta(&rack, &id) { e.info = "En la otra cara no hay lugar para ese equipo.".into(); })
}

fn dato(ui: &mut Ui, que: &str, valor: impl Into<String>) {
    ui.label(rubro(que));
    ui.add(egui::Label::new(valor.into()).wrap());
    ui.end_row();
}

/// El rack entero, cuando no hay un equipo marcado.
fn gabinete(ui: &mut Ui, r: &Rack, t: &plano::Totales, accion: &mut Option<Accion>) {
    ui.heading(&r.nombre);
    ui.add_space(4.0);
    egui::Grid::new("gabinete").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        ui.label(rubro("Fondo"));
        let mut fondo = r.fondo;
        egui::ComboBox::from_id_salt("fondo").selected_text(format!("{fondo} mm")).show_ui(ui, |ui| {
            for f in [450, 600, 800, 1000, 1200] {
                ui.selectable_value(&mut fondo, f, format!("{f} mm"));
            }
        });
        if fondo != r.fondo {
            let nombre = r.nombre.clone();
            *accion = Some(Box::new(move |t, _| t.cambiar_fondo(&nombre, fondo)));
        }
        ui.end_row();
        dato(ui, "Ocupadas", format!("{} de {} unidades", t.usadas, r.unidades));
        dato(ui, "Equipos", r.ids().count().to_string());
        dato(ui, "Cables", format!("{} de datos y {} de corriente", r.cables.len(), r.energia.len()));
        dato(ui, "Consumo", format!("{} W, y {} W por PoE", t.watts, t.poe));
        dato(ui, "UPS", if t.ups > 0 { format!("{} W", t.ups) } else { "no hay".into() });
        dato(ui, "Peso", format!("{:.0} kg", t.peso));
        if t.sin_modelo > 0 {
            dato(ui, "Sin modelo", format!("{} equipos: no suman consumo ni peso. Se elige en la ficha de cada uno.", t.sin_modelo));
        }
    });
    ui.add_space(8.0);
    ui.weak("Clic en un equipo para ver su ficha. Clic en una unidad vacía y después en un modelo del catálogo: entra ahí.");
}

#[allow(clippy::too_many_arguments)]
fn equipo(ui: &mut Ui, est: &mut EstadoRack, taller: &Taller, r: &Rack, sw: &Switch, por_id: &std::collections::HashMap<String, &Switch>, dialogo: &mut Option<Dialogo>, accion: &mut Option<Accion>) -> Option<String> {
    let mut abrir = None;
    let (rack, id) = (r.nombre.clone(), sw.id.clone());
    ui.heading(&sw.nombre);
    ui.add_space(4.0);
    egui::Grid::new("equipo_ficha").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        ui.label(rubro("Modelo"));
        let mut modelo = sw.modelo.clone();
        let elegido = if modelo.is_empty() { "sin modelo".to_string() } else { modelo.clone() };
        egui::ComboBox::from_id_salt("modelo").width(190.0).selected_text(elegido).truncate().show_ui(ui, |ui| {
            ui.selectable_value(&mut modelo, String::new(), "sin modelo");
            for m in catalogo::todos().into_iter().filter(|m| m.tipo == sw.tipo && (m.u == 0) == r.verticales.contains_key(&id)) {
                ui.selectable_value(&mut modelo, m.clave(), m.clave());
            }
        }).response.on_hover_text("Cambia el dibujo y las medidas. Los puertos y lo que tienen cargado no se tocan.");
        if modelo != sw.modelo {
            let id = id.clone();
            *accion = Some(Box::new(move |t, e| if !t.poner_modelo(&id, &modelo) {
                e.info = "Ese modelo es más alto y no entra donde está: hacele lugar primero.".into();
            }));
        }
        ui.end_row();
        ui.label(rubro("Lugar"));
        ui.horizontal(|ui| {
            let Some(u) = r.equipos.get(&id).copied() else {
                ui.label(if r.verticales.get(&id) == Some(&-1) { "costado izquierdo, atrás" } else { "costado derecho, atrás" });
                return;
            };
            let alto = r.alto(&id);
            ui.label(if r.atras.contains(&id) { "atrás," } else { "adelante," });
            ui.label(if alto > 1 { format!("{u} a {}", u + alto - 1) } else { u.to_string() });
            for (flecha, a, ayuda) in [("▲", u.saturating_sub(1).max(1), "Subirlo una unidad (↑)"), ("▼", u + 1, "Bajarlo una unidad (↓)")] {
                if ui.button(flecha).on_hover_text(ayuda).clicked() {
                    let (rack, id) = (rack.clone(), id.clone());
                    *accion = Some(Box::new(move |t, _| { t.mover(&rack, &id, a); }));
                }
            }
        });
        ui.end_row();
        if !sw.sin_bocas() {
            let cables = r.cables.iter().filter(|c| c.de_equipo(&id)).count();
            dato(ui, "Bocas", format!("{}{}, {} con equipo y {cables} con cable", sw.cobre, if sw.sfp > 0 { format!(" + {} SFP", sw.sfp) } else { String::new() }, sw.puertos.len()));
        }
        if let Some(m) = sw.del_catalogo() {
            dato(ui, "Medidas", medidas(m));
            if m.entrega > 0 {
                dato(ui, if m.tipo == UPS_T || m.tipo == PDU { "Entrega" } else { "PoE" }, format!("{} W", m.entrega));
            }
        }
        if let Some(ip) = taller.plan.ips.get(&id) {
            dato(ui, "IP", ip);
        }
        let origenes: Vec<&Switch> = crate::energia::origenes(r, por_id).into_iter().filter(|o| o.id != id).collect();
        for fuente in 1..=if origenes.is_empty() { 0 } else { sw.fuentes() } {
            ui.label(rubro(&if sw.fuentes() > 1 { format!("Fuente {fuente}") } else { "Corriente".into() }));
            let ahora = r.enchufe_de(&id, fuente);
            let texto = ahora.map_or("sin enchufar".to_string(), |e| format!("{}, toma {}", por_id.get(&e.2).map_or("?", |o| o.nombre.as_str()), e.3));
            egui::ComboBox::from_id_salt(("fuente", fuente)).width(190.0).selected_text(texto).truncate().show_ui(ui, |ui| {
                if ui.selectable_label(ahora.is_none(), "sin enchufar").clicked() && ahora.is_some() {
                    let (rack, id) = (rack.clone(), id.clone());
                    *accion = Some(Box::new(move |t, _| t.desenchufar(&rack, &id, fuente)));
                }
                for o in &origenes {
                    let es_este = ahora.is_some_and(|e| e.2 == o.id);
                    let libre = crate::energia::toma_cercana(r, sw, fuente, o);
                    let texto = match libre { _ if es_este => o.nombre.clone(), Some(n) => format!("{}, toma {n}", o.nombre), None => format!("{} (sin tomas libres)", o.nombre) };
                    if ui.add_enabled(es_este || libre.is_some(), egui::Button::selectable(es_este, texto)).clicked() && !es_este {
                        let (rack, nuevo) = (rack.clone(), Enchufe(id.clone(), fuente, o.id.clone(), libre.unwrap_or(1)));
                        *accion = Some(Box::new(move |t, _| {
                            t.desenchufar(&rack, &nuevo.0, fuente);
                            t.enchufar(&rack, &[nuevo]);
                        }));
                    }
                }
            });
            ui.end_row();
        }
    });
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if !sw.sin_bocas() && ui.button("Abrir en «Switch»").clicked() {
            abrir = Some(id.clone());
        }
        if ui.button(if sw.sin_bocas() { "Nombre…" } else { "Nombre y puertos…" }).clicked() {
            *dialogo = Some(Dialogo::Equipo { tipo: sw.tipo.clone(), editar: Some(id.clone()), nombre: sw.nombre.clone(), cobre: sw.cobre, sfp: sw.sfp });
        }
        if ui.button(texto_dar_vuelta(r, &id)).clicked() {
            *accion = Some(dar_vuelta(&rack, &id));
        }
        if ui.button("Sacar del rack").clicked() {
            *dialogo = Some(Dialogo::Sacar { rack: rack.clone(), id: id.clone() });
        }
        if ui.button("Cerrar").on_hover_text("Volver a la ficha del rack (Esc)").clicked() {
            est.desmarcar();
        }
    });
    abrir
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_filtro_busca_por_partes() {
        let hay = |texto: &str, marca, tipo| catalogo::todos().into_iter().filter(|m| coincide(m, &Filtro { texto: texto.into(), marca, tipo })).count();
        assert!(hay("", None, None) > 900);
        assert_eq!(hay("6200F aruba 48g POE4", None, None), 1);
        assert!(hay("", Some("Cisco"), Some(SWITCH_T)) > 5 && hay("", Some("Cisco"), Some(UPS_T)) == 0);
        assert_eq!(resumen(catalogo::buscar("Aruba CX 6200F 24G PoE4").unwrap()), "1 U · 24 + 4 SFP · PoE 370 W");
    }
}
