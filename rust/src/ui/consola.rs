//! Pestaña «Consola»: terminal por el cable de consola del switch y «Leer configuración», que pide la configuración
//! (`show running-config`, o `display current-configuration` si el switch es Comware), avanza sola los «--More--», la
//! guarda en «configuraciones» y la deja en el switch que se elija: VLAN, modo, descripción… de cada puerto. También se
//! puede abrir una configuración guardada (log de PuTTY, copia por TFTP).

use crate::config_switch;
use crate::consola::{self, Consola, Pantalla};
use crate::modelo::*;
use super::comun::{tarjeta, AVISO, PAPEL, TINTA};
use egui::{RichText, Ui};
use std::path::Path;

struct Leyendo {
    inicio: usize,
    /// 0: show running-config; 1: display current-configuration
    intento: u8,
    ultimo: f64,
}

pub struct EstadoConsola {
    puertos: Vec<String>,
    puerto: String,
    baudios: u32,
    consola: Option<Consola>,
    pantalla: Pantalla,
    entrada: String,
    leyendo: Option<Leyendo>,
    /// (texto, nombre que dice la configuración, de dónde salió, si terminó sin volver al prompt)
    leida: Option<(String, String, String, bool)>,
    destino: Option<String>,
    pub info: String,
    /// cuándo llegó lo último (para no redibujar rápido con la consola quieta)
    ultimo_dato: f64,
}

impl Default for EstadoConsola {
    fn default() -> Self {
        let puertos = consola::puertos();
        EstadoConsola { puerto: puertos.last().cloned().unwrap_or_default(), puertos, baudios: 9600, consola: None,
                        pantalla: Pantalla::default(), entrada: String::new(), leyendo: None, leida: None, destino: None,
                        info: String::new(), ultimo_dato: 0.0 }
    }
}

impl EstadoConsola {
    fn tomar_leida(&mut self, texto: String, origen: String, incompleta: bool, taller: &Taller) {
        let nombre = config_switch::leer(&texto, 0, 0).nombre;
        let parecido = |s: &&Switch| !nombre.is_empty() && s.nombre.eq_ignore_ascii_case(&nombre);
        self.destino = taller.switches.iter().find(parecido).map(|s| s.id.clone());
        self.leida = Some((texto, nombre, origen, incompleta));
    }
}

/// Guarda el texto en «configuraciones» y devuelve dónde quedó (o el error).
fn guardar_texto(campo: &Path, nombre: &str, texto: &str) -> String {
    let carpeta = campo.join("configuraciones");
    let base = if nombre.is_empty() { "switch".to_string() } else { archivo(nombre).trim_end_matches(".json").to_string() };
    let ruta = carpeta.join(format!("{base}_{}.txt", crate::red::hora_local("%Y-%m-%d_%H%M")));
    match std::fs::create_dir_all(&carpeta).and_then(|_| std::fs::write(&ruta, config_switch::sin_claves(texto).replace('\n', "\r\n"))) {
        Ok(()) => format!("leída por consola, guardada (sin las claves) en {}", ruta.display()),
        Err(e) => format!("leída por consola (no se pudo guardar el texto: {e})"),
    }
}

/// Devuelve el id de un switch para mostrar en la pestaña «Switch» (después de cargarle la configuración).
pub fn panel(ui: &mut Ui, est: &mut EstadoConsola, taller: &mut Taller, campo: &Path) -> Option<String> {
    let ahora = ui.ctx().input(|i| i.time);
    let mut mostrar = None;

    // ---------- lo que llega ----------
    if let Some(c) = &est.consola {
        let datos = c.tomar();
        if !datos.is_empty() {
            est.pantalla.agregar(&datos);
            est.ultimo_dato = ahora;
            if let Some(l) = &mut est.leyendo {
                l.ultimo = ahora;
            }
            if est.pantalla.pide_mas() {
                est.pantalla.borrar_linea_actual();
                c.mandar(b" ");
            }
        }
        if !c.viva() {
            est.info = c.error().unwrap_or_else(|| "Se cerró la consola.".into());
            est.consola = None;
            est.leyendo = None;
        }
        let rapido = est.leyendo.is_some() || ahora - est.ultimo_dato < 1.0;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if rapido { 60 } else { 250 }));
    }
    // ---------- ¿terminó de mandar la configuración? ----------
    if let (Some(l), Some(c)) = (&est.leyendo, &est.consola) {
        let quieto = ahora - l.ultimo;
        if (quieto > 2.0 && est.pantalla.en_prompt()) || quieto > 10.0 {
            // sin el prompt al final: un «--More--» que no se reconoció, o se cortó el cable
            let incompleta = !est.pantalla.en_prompt();
            let texto = est.pantalla.texto.get(l.inicio.min(est.pantalla.texto.len())..).unwrap_or("").to_string();
            let (cuerpo, no_entendio) = consola::cortar_salida(&texto);
            if no_entendio && l.intento == 0 {
                est.leyendo = Some(Leyendo { inicio: est.pantalla.texto.len(), intento: 1, ultimo: ahora });
                c.mandar(b"display current-configuration\r");
            } else {
                est.leyendo = None;
                if no_entendio || cuerpo.lines().count() < 3 {
                    est.info = "El switch no devolvió la configuración. Fijate de haber entrado con usuario y clave y, en Cisco y Ruckus, \
                                de estar en modo «enable» (el prompt termina en #).".into();
                } else {
                    let nombre = config_switch::leer(&cuerpo, 0, 0).nombre;
                    let origen = guardar_texto(campo, &nombre, &cuerpo);
                    est.tomar_leida(cuerpo, origen, incompleta, taller);
                    est.info.clear();
                }
            }
        }
    }

    // ---------- barra ----------
    ui.horizontal(|ui| {
        let conectada = est.consola.is_some();
        ui.label("Puerto:");
        ui.add_enabled_ui(!conectada, |ui| {
            egui::ComboBox::from_id_salt("puerto_com").selected_text(if est.puerto.is_empty() { "(ninguno)" } else { est.puerto.as_str() })
                .width(110.0).show_ui(ui, |ui| {
                    for p in &est.puertos {
                        ui.selectable_value(&mut est.puerto, p.clone(), p);
                    }
                });
            if ui.button("↻").on_hover_text("Volver a buscar los puertos (después de enchufar el cable USB)").clicked() {
                est.puertos = consola::puertos();
                if !est.puertos.contains(&est.puerto) {
                    est.puerto = est.puertos.last().cloned().unwrap_or_default();
                }
            }
            ui.label("Velocidad:");
            egui::ComboBox::from_id_salt("baudios").selected_text(est.baudios.to_string()).width(80.0).show_ui(ui, |ui| {
                for b in [9600, 19200, 38400, 57600, 115200] {
                    ui.selectable_value(&mut est.baudios, b, b.to_string());
                }
            });
        });
        if conectada {
            if ui.button("Desconectar").clicked() {
                est.consola = None;
                est.leyendo = None;
            }
        } else if ui.add_enabled(!est.puerto.is_empty(), egui::Button::new("Conectar")).clicked() {
            match Consola::abrir(&est.puerto, est.baudios) {
                Ok(c) => {
                    c.mandar(b"\r");
                    est.consola = Some(c);
                    est.info.clear();
                }
                Err(e) => est.info = e,
            }
        }
        ui.add_space(16.0);
        let puede_leer = est.consola.is_some() && est.leyendo.is_none();
        if ui.add_enabled(puede_leer, egui::Button::new("Leer configuración"))
            .on_hover_text("Pide la configuración al switch (show running-config) y pasa sola las páginas").clicked()
        {
            if let Some(c) = &est.consola {
                est.leyendo = Some(Leyendo { inicio: est.pantalla.texto.len(), intento: 0, ultimo: ahora });
                c.mandar(b"show running-config\r");
            }
        }
        if ui.button("Abrir archivo de configuración…").clicked() {
            if let Some(ruta) = rfd::FileDialog::new().add_filter("Configuración", &["txt", "cfg", "conf", "log"]).pick_file() {
                match std::fs::read(&ruta) {
                    Ok(datos) => est.tomar_leida(Pantalla::limpiar(&datos), format!("abierta de {}", ruta.display()), false, taller),
                    Err(e) => est.info = format!("No se pudo leer {}: {e}", ruta.display()),
                }
            }
        }
        if est.leyendo.is_some() {
            ui.spinner();
            ui.label("leyendo la configuración…");
        }
    });
    if est.puertos.is_empty() && est.consola.is_none() {
        ui.colored_label(AVISO, "No hay puertos COM: enchufá el cable de consola (USB) y apretá ↻. Si sigue sin aparecer, \
                                                              falta el controlador del cable.");
    }
    ui.weak("Conectá el cable de consola, apretá «Conectar» y Enter. Entrá vos con usuario y clave (abajo, en «Escribir»: no se guardan); \
             en Cisco y Ruckus pasá a «enable». Después, «Leer configuración». Casi todos los switches usan 9600.");
    if !est.info.is_empty() {
        ui.colored_label(AVISO, est.info.as_str());
    }

    // ---------- la configuración leída ----------
    let mut descartar = false;
    if let Some((texto, nombre, origen, incompleta)) = &est.leida {
        tarjeta().show(ui, |ui| {
            let titulo = if nombre.is_empty() { "Configuración leída".to_string() } else { format!("Configuración de «{nombre}»") };
            ui.label(RichText::new(titulo).font(super::comun::media(14.0)));
            ui.weak(origen.as_str());
            ui.horizontal(|ui| {
                ui.label("Guardarla en el switch:");
                let elegido = est.destino.as_ref().and_then(|id| taller.switch(id)).map(|s| s.nombre.clone()).unwrap_or("(elegí)".into());
                egui::ComboBox::from_id_salt("destino_config").selected_text(elegido).width(220.0).show_ui(ui, |ui| {
                    for s in taller.switches.iter().filter(|s| s.tipo == SWITCH_T) {
                        ui.selectable_value(&mut est.destino, Some(s.id.clone()), &s.nombre);
                    }
                });
            });
            // lo que va a pasar con el tamaño del switch elegido (se recalcula al corregir «Puertos» y «SFP»)
            let previa = est.destino.as_ref().and_then(|id| taller.switch(id))
                .map(|s| (s.id.clone(), s.nombre.clone(), config_switch::leer(texto, s.cobre, s.sfp), s.cobre, s.sfp));
            let mut avisos = Vec::new();
            if *incompleta {
                avisos.push("La lectura terminó sin volver al prompt del switch: puede estar incompleta (si la guardás, reemplaza la que tiene).".to_string());
            }
            let mut vacia = false;
            if let Some((_, nombre_sw, l, cobre, sfp)) = &previa {
                ui.label(format!("Se cargan {} puertos y {} VLANs en «{nombre_sw}» ({cobre} + {sfp} SFP); reemplaza la configuración que tenga.",
                                 l.puertos.len(), l.vlans.len()));
                avisos.extend(config_switch::avisos(l, nombre_sw, *cobre, *sfp));
                vacia = l.puertos.is_empty();
            }
            for a in &avisos {
                ui.colored_label(AVISO, format!("⚠ {a}"));
            }
            if vacia {
                ui.colored_label(AVISO, "No encontré ningún puerto en este texto: ¿es la configuración de un switch? Guardarla dejaría el switch sin configuración.");
            }
            ui.horizontal(|ui| {
                let boton = if avisos.is_empty() { "Guardar en ese switch" } else { "Guardar igual" };
                if ui.add_enabled(previa.is_some() && !vacia, egui::Button::new(boton)).clicked()
                    && let Some((id, nombre_sw, l, _, _)) = previa
                {
                    let n = l.puertos.len();
                    let origen = if *incompleta { format!("{origen} (puede estar incompleta)") } else { origen.clone() };
                    taller.aplicar_config(&id, l, &origen);
                    est.info = format!("Listo: {n} puertos con configuración en «{nombre_sw}».");
                    mostrar = Some(id);
                    descartar = true;
                }
                if ui.button("Descartar").clicked() {
                    descartar = true;
                }
            });
            if taller.switches.iter().all(|s| s.tipo != SWITCH_T) {
                ui.weak("Primero creá el switch en la pestaña «Switch» (con su cantidad de puertos).");
            }
        });
    }
    if descartar {
        est.leida = None;
    }

    // ---------- escribir ----------
    ui.horizontal(|ui| {
        ui.label("Escribir:");
        let actual = est.pantalla.linea_actual().to_lowercase();
        let oculto = actual.contains("assword") || actual.contains("clave");
        let r = ui.add_enabled(est.consola.is_some(), egui::TextEdit::singleline(&mut est.entrada).password(oculto).desired_width(360.0)
            .hint_text(if oculto { "clave (no se muestra ni se guarda)" } else { "comando y Enter" }));
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if let Some(c) = &est.consola {
                c.mandar(format!("{}\r", est.entrada).as_bytes());
            }
            est.entrada.clear();
            r.request_focus();
        }
        for (texto, bytes, ayuda) in [("Enter", &b"\r"[..], "Manda un Enter"), ("Espacio", b" ", "Siguiente página"),
                                      ("Ctrl+C", b"\x03", "Corta lo que está haciendo el switch"), ("?", b"?", "Ayuda del switch")] {
            if ui.add_enabled(est.consola.is_some(), egui::Button::new(texto)).on_hover_text(ayuda).clicked() {
                if let Some(c) = &est.consola {
                    c.mandar(bytes);
                }
            }
        }
    });

    // ---------- la terminal ----------
    let texto = &est.pantalla.texto;
    let desde = texto.rmatch_indices('\n').nth(800).map(|(i, _)| i + 1).unwrap_or(0);
    let vacia = if est.consola.is_some() { "(conectado: todavía no llegó nada del switch; apretá «Enter»)" } else { "(sin conectar)" };
    tarjeta().fill(TINTA).show(ui, |ui| {
        egui::ScrollArea::both().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(if texto.is_empty() { vacia } else { &texto[desde..] })
                .monospace().color(PAPEL)).extend());
        });
    });
    mostrar
}
