//! Las solapas de la ficha del rack que planean: Energía (corriente y calor), Red (VLANs, direcciones, nombres y
//! configuraciones), Optimizar (otro orden para los equipos) e Instalar (el armado paso a paso).

use super::comun::*;
use super::rack::{color_corriente, Accion, EstadoRack};
use super::Dialogo;
use crate::armado::{self, Donde};
use crate::energia;
use crate::modelo::*;
use crate::optimizar::{self, Estilo, Propuesta, ESTILOS};
use crate::plan_red::{self, Manual, PlanRed, Vlan, PATRONES, USOS};
use crate::plano::{self, metros, Nivel};
use egui::{RichText, Sense, Stroke, Ui, Vec2};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Optimizador {
    estilo: Estilo,
    fijos: BTreeSet<String>,
    /// lo que se propuso, para el rack como estaba: si cambió, ya no vale
    propuesta: Option<(Rack, Result<Propuesta, String>)>,
}

pub(super) fn color_nivel(n: Nivel) -> egui::Color32 {
    match n { Nivel::Error => ERROR, Nivel::Aviso => AVISO, Nivel::Dato => TENUE }
}

fn titulo(ui: &mut Ui, texto: &str) {
    ui.add_space(10.0);
    ui.label(rubro(texto));
    ui.add_space(2.0);
}

/// Una barra de avance o de carga, con su marco.
fn barra(ui: &mut Ui, parte: f32, color: egui::Color32) {
    let (caja, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(egui::Rect::from_min_size(caja.min, Vec2::new(caja.width() * parte.clamp(0.0, 1.0), caja.height())), 0.0, color);
    p.rect_stroke(caja, 0.0, Stroke::new(1.0, TINTA), egui::StrokeKind::Inside);
}

// ---------- energía ----------

pub fn energia(ui: &mut Ui, est: &mut EstadoRack, r: &Rack, por_id: &HashMap<String, &Switch>) {
    let cargas = energia::cargas(r, por_id);
    if cargas.is_empty() {
        ui.label("No hay ninguna PDU ni UPS del catálogo en este rack. Agregá una y tocá «Enchufar solo».");
    }
    for c in &cargas {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (cuadro, _) = ui.allocate_exact_size(Vec2::new(12.0, 18.0), Sense::hover());
            led(ui.painter(), cuadro.center(), 10.0, color_corriente(c.letra));
            if ui.add(egui::Label::new(RichText::new(&c.nombre).font(media(14.0))).sense(Sense::click())).on_hover_text("Marcarla en el rack").clicked() {
                est.marcar_equipo(&c.id);
            }
            ui.weak(format!("alimentación {} · {}", c.letra, c.detras.as_ref().map_or("a la pared".into(), |o| format!("de {o}"))));
        });
        let color = match c.porciento() { 0..=80 => VERDE, 81..=100 => AVISO, _ => ERROR };
        barra(ui, c.porciento() as f32 / 100.0, color);
        ui.add(egui::Label::new(format!("{} de {} W si queda sola ({} %)", c.sola, c.entrega, c.porciento())).wrap());
        ui.weak(format!("{} W repartidos · {} de {} tomas", c.watts, c.usadas, c.tomas));
    }
    titulo(ui, "Calor");
    let k = energia::calor(r, por_id);
    egui::Grid::new("calor").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
        for (que, valor) in [("A sacar", format!("{} W", k.watts)), ("Aire frío", format!("{} BTU/h, o {} frigorías/h", k.btu, (k.watts as f32 * 0.86).round())),
                             ("Caudal", format!("unos {} m³/h", k.m3_hora)), ("Sin tapar", format!("{} unidades adelante", k.abiertas))] {
            ui.label(rubro(que));
            ui.add(egui::Label::new(valor).wrap());
            ui.end_row();
        }
    });
    ui.weak("Con los equipos al máximo y 11 °C entre lo que entra y lo que sale. No suma el PoE, que se gasta en la otra punta del cable, ni lo que pierde la UPS.");
    if k.abiertas > 0 && !r.equipos.is_empty() {
        ui.weak("Por las unidades sin tapar el aire caliente vuelve al frente: van con tapas ciegas.");
    }
    let lista = plano::cables_corriente(r, por_id);
    if !lista.is_empty() {
        titulo(ui, "Cables de corriente");
    }
    for (n, c) in lista.iter().enumerate() {
        let largo = if c.propio { "el suyo".into() } else { c.pedir.map_or(if c.mm > 0.0 { "a medida".into() } else { "—".to_string() }, metros) };
        let texto = format!("{} · {largo}\n{} ↔ {}", c.etiqueta, c.puntas[0], c.puntas[1]);
        if ui.add(egui::Button::selectable(est.corriente_sel == Some(n), texto).min_size(Vec2::new(ui.available_width(), 0.0))).clicked() {
            est.desmarcar();
            est.corriente_sel = Some(n);
        }
    }
}

// ---------- red ----------

fn seccion(ui: &mut Ui, nombre: &str, abierta: bool, contenido: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(nombre).font(media(14.0))).default_open(abierta).show_unindented(ui, contenido);
}

fn nombre_vlan(plan: &PlanRed, id: u16) -> String {
    plan.vlans.iter().find(|v| v.id == id).map_or(id.to_string(), |v| format!("{id} {}", v.nombre))
}

pub fn red(ui: &mut Ui, est: &EstadoRack, taller: &Taller, r: &Rack, por_id: &HashMap<String, &Switch>, dialogo: &mut Option<Dialogo>, accion: &mut Option<Accion>) {
    // se edita una copia; si cambió, se guarda
    let mut plan = taller.plan.clone();
    let ancho = ui.available_width();
    ui.weak("Vale para todos los racks. No se manda nada a ningún equipo.");
    for (nivel, texto) in plan.controles(por_id) {
        ui.add(egui::Label::new(RichText::new(texto).color(color_nivel(nivel))).wrap());
    }
    seccion(ui, "VLANs", true, |ui| {
        let (mut sacar, mut renumerar) = (None, None);
        for (i, v) in plan.vlans.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    // se cambia al terminar de escribir o de arrastrar: a mitad de camino puede pasar por el número de otra
                    let clave = ui.scope_id().with(("numero", v.id));
                    let mut id = ui.data(|d| d.get_temp(clave)).unwrap_or(v.id);
                    let r = ui.add(egui::DragValue::new(&mut id).range(1..=4094)).on_hover_text("Número de VLAN");
                    if r.dragged() || r.has_focus() {
                        ui.data_mut(|d| d.insert_temp(clave, id));
                    } else if id != v.id {
                        ui.data_mut(|d| d.remove::<u16>(clave));
                        renumerar = Some((i, id));
                    }
                    ui.add(egui::TextEdit::singleline(&mut v.nombre).desired_width(ancho - 192.0).hint_text("nombre"));
                    let uso = USOS.iter().find(|u| u.0 == v.uso).map_or("Otra", |u| u.1);
                    egui::ComboBox::from_id_salt("uso").width(88.0).selected_text(uso).truncate().show_ui(ui, |ui| {
                        for (clave, nombre) in USOS {
                            ui.selectable_value(&mut v.uso, clave.to_string(), nombre);
                        }
                    });
                    if ui.button("×").on_hover_text("Sacar esta VLAN del plan").clicked() {
                        sacar = Some(i);
                    }
                });
                ui.horizontal(|ui| {
                    let puerta = v.puerta().map_or("puerta".to_string(), |g| g.to_string());
                    ui.add(egui::TextEdit::singleline(&mut v.red).desired_width(ancho * 0.5 - 14.0).hint_text("red, 10.0.0.0/24"));
                    ui.add(egui::TextEdit::singleline(&mut v.puerta).desired_width(ancho * 0.4 - 10.0).hint_text(puerta)).on_hover_text("Puerta de enlace. Vacío: la primera dirección.");
                });
                ui.add_space(4.0);
            });
        }
        if let Some((i, id)) = renumerar {
            if !plan.renumerar(i, id) {
                *dialogo = Some(Dialogo::Mensaje { titulo: "VLANs".into(), texto: format!("La VLAN {id} ya está en el plan: elegí otro número.") });
            }
        }
        if let Some(i) = sacar {
            plan.vlans.remove(i);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ VLAN").clicked() {
                let id = (1..=4094).step_by(10).skip(1).map(|n: u16| n - 1).find(|n| !plan.vlans.iter().any(|v| v.id == *n)).unwrap_or(1);
                plan.vlans.push(Vlan { id, uso: "otro".into(), ..Default::default() });
            }
            if ui.button("Tomar de los switches").on_hover_text("Suma las que se leyeron de su configuración").clicked() {
                let n = plan.tomar_de_los_switches(&taller.switches);
                if n == 0 {
                    *dialogo = Some(Dialogo::Mensaje { titulo: "VLANs".into(), texto: "No hay VLANs nuevas en las configuraciones leídas de los switches.".into() });
                }
            }
            if plan.vlans.is_empty() && ui.button("Un plan de ejemplo").clicked() {
                plan.vlans = PlanRed::de_ejemplo();
            }
        });
    });
    seccion(ui, "Direcciones de gestión", false, |ui| {
        let equipos = plan_red::equipos_con_ip(taller);
        ui.horizontal(|ui| {
            ui.label("Desde la:");
            ui.add(egui::DragValue::new(&mut plan.desde).range(1..=65000));
            if ui.button("Repartir IP").on_hover_text("A los que no tienen, salteando las que ya se vieron en la red. Las que hay no cambian.").clicked() {
                let vistas = taller.switches.iter().flat_map(|s| s.puertos.values()).chain(&taller.bandeja).map(|f| f.ip.as_str()).collect::<Vec<_>>().join(" ");
                if let Err(e) = plan.repartir(&equipos, &vistas) {
                    *dialogo = Some(Dialogo::Mensaje { titulo: "Repartir IP".into(), texto: e });
                }
            }
        });
        if equipos.is_empty() {
            ui.weak("Todavía no hay equipos con IP en los racks.");
        }
        egui::Grid::new("ips").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            for s in equipos {
                ui.add_sized(Vec2::new(ancho * 0.45, 18.0), egui::Label::new(&s.nombre).truncate());
                let mut ip = plan.ips.get(&s.id).cloned().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut ip).id_salt(&s.id).desired_width(ancho * 0.45)).changed() {
                    if ip.trim().is_empty() { plan.ips.remove(&s.id); } else { plan.ips.insert(s.id.clone(), ip); }
                }
                ui.end_row();
            }
        });
    });
    seccion(ui, "Nombres", false, |ui| {
        ui.horizontal(|ui| {
            ui.label("Sitio:");
            ui.add(egui::TextEdit::singleline(&mut plan.sitio).desired_width(ancho - 60.0));
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut plan.patron).desired_width(ancho - 60.0)).on_hover_text("Se puede usar {SITIO} {RACK} {TIPO} {MARCA} {NN} {N} {U}");
            egui::ComboBox::from_id_salt("patrones").width(24.0).selected_text("").show_ui(ui, |ui| {
                for p in PATRONES {
                    ui.selectable_value(&mut plan.patron, p.to_string(), p);
                }
            });
        });
        if ui.button("Renombrar los de este rack…").on_hover_text("Muestra cómo quedarían antes de cambiar nada").clicked() {
            let lista = plan_red::renombres(taller, &r.nombre);
            *dialogo = Some(if lista.is_empty() { Dialogo::Mensaje { titulo: "Nombres".into(), texto: "Ya se llaman así: no hay nada para cambiar.".into() } }
                            else { Dialogo::Renombrar(lista) });
        }
    });
    seccion(ui, "VLAN de cada puerto", false, |ui| {
        let Some(sw) = est.equipo_sel.as_ref().and_then(|id| por_id.get(id)).filter(|s| !s.es_patchera() && !s.sin_bocas()) else {
            ui.weak("Marcá un switch en el rack para ver y cambiar la VLAN de sus puertos.");
            return;
        };
        ui.label(RichText::new(&sw.nombre).font(media(14.0)));
        egui::Grid::new("puertos").num_columns(3).spacing([8.0, 2.0]).show(ui, |ui| {
            for p in sw.ids() {
                let (c, por_que) = plan.puerto(r, por_id, sw, p);
                let texto = match (c.modo.as_str(), c.vlan) { ("acceso" | "", Some(v)) => nombre_vlan(&plan, v), ("acceso" | "", None) => "—".into(), (modo, _) => modo.to_string() };
                ui.label(sw.numero(p).to_string());
                let antes = plan.puertos.get(&sw.id).and_then(|m| m.get(&p)).copied();
                let mut elegido = antes;
                egui::ComboBox::from_id_salt(("vlan", p)).width(150.0).selected_text(texto).truncate().show_ui(ui, |ui| {
                    ui.selectable_value(&mut elegido, None, "Automático");
                    ui.selectable_value(&mut elegido, Some(Manual::Troncal), "Troncal");
                    for v in &plan.vlans {
                        ui.selectable_value(&mut elegido, Some(Manual::Vlan(v.id)), format!("{} {}", v.id, v.nombre));
                    }
                });
                if elegido != antes {
                    let suyos = plan.puertos.entry(sw.id.clone()).or_default();
                    match elegido { Some(e) => { suyos.insert(p, e); } None => { suyos.remove(&p); } }
                }
                ui.weak(por_que).on_hover_text(if c.descripcion.is_empty() { "Sin nada conectado" } else { &c.descripcion });
                ui.end_row();
            }
        });
        plan.puertos.retain(|_, m| !m.is_empty());
    });
    seccion(ui, "Configuraciones", false, |ui| {
        ui.checkbox(&mut plan.apagar_libres, "Apagar los puertos sin nada");
        ui.weak("Un punto de partida para revisar, sin ninguna clave.");
        let mut equipos: Vec<(u32, &Switch)> = r.equipos.iter().filter_map(|(id, u)| Some((*u, *por_id.get(id)?))).filter(|(_, s)| s.es_red()).collect();
        equipos.sort_by_key(|(u, _)| *u);
        if equipos.is_empty() {
            ui.weak("No hay switches ni firewalls en este rack.");
        }
        for (_, s) in equipos {
            if ui.add(egui::Button::new(format!("{}…", s.nombre)).truncate()).on_hover_text(&s.modelo).clicked() {
                *dialogo = Some(Dialogo::config(taller, &r.nombre, &s.id, plan_red::idioma(s)));
            }
        }
    });
    if plan != taller.plan {
        *accion = Some(Box::new(move |t, _| { t.plan = plan; t.guardar_plan(); }));
    }
}

// ---------- optimizar ----------

pub fn optimizar(ui: &mut Ui, est: &mut EstadoRack, r: &Rack, por_id: &HashMap<String, &Switch>, accion: &mut Option<Accion>) {
    let o = &mut est.optimizador;
    ui.add(egui::Label::new("Busca otro orden que use menos cable. No cambia los puertos ni los cables, y no mueve nada hasta que lo apliques.").wrap());
    ui.add_space(6.0);
    for (estilo, nombre, ayuda) in ESTILOS {
        if ui.radio_value(&mut o.estilo, estilo, nombre).on_hover_text(ayuda).changed() {
            o.propuesta = None;
        }
    }
    let ayuda = ESTILOS.iter().find(|e| e.0 == o.estilo).map_or("", |e| e.2);
    ui.weak(ayuda);
    titulo(ui, "No mover");
    let marcado = est.equipo_sel.as_ref().and_then(|id| por_id.get(id)).filter(|s| r.equipos.contains_key(&s.id));
    match marcado {
        Some(s) => {
            let mut fijo = o.fijos.contains(&s.id);
            if ui.checkbox(&mut fijo, &s.nombre).changed() {
                if fijo { o.fijos.insert(s.id.clone()); } else { o.fijos.remove(&s.id); }
                o.propuesta = None;
            }
        }
        None => { ui.weak("Marcá un equipo en el rack para dejarlo fijo."); }
    }
    let otros: Vec<&str> = o.fijos.iter().filter(|id| r.equipos.contains_key(*id) && marcado.is_none_or(|s| s.id != **id)).filter_map(|id| por_id.get(id)).map(|s| s.nombre.as_str()).collect();
    if !otros.is_empty() {
        ui.add(egui::Label::new(format!("También quedan fijos: {}", otros.join(", "))).wrap());
        if ui.button("Soltar todos").clicked() {
            o.fijos.clear();
            o.propuesta = None;
        }
    }
    ui.weak("Los de atrás y las PDU verticales no se mueven.");
    ui.add_space(8.0);
    if ui.button("Buscar").clicked() {
        o.propuesta = Some((r.clone(), optimizar::proponer(r, por_id, o.estilo, &o.fijos)));
    }
    match &o.propuesta {
        Some((como, _)) if como != r => { ui.weak("El rack cambió: buscá de nuevo."); }
        Some((_, Err(e))) => { ui.label(e.as_str()); }
        Some((_, Ok(p))) => {
            titulo(ui, "Propuesta");
            ui.label(RichText::new(format!("{} → {} de cable", metros((p.antes * 10.0).round() / 10.0), metros((p.despues * 10.0).round() / 10.0))).font(media(14.0)));
            if p.despues > p.antes + 0.05 {
                ui.colored_label(AVISO, "Con este criterio se gasta más cable que ahora.");
            }
            for (nombre, de, a) in &p.mueve {
                ui.add(egui::Label::new(format!("{nombre}: de la {de} a la {a}")).wrap());
            }
            if ui.button("Aplicar").on_hover_text("Ctrl+Z lo deshace").clicked() {
                let (rack, lugares) = (r.nombre.clone(), p.lugares.clone());
                *accion = Some(Box::new(move |t, e| if !t.acomodar(&rack, &lugares) { e.info = "No entraron: buscá de nuevo.".into(); }));
            }
        }
        None => {}
    }
}

// ---------- instalar ----------

pub fn instalar(ui: &mut Ui, est: &mut EstadoRack, r: &Rack, por_id: &HashMap<String, &Switch>, accion: &mut Option<Accion>) {
    let pasos = armado::pasos(r, por_id);
    let hechos = pasos.iter().filter(|p| r.hecho.contains(&p.clave)).count();
    ui.label(RichText::new(format!("{hechos} de {} pasos", pasos.len())).font(media(14.0)));
    barra(ui, hechos as f32 / pasos.len() as f32, VERDE);
    let mut parte = "";
    for p in pasos {
        if p.parte != parte {
            parte = p.parte;
            titulo(ui, parte);
        }
        let mut hecho = r.hecho.contains(&p.clave);
        let elegido = match &p.donde {
            Donde::Nada => false,
            Donde::Equipo(id) => est.equipo_sel.as_ref() == Some(id),
            Donde::Cable(n) => est.cable_sel == Some(*n),
            Donde::Corriente(n) => est.corriente_sel == Some(*n),
        };
        ui.horizontal_top(|ui| {
            if ui.checkbox(&mut hecho, "").on_hover_text(&p.texto).changed() {
                let (rack, clave) = (r.nombre.clone(), p.clave.clone());
                *accion = Some(Box::new(move |t, _| t.marcar_hecho(&rack, &clave, hecho)));
            }
            ui.vertical(|ui| {
                let texto = RichText::new(&p.texto).color(if hecho { TENUE } else if elegido { ROJO } else { TINTA });
                let r = ui.add(egui::Label::new(if hecho { texto.strikethrough() } else { texto }).wrap().sense(Sense::click()));
                if p.donde != Donde::Nada && r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Mostrarlo en el rack").clicked() {
                    est.desmarcar();
                    match &p.donde {
                        Donde::Equipo(id) => est.marcar_equipo(id),
                        Donde::Cable(n) => est.cable_sel = Some(*n),
                        Donde::Corriente(n) => est.corriente_sel = Some(*n),
                        Donde::Nada => {}
                    }
                }
                ui.add(egui::Label::new(RichText::new(&p.detalle).weak()).wrap());
            });
        });
    }
}
