//! La ventana: elegir la placa, escuchar, ver qué hay en la punta del cable, y las pestañas Switch, Rack y Detalle.
//! Es `Ventana` de identificar_equipo.py, con la misma lógica de link (un corte corto no corta la lectura).

#[cfg(test)]
mod captura;
pub mod comun;
pub mod consola;
pub mod dibujo;
pub mod rack;
pub mod rack3d;
pub mod rack_paneles;
mod rack_plan;
pub mod switch;

use crate::analizador::Resultado;
use crate::base::Base;
use crate::carpetas::{self, Carpetas};
use crate::escucha::{self, ahora, Escucha, Lectura};
use crate::modelo::{self, *};
use crate::plan_red::{self, Idioma};
use crate::red::{self, EstadoNpcap, Placa};
use crate::reglas::Oui;
use comun::*;
use egui::{Color32, RichText, Vec2};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TITULO: &str = "Linko";
const URL_NPCAP: &str = "https://npcap.com/#download";
/// La guía de la regla de pasos: (lo que dice la regla, lo que explica con el mouse encima).
const PASOS: [(&str, &str); 6] = [("Placa", "Elegí la placa de red donde vas a conectar el cable"), ("Escuchar", "Apretá «Escuchar»"),
                                  ("Cable", "Conectá el cable (con inyector si el equipo va por PoE)"),
                                  ("Esperar", "Esperá hasta 3 minutos: una cámara o un AP tarda en arrancar y presentarse"),
                                  ("Puerto", "Clic en su puerto del switch"), ("Desconectar", "Desconectá el cable: se guarda solo")];

pub enum Dialogo {
    Mensaje { titulo: String, texto: String },
    Npcap(EstadoNpcap),
    Ayuda,
    /// (nombre, nombre con que estaba guardado: vacío si es nuevo, color)
    Colores { lista: Vec<(String, String, [u8; 3])>, error: String },
    NombreSwitch { renombrar: Option<String>, nombre: String },
    Achicar { id: String, cobre: u32, sfp: u32, lista: Vec<String> },
    Reemplazar { id: String, p: i32, clave: String, texto: String },
    Puerto { id: String, p: i32, titulo: String, campos: [String; 4], original: [String; 4], info: String, ocupado: bool },
    DescartarFicha { clave: String, texto: String },
    /// `plantilla`: 0, vacío; si no, el lugar en `catalogo::PLANTILLAS` más uno
    NombreRack { renombrar: Option<String>, nombre: String, plantilla: usize },
    /// los cables que propone «Cablear solo…», para confirmar
    Cablear { rack: String, cables: Vec<Cable> },
    EliminarRack(String),
    Equipo { tipo: String, editar: Option<String>, nombre: String, cobre: u32, sfp: u32 },
    /// un modelo que no está en el catálogo
    ModeloPropio { modelo: crate::catalogo::Propio, error: String },
    /// la configuración hecha para un equipo, en ese idioma
    Config { rack: String, id: String, idioma: Idioma, texto: String },
    /// (id, nombre de ahora, el nuevo), para confirmar
    Renombrar(Vec<(String, String, String)>),
    Sacar { rack: String, id: String },
    Eliminar { rack: String, id: String },
}

impl Dialogo {
    pub fn config(taller: &Taller, rack: &str, id: &str, idioma: Idioma) -> Dialogo {
        let texto = taller.rack(rack).zip(taller.switch(id)).map_or(String::new(), |(r, s)| plan_red::generar(&taller.plan, r, &taller.por_id(), s, idioma));
        Dialogo::Config { rack: rack.into(), id: id.into(), idioma, texto }
    }
}

/// El cuadro de un puerto: ver lo que tiene, corregirlo, liberarlo o cargarlo a mano.
pub fn dialogo_puerto(sw: &Switch, p: i32) -> Dialogo {
    let f = sw.puertos.get(&p).cloned().unwrap_or_default();
    let grupo = if f.grupo.is_empty() { GRUPOS[0].0.to_string() } else { f.grupo.clone() };
    let campos = [f.nombre.clone(), grupo, f.ip.clone(), f.nota.clone()];
    let mut info = [f.marca.clone(), f.modelo.clone(), f.mac.clone(), f.fecha.clone()].into_iter().filter(|x| !x.is_empty())
        .collect::<Vec<_>>().join(" · ");
    if let Some(c) = sw.config.get(&p) {
        let del_switch = [c.interfaz.clone(), c.resumen(&sw.vlans), c.descripcion.clone()].into_iter().filter(|x| !x.is_empty())
            .collect::<Vec<_>>().join(" · ");
        info = if info.is_empty() { format!("En el switch: {del_switch}") } else { format!("{info}\nEn el switch: {del_switch}") };
    }
    Dialogo::Puerto { id: sw.id.clone(), p, titulo: format!("Puerto {} · {}", sw.numero(p), sw.nombre), original: campos.clone(), campos,
                      info, ocupado: sw.puertos.contains_key(&p) }
}

#[derive(PartialEq, Clone, Copy)]
enum Pestana {
    Switch,
    Rack,
    Juntos,
    Detalle,
    Consola,
}

pub struct Ventana {
    c: &'static Carpetas,
    oui: Arc<Oui>,
    base: Arc<Base>,
    placas: Vec<Placa>,
    placa: Option<usize>,
    vigilada: Arc<Mutex<Option<Placa>>>,
    leido: Arc<Mutex<Option<(String, (Option<bool>, Option<u64>))>>>,
    enlace_actual: (Option<bool>, Option<u64>),
    link_desde: Option<f64>,
    caida: Option<f64>,
    cortado: bool,
    escucha: Option<Escucha>,
    ultimo_tic: f64,
    automatico: bool,
    arp_auto: bool,
    redes: String,
    nota: String,
    enlace: String,
    reloj: String,
    estado: String,
    anterior: String,
    linea: (String, Color32),
    /// lo que anunció el switch del puerto donde está el cable (LLDP/CDP)
    puerto_switch: Option<crate::analizador::InfoPuerto>,
    categoria: Option<(String, Color32)>,
    avisos: String,
    detalle: String,
    lectura_vista: Option<u64>,
    ultimo_guardado: String,
    aviso_arp_visto: String,
    puede_barrer: bool,
    barrido: Arc<Mutex<Option<String>>>,
    cancelar_barrido: Arc<AtomicBool>,
    taller: Taller,
    pestana: Pestana,
    est_switch: switch::EstadoSwitch,
    est_rack: rack::EstadoRack,
    est_consola: consola::EstadoConsola,
    dialogo: Option<Dialogo>,
    /// un diálogo que se abre cuando se cierre el actual
    siguiente: Option<Dialogo>,
    /// en qué ventana se muestra el diálogo (la que lo pidió)
    dialogo_en: Option<egui::ViewportId>,
    /// «Switch» y «Rack» abiertos en su propia ventana
    ventana_switch: bool,
    ventana_rack: bool,
    logo: egui::TextureHandle,
}

impl Ventana {
    fn new(cc: &eframe::CreationContext<'_>) -> Ventana {
        fuentes(&cc.egui_ctx);
        estilo(&cc.egui_ctx); // DESIGN.md
        let c = carpetas::carpetas();
        let config = carpetas::leer_config(c);
        let texto = |k: &str| config.get(k).and_then(Value::as_str).map(str::to_string);
        let si = |k: &str| config.get(k).and_then(Value::as_bool).unwrap_or(true);
        let mut v = Ventana {
            c, oui: Arc::new(carpetas::cargar_oui()), base: Arc::new(Base::default()), placas: vec![], placa: None,
            vigilada: Arc::new(Mutex::new(None)), leido: Arc::new(Mutex::new(None)), enlace_actual: (None, None),
            link_desde: None, caida: None, cortado: false, escucha: None, ultimo_tic: 0.0, automatico: si("automatico"),
            arp_auto: si("arp_automatico"), redes: texto("redes").unwrap_or_else(|| "192.168.1.0/24, 192.168.0.0/24".into()),
            nota: String::new(), enlace: "Link: —".into(), reloj: String::new(), estado: String::new(), anterior: String::new(),
            linea: ("Elegí la placa y apretá «Escuchar».".into(), TINTA), categoria: None, avisos: String::new(),
            detalle: String::new(), lectura_vista: None, ultimo_guardado: String::new(), aviso_arp_visto: String::new(),
            puede_barrer: false, barrido: Arc::new(Mutex::new(None)), cancelar_barrido: Arc::new(AtomicBool::new(false)),
            taller: Taller::cargar(&c.campo), pestana: Pestana::Switch, est_switch: Default::default(),
            est_rack: Default::default(), est_consola: Default::default(), puerto_switch: None, dialogo: None, siguiente: None, dialogo_en: None, ventana_switch: false, ventana_rack: false,
            logo: {
                let i = icono();
                let imagen = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
                // con mipmaps: se muestra a 30 px y sin ellos el achique se ve serruchado
                let opciones = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
                cc.egui_ctx.load_texture("logo", imagen, opciones)
            },
        };
        v.est_switch.elegido = texto("switch").and_then(|n| v.taller.por_nombre(&n).map(|s| s.id.clone()));
        v.est_rack.tres_d = si("rack_3d");
        v.est_rack.elegido = texto("rack").filter(|n| v.taller.rack(n).is_some());
        v.taller.cargar_grupos();
        v.pestana = match texto("pestana").as_deref() { Some("rack") => Pestana::Rack, Some("juntos") => Pestana::Juntos,
                                                        Some("detalle") => Pestana::Detalle, Some("consola") => Pestana::Consola,
                                                        _ => Pestana::Switch };
        let copiados = carpetas::preparar_base(c);
        v.cargar_base();
        match copiados {
            Ok(lista) if !lista.is_empty() => v.estado.push_str(&format!(" · base actualizada: {}", lista.join(", "))),
            Err(e) => v.dialogo = Some(Dialogo::Mensaje { titulo: TITULO.into(), texto: format!("No pude preparar la carpeta de la base:\n{e}") }),
            _ => {}
        }
        v.cargar_placas(texto("placa").as_deref(), false);
        let estado = red::estado_npcap();
        if estado != EstadoNpcap::Ok && v.dialogo.is_none() {
            v.dialogo = Some(Dialogo::Npcap(estado));
        }
        // hilo: solo lee el estado del link de la placa elegida; la ventana lo levanta en cada cuadro
        let (vigilada, leido, ctx) = (v.vigilada.clone(), v.leido.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || loop {
            let placa = vigilada.lock().unwrap().clone();
            if let Some(p) = placa {
                let estado = red::estado_enlace(&p);
                *leido.lock().unwrap() = Some((p.dispositivo.clone(), estado));
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_millis(500));
        });
        v
    }

    // ---------- configuración y base ----------

    fn guardar_config(&self) {
        let mut m = Map::new();
        m.insert("placa".into(), json!(self.placa_actual().map(|p| p.nombre.clone()).unwrap_or_default()));
        m.insert("redes".into(), json!(self.redes));
        m.insert("automatico".into(), json!(self.automatico));
        m.insert("arp_automatico".into(), json!(self.arp_auto));
        m.insert("switch".into(), json!(self.est_switch.elegido.as_ref().and_then(|id| self.taller.switch(id)).map(|s| s.nombre.clone()).unwrap_or_default()));
        m.insert("rack".into(), json!(self.est_rack.elegido.clone().unwrap_or_default()));
        m.insert("rack_3d".into(), json!(self.est_rack.tres_d));
        let pestana = match self.pestana { Pestana::Switch => "switch", Pestana::Rack => "rack", Pestana::Juntos => "juntos", Pestana::Detalle => "detalle",
                                           Pestana::Consola => "consola" };
        m.insert("pestana".into(), json!(pestana));
        carpetas::guardar_config(self.c, &m);
    }

    fn cargar_base(&mut self) {
        self.base = Arc::new(Base::cargar(&self.c.base));
        self.estado = format!("Base: {} IPs, {} cámaras · {}{}", self.base.len(), self.base.camaras(), self.c.base.display(),
                              if self.oui.is_empty() { " · falta oui.csv: no se va a ver la marca" } else { "" });
    }

    fn cargar_placas(&mut self, elegida: Option<&str>, _recargar: bool) {
        let anterior = self.placa_actual().map(|p| p.nombre.clone());
        self.placas = red::placas(&crate::npcap::dispositivos());
        let nombre = elegida.map(str::to_string).or(anterior);
        self.placa = self.placas.iter().position(|p| Some(&p.nombre) == nombre.as_ref()).or(if self.placas.is_empty() { None } else { Some(0) });
        if self.placas.is_empty() {
            self.linea = ("No encontré placas de red. ¿Está instalado Npcap?".into(), AVISO);
        }
        self.placa_elegida();
    }

    fn placa_actual(&self) -> Option<&Placa> {
        self.placa.and_then(|i| self.placas.get(i))
    }

    fn placa_elegida(&mut self) {
        let placa = self.placa_actual().cloned();
        *self.vigilada.lock().unwrap() = placa.clone();
        *self.leido.lock().unwrap() = None;
        self.enlace_actual = (None, None);
        self.link_desde = None;
        self.enlace = if placa.is_some() { "Link: leyendo…".into() } else { "Link: —".into() };
        self.avisos = match &placa {
            Some(p) if !p.ip.is_empty() && !p.ip.starts_with("169.254.") => format!(
                "Esta placa tiene IP ({}): Windows también va a mandar sus paquetes por el cable. No molesta (se filtran), pero lo \
                 ideal es dejarla sin IP (ver Ayuda).", p.ip),
            _ => String::new(),
        };
    }

    // ---------- link ----------

    fn revisar_enlace(&mut self) {
        let leido = self.leido.lock().unwrap().clone();
        if let Some((dispositivo, estado)) = leido {
            if self.placa_actual().is_some_and(|p| p.dispositivo == dispositivo) {
                self.mostrar_enlace(estado);
            }
        }
        // el link tiene que estar caído un rato para tomarlo como «sacaron el cable»: un equipo que arranca, o que
        // renegocia la velocidad, corta el link un instante y no tiene que perder lo que ya se sabe de él
        if let (Some(escucha), Some(caida)) = (&self.escucha, self.caida) {
            if !self.cortado && ahora() - caida >= escucha::UMBRAL_CORTE && self.automatico {
                self.cortado = true;
                let hubo_link = self.link_desde.map(|d| caida - d).unwrap_or(0.0);
                escucha.estado().cortar(hubo_link >= 10.0); // un equipo mudo un buen rato también es un dato
                self.estado = "Cable desconectado. Conectá el siguiente: si vuelve a hablar el mismo equipo, sigue esa lectura.".into();
            }
        }
    }

    fn mostrar_enlace(&mut self, estado: (Option<bool>, Option<u64>)) {
        let antes = self.enlace_actual.0;
        self.enlace_actual = estado;
        let (conectada, velocidad) = estado;
        if conectada == Some(true) && antes != Some(true) {
            self.link_desde = Some(ahora());
            self.caida = None;
            self.cortado = false;
            if let Some(e) = &self.escucha {
                e.estado().link_volvio(self.link_desde);
            }
        } else if conectada == Some(false) && antes == Some(true) {
            self.caida = Some(ahora());
            if let Some(e) = &self.escucha {
                e.estado().link_cayo(self.automatico);
            }
        }
        self.enlace = match conectada {
            None => "Link: no lo pude leer".into(),
            Some(true) => velocidad.map(|v| format!("Link: conectado a {v} Mbps")).unwrap_or("Link: conectado".into()),
            Some(false) if self.escucha.is_some() && self.caida.is_some() && !self.cortado =>
                "Link: se cortó (si vuelve enseguida, sigue la misma lectura)".into(),
            Some(false) => "Link: sin cable (o el equipo no prende)".into(),
        };
    }

    // ---------- escucha ----------

    fn escuchar(&mut self) {
        let Some(placa) = self.placa_actual().cloned() else {
            self.dialogo = Some(Dialogo::Mensaje { titulo: TITULO.into(), texto: "Elegí la placa de red donde vas a conectar el cable.".into() });
            return;
        };
        self.cargar_base(); // por si se agregaron exports
        let escucha = match Escucha::abrir(placa, Some(self.base.clone()), self.oui.clone(), self.c.campo.clone()) {
            Ok(e) => e,
            Err(e) => {
                self.dialogo = Some(Dialogo::Mensaje { titulo: TITULO.into(),
                    texto: format!("No pude escuchar en esa placa:\n{e}\n\nSi falta Npcap, se instala desde {URL_NPCAP}") });
                return;
            }
        };
        self.caida = None;
        self.cortado = false;
        self.lectura_vista = None;
        {
            let mut e = escucha.estado();
            e.arp_automatico = self.arp_auto;
            match self.enlace_actual.0 {
                Some(true) => e.link_volvio(self.link_desde),
                Some(false) => e.link_cayo(false),
                None => {}
            }
        }
        self.escucha = Some(escucha);
        self.guardar_config();
        self.detalle.clear();
        self.ultimo_tic = 0.0;
    }

    fn clave(inicio: f64) -> String {
        format!("L{}", (inicio * 1000.0) as i64)
    }

    fn tic(&mut self) {
        let Some(escucha) = self.escucha.clone() else { return };
        let t = escucha.tic(true);
        if Some(t.lectura) != self.lectura_vista {
            // otro cable (o volvió el mismo equipo): la nota es de esa lectura
            self.lectura_vista = Some(t.lectura);
            self.nota = t.nota.clone();
        }
        escucha.poner_nota(t.lectura, self.nota.trim());
        let terminadas = escucha.estado().retirar_terminadas();
        for l in terminadas {
            self.guardar(l);
        }
        self.anterior = match &t.pendiente {
            Some((r, ..)) => format!("Último cable (se guarda en cuanto hable otro equipo): {}", r.linea),
            None => self.ultimo_guardado.clone(),
        };
        if !t.aviso_arp.is_empty() && t.aviso_arp != self.aviso_arp_visto {
            self.aviso_arp_visto = t.aviso_arp.clone();
            self.estado = t.aviso_arp.clone();
        }
        if let Some(e) = &t.error_captura {
            self.estado = format!("La captura se cortó ({e}): apretá «Terminar y guardar» y volvé a escuchar.");
        }
        self.pintar(&t.r, ahora() - t.inicio, &t.enviados, t.en_espera);
        let mut vivas = Vec::new();
        if t.r.equipos > 0 {
            vivas.push(modelo::ficha_de(&t.r, &Self::clave(t.inicio), self.nota.trim()));
        }
        if let Some((r, _, inicio, nota)) = &t.pendiente {
            vivas.push(modelo::ficha_de(r, &Self::clave(*inicio), nota));
        }
        self.taller.mostrar(vivas);
    }

    fn texto_sin_equipo(&self, inicio: f64) -> String {
        let (conectada, velocidad) = self.enlace_actual;
        if conectada == Some(false) {
            return if self.cortado { "Cable desconectado. Conectá el siguiente.".into() }
                   else { "Sin link: conectá el cable (y el inyector, si el equipo va por PoE).".into() };
        }
        let segundos = ahora() - self.link_desde.unwrap_or(0.0).max(inicio);
        if velocidad == Some(10) && segundos >= 20.0 {
            return "Link a 10 Mbps y ningún dato: casi seguro una PC apagada (Wake-on-LAN). Identificala por la etiqueta.".into();
        }
        if segundos < escucha::ESPERA {
            return format!("Escuchando… el equipo todavía no mandó nada ({} s de {}).", segundos as i64, escucha::ESPERA as i64);
        }
        "Hay link pero el equipo no mandó nada. Probá «Buscar IP por ARP».".into()
    }

    fn pintar(&mut self, r: &Resultado, segundos: f64, enviados: &[(String, u64)], en_espera: bool) {
        let s = segundos.max(0.0) as i64;
        self.reloj = format!("{:02}:{:02}", s / 60, s % 60);
        self.puerto_switch = r.puerto.clone();
        if r.equipos > 0 {
            let color = if r.categoria == "Uplink" { AZUL_OSCURO } else if r.identificado { VERDE } else { TINTA };
            self.linea = (r.linea.clone(), color);
            self.avisos = r.avisos.iter().map(|a| format!("⚠ {a}")).collect::<Vec<_>>().join("\n");
            self.categoria = Some((r.categoria.to_uppercase(), color_de_grupo(grupo_de(&r.tipo))));
        } else {
            self.linea = (self.texto_sin_equipo(ahora() - segundos), TINTA);
            self.avisos.clear();
            self.categoria = None;
        }
        let pie = if enviados.is_empty() { "nada".to_string() } else { enviados.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ") };
        self.detalle = format!("{}\n\nLa notebook mandó: {pie}", r.detalle.join("\n"));
        self.puede_barrer = r.puede_transmitir && !en_espera;
    }

    /// Una fila en lecturas.csv por cada lectura terminada (y su ficha, si no tiene puerto, a «Sin asignar»).
    fn guardar(&mut self, mut lectura: Lectura) {
        let r = lectura.analizador.resultado();
        let resultado = if r.linea.is_empty() { "Sin datos: hubo link, pero el equipo no mandó nada".to_string() } else { r.linea.clone() };
        if r.equipos > 0 {
            // antes del CSV: si está abierto en Excel, la ficha no se pierde
            self.taller.terminada(modelo::ficha_de(&r, &Self::clave(lectura.inicio), &lectura.nota));
        }
        match carpetas::guardar_lectura(&self.c.lecturas(), &r, &resultado, &lectura.nota, lectura.ruta.as_deref()) {
            Ok(()) => {
                self.estado = format!("Guardado en {}{}", self.c.lecturas().display(),
                                      lectura.ruta.as_ref().and_then(|p| p.file_name()).map(|n| format!(" · captura {}", n.to_string_lossy())).unwrap_or_default());
                self.ultimo_guardado = format!("Último cable: {}{resultado}", if r.categoria.is_empty() { String::new() } else { format!("{} · ", r.categoria) });
                self.anterior = self.ultimo_guardado.clone();
            }
            Err(e) => self.estado = format!("No pude guardar la lectura (¿lecturas.csv abierto en Excel?): {e}"),
        }
    }

    fn terminar(&mut self) {
        let Some(escucha) = self.escucha.take() else { return };
        self.cancelar_barrido.store(true, Ordering::Relaxed);
        let actual = escucha.estado().lectura.id;
        escucha.poner_nota(actual, self.nota.trim());
        let t = escucha.tic(false);
        self.pintar(&t.r, ahora() - t.inicio, &t.enviados, t.en_espera);
        let hubo_link = if self.enlace_actual.0 == Some(true) { self.link_desde.map(|d| ahora() - d).unwrap_or(0.0) } else { 0.0 };
        for mut l in escucha.detener() {
            if l.id != actual || l.equipos() > 0 || hubo_link >= 10.0 {
                self.guardar(l);
            } else {
                l.descartar();
            }
        }
        self.taller.mostrar(vec![]);
        self.nota.clear();
        self.puede_barrer = false;
    }

    fn barrido(&mut self) {
        let Some(escucha) = self.escucha.clone() else { return };
        let redes: Vec<String> = self.redes.replace(';', ",").split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        if let Some(Err(e)) = redes.iter().map(|r| escucha::hosts(r)).find(Result::is_err) {
            self.dialogo = Some(Dialogo::Mensaje { titulo: TITULO.into(), texto: format!("Red mal escrita: {e}\nEjemplo: 10.0.10.0/23, 192.168.1.0/24") });
            return;
        }
        self.guardar_config();
        self.puede_barrer = false;
        self.cancelar_barrido = Arc::new(AtomicBool::new(false));
        let (salida, cancelar) = (self.barrido.clone(), self.cancelar_barrido.clone());
        std::thread::spawn(move || {
            let progreso = |hechas: usize, total: usize| *salida.lock().unwrap() = Some(format!("Barrido ARP: {hechas} de {total} direcciones…"));
            let mensaje = escucha.barrido_arp(&redes, &progreso, &|| cancelar.load(Ordering::Relaxed))
                .unwrap_or_else(|e| format!("Falló el barrido: {e}"));
            *salida.lock().unwrap() = Some(mensaje);
        });
    }

    // ---------- dibujo ----------

    /// El color de la luz de link: gris sin escuchar, roja titilando esperando el cable, verde con link.
    fn color_led(&self, ahora: f64) -> Color32 {
        let prendida = (ahora * 2.0).fract() < 0.5;
        let titila = |c: Color32| if prendida { c } else { mezclar(c, TINTA, 0.55) };
        match (self.escucha.is_some(), self.enlace_actual.0) {
            _ if self.categoria.is_some() => LED,
            (true, Some(true)) => titila(LED), // como la luz de actividad del equipo
            (true, _) => titila(ROJO),
            (false, Some(true)) => LED,
            _ => Color32::from_rgb(0xa8, 0xa6, 0x9e),
        }
    }

    /// En qué paso de la guía está (índice de `PASOS`): según la placa, la escucha, el link y si el equipo ya habló.
    fn paso_actual(&self) -> usize {
        match (self.placa.is_some(), self.escucha.is_some(), self.enlace_actual.0 == Some(true), self.categoria.is_some()) {
            (false, ..) => 0,
            (true, false, ..) => 1,
            (_, true, false, _) => 2,
            (_, true, true, false) => 3,
            _ => 4,
        }
    }

    /// El rótulo de arriba, como el de un plano: la placa y el botón, lo que se leyó en el cable y la regla de pasos.
    fn rotulo(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let escuchando = self.escucha.is_some();
        let cajas = fila(ui, &[150.0, 0.0, 120.0, 220.0], |ui, i| match i {
            0 => {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(egui::load::SizedTexture::new(self.logo.id(), [34.0, 34.0])));
                    ui.label(RichText::new(TITULO).font(negrita(26.0)));
                });
            }
            1 => {
                ui.label(rubro("Placa de red"));
                let texto = self.placa_actual().map(Placa::texto).unwrap_or_default();
                let mut elegida = self.placa;
                ui.add_enabled_ui(!escuchando, |ui| {
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("placa").selected_text(texto).width(ui.available_width() - 40.0).show_ui(ui, |ui| {
                            for (i, p) in self.placas.iter().enumerate() {
                                ui.selectable_value(&mut elegida, Some(i), p.texto());
                            }
                        });
                        if ui.button("↻").on_hover_text("Volver a buscar placas (un adaptador USB recién enchufado)").clicked() {
                            self.cargar_placas(None, true);
                        }
                    });
                });
                if elegida != self.placa {
                    self.placa = elegida;
                    self.placa_elegida();
                }
                if ui.checkbox(&mut self.automatico, "Al desconectar el cable, guardar y esperar el siguiente").changed() {
                    self.guardar_config();
                }
            }
            2 => {
                let ancho = ui.available_width();
                if ui.add_sized([ancho, 24.0], egui::Button::new("Colores…"))
                    .on_hover_text("Cambiar el color de los grupos o sumar grupos nuevos").clicked()
                {
                    let lista = grupos().into_iter().map(|(g, c)| (g.clone(), g, rgb(c))).collect();
                    self.dialogo = Some(Dialogo::Colores { lista, error: String::new() });
                }
                if ui.add_sized([ancho, 24.0], egui::Button::new("Ayuda")).clicked() {
                    self.dialogo = Some(Dialogo::Ayuda);
                }
            }
            _ => {} // el botón, encima de la celda entera
        });
        let c = cajas[3];
        let caja = egui::Rect::from_min_max(c.min + Vec2::new(0.5, 0.0), c.max - Vec2::new(0.0, 0.5)); // sin tapar las líneas
        let (texto, fondo) = if escuchando { ("Terminar y guardar", ROJO) } else { ("Escuchar", TINTA) };
        if boton(ui, caja, texto, fondo).clicked() {
            if escuchando { self.terminar() } else { self.escuchar() }
        }

        // lo que hay en la punta del cable, de corrido: cada dato en su celda
        fn valor(ui: &mut egui::Ui, v: Option<String>) {
            match v.filter(|v| !v.is_empty()) {
                Some(v) => ui.add(egui::Label::new(RichText::new(v).font(negrita(16.0))).wrap()),
                None => ui.label(RichText::new("—").font(negrita(16.0)).color(TENUE)),
            };
        }
        let ahora = ui.input(|i| i.time);
        let info = self.puerto_switch.as_ref();
        let puerto = info.map(|i| if i.puerto.is_empty() { i.descripcion.clone() } else { i.puerto.clone() });
        let vlan = info.and_then(|i| i.vlan.map(|v| match i.vlans.iter().find(|(x, n)| *x == v && !n.is_empty()) {
            Some((_, n)) => format!("{v} {n}"),
            None => v.to_string(),
        }));
        fila(ui, &[0.0, 150.0, 120.0, 150.0, 240.0], |ui, i| match i {
            0 => {
                ui.label(rubro("Lectura"));
                ui.add(egui::Label::new(RichText::new(&self.linea.0).font(negrita(20.0)).color(self.linea.1)).wrap());
            }
            1 => {
                ui.label(rubro("Grupo"));
                match &self.categoria {
                    Some((texto, color)) => {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                            led(ui.painter(), r.center(), 12.0, *color);
                            ui.label(RichText::new(texto).font(negrita(16.0)));
                        });
                    }
                    None => valor(ui, None),
                }
            }
            2 => {
                ui.label(rubro("Puerto"));
                valor(ui, puerto.clone());
            }
            3 => {
                ui.label(rubro("VLAN"));
                valor(ui, vlan.clone());
            }
            _ => {
                ui.label(rubro(&if self.reloj.is_empty() { "Link".to_string() } else { format!("Link · {}", self.reloj) }));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                    led(ui.painter(), r.center(), 12.0, self.color_led(ahora));
                    ui.add(egui::Label::new(RichText::new(self.enlace.trim_start_matches("Link:").trim()).font(media(14.0))).wrap());
                });
            }
        });

        // la regla de pasos: el que toca ahora, en rojo
        let actual = self.paso_actual();
        let (regla, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), egui::Sense::hover());
        let ancho = regla.width() / PASOS.len() as f32;
        for (n, (corto, largo)) in PASOS.iter().enumerate() {
            let c = egui::Rect::from_min_size(regla.min + Vec2::new(ancho * n as f32, 0.0), Vec2::new(ancho, regla.height()));
            let color = if n == actual { BLANCO } else if n < actual { TENUE } else { TINTA };
            let p = ui.painter();
            if n == actual {
                p.rect_filled(c, 0.0, ROJO);
            }
            if n > 0 {
                p.vline(p.round_to_pixel_center(c.left()), c.y_range(), egui::Stroke::new(1.0, TINTA));
            }
            let galera = p.layout_job(mayusculas(&format!("{}  {corto}", n + 1), media(12.0), color));
            p.galley(egui::pos2(c.left() + 10.0, c.center().y - galera.size().y / 2.0), galera, TINTA);
            ui.interact(c, ui.scope_id().with(("paso", n)), egui::Sense::hover()).on_hover_text(*largo);
        }
        let p = ui.painter();
        p.hline(regla.x_range(), p.round_to_pixel_center(regla.bottom()), egui::Stroke::new(1.0, TINTA));
    }

    /// Debajo del rótulo: los avisos y lo que anunció el switch del puerto.
    fn arriba(&mut self, ui: &mut egui::Ui) {
        if !self.avisos.is_empty() {
            ui.label(RichText::new(&self.avisos).color(AVISO));
        }
        if let Some(info) = self.puerto_switch.clone() {
            self.recuadro_puerto(ui, &info);
        }
    }

    /// La notebook enchufada en una boca de un switch: qué puerto es y cómo está configurado (lo que anuncia el switch).
    fn recuadro_puerto(&mut self, ui: &mut egui::Ui, info: &crate::analizador::InfoPuerto) {
        tarjeta().show(ui, |ui| {
            let puerto = if info.puerto.is_empty() { &info.descripcion } else { &info.puerto };
            ui.label(RichText::new(format!("Puerto {puerto} de {}", if info.switch.is_empty() { "un switch" } else { &info.switch }))
                .font(negrita(16.0)));
            let fila = |ui: &mut egui::Ui, clave: &str, valor: String| {
                if !valor.is_empty() {
                    ui.weak(clave);
                    ui.label(valor);
                    ui.end_row();
                }
            };
            let nombre_vlan = |v: u16| match info.vlans.iter().find(|(x, n)| *x == v && !n.is_empty()) {
                Some((_, n)) => format!("{v} ({n})"),
                None => v.to_string(),
            };
            egui::Grid::new("info_puerto").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                if info.descripcion != *puerto {
                    fila(ui, "Descripción:", info.descripcion.clone());
                }
                fila(ui, "VLAN sin etiqueta:", info.vlan.map(nombre_vlan).unwrap_or_default());
                fila(ui, "VLANs del puerto:", info.vlans.iter().map(|(v, n)| if n.is_empty() { v.to_string() } else { format!("{v} {n}") })
                    .collect::<Vec<_>>().join(", "));
                fila(ui, "VLAN de voz:", info.voz.map(nombre_vlan).unwrap_or_default());
                let notebook = self.enlace.trim_start_matches("Link:").trim().to_string();
                fila(ui, "Enlace:", [info.enlace.clone(), format!("la notebook: {notebook}")].into_iter().filter(|x| !x.is_empty())
                    .collect::<Vec<_>>().join(" · "));
                fila(ui, "PoE:", info.poe.clone());
                fila(ui, "Switch:", [info.ip.clone(), info.modelo.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "));
                fila(ui, "Lo anunció por:", info.protocolo.clone());
            });
            let cargado = self.taller.switches.iter().find(|s| !info.switch.is_empty() && s.nombre.eq_ignore_ascii_case(&info.switch))
                .map(|s| (s.id.clone(), s.nombre.clone(), s.cobre, s.sfp));
            let Some((id, nombre, cobre, sfp)) = cargado else {
                ui.weak("Ese switch no está cargado en «Switch» con el mismo nombre: creálo así y se puede ir directo a la boca.");
                return;
            };
            let ubicado = crate::config_switch::ubicar_anunciado(&info.puerto, &info.descripcion, &info.modelo, cobre, sfp);
            let Some((p, interfaz)) = ubicado else {
                ui.colored_label(AVISO, format!("No se pudo ubicar «{puerto}» entre las bocas de «{nombre}» ({cobre} + {sfp} SFP): puede tener \
                                                   más puertos que los cargados (corregí «Puertos» y «SFP»), o ser otro switch del stack."));
                return;
            };
            if p < 0 {
                ui.colored_label(AVISO, format!("En «{nombre}» esa boca cae en un SFP ({cobre} + {sfp} SFP cargados): si la notebook está en una \
                                                   boca de cobre, el switch real tiene más puertos. Corregí «Puertos» y «SFP» antes de guardar."));
            }
            ui.horizontal(|ui| {
                let numero = self.taller.switch(&id).map(|s| s.numero(p)).unwrap_or_default();
                if ui.button(format!("Ver la boca {numero} en «{nombre}»")).clicked() {
                    self.taller.foco = Some((id.clone(), Some(p)));
                    self.taller.ir_a = Some(id.clone());
                    if !self.ventana_switch {
                        self.pestana = Pestana::Switch;
                    }
                }
                if (info.vlan.is_some() || info.voz.is_some()) && ui.button("Guardar la VLAN en esa boca")
                    .on_hover_text("La deja en la configuración del puerto (como si se hubiera leído por consola)").clicked()
                {
                    if let Some(sw) = self.taller.switch_mut(&id) {
                        let c = sw.config.entry(p).or_default();
                        if info.vlan.is_some() {
                            c.vlan = info.vlan;
                        }
                        if info.voz.is_some() {
                            c.voz = info.voz;
                        }
                        if c.interfaz.is_empty() {
                            c.interfaz = interfaz.clone(); // el nombre con que se ubicó: con él se reubica si cambia el tamaño
                        }
                        // la descripción, salvo que sea el nombre de la interfaz (Ruckus: «GigabitEthernet1/1/5»)
                        if c.descripcion.is_empty() && info.descripcion != info.puerto && !info.descripcion.ends_with(interfaz.as_str()) {
                            c.descripcion = info.descripcion.clone();
                        }
                        if c.modo.is_empty() && info.vlans.len() > 1 {
                            c.modo = "troncal".into(); // anuncia varias VLANs: lleva etiquetadas
                        }
                        if c.etiquetadas.is_empty() && info.vlans.len() > 1 {
                            let mut v: Vec<u16> = info.vlans.iter().map(|(v, _)| *v).collect();
                            v.sort_unstable();
                            c.etiquetadas = v.iter().map(u16::to_string).collect::<Vec<_>>().join(","); // como la consola: «1,10,40»
                        }
                        for (v, n) in &info.vlans {
                            if !n.is_empty() {
                                sw.vlans.insert(*v, n.clone());
                            }
                        }
                        if sw.config_leida.is_empty() {
                            sw.config_leida = "anunciada por el switch (LLDP/CDP)".into();
                        }
                    }
                    self.taller.guardar_switch(&id);
                }
            });
        });
    }

    fn abajo(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Si no habla, buscar su IP en:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.redes).desired_width(ui.available_width() - 150.0));
            if r.lost_focus() {
                self.guardar_config();
            }
            if ui.add_enabled(self.puede_barrer && self.escucha.is_some(), egui::Button::new("Buscar IP por ARP")).clicked() {
                self.barrido();
            }
        });
        if ui.checkbox(&mut self.arp_auto, "Automático: si el equipo no dice su IP, preguntar por ARP las IPs de la base (solo con un único equipo en el cable)").changed() {
            self.guardar_config();
            if let Some(e) = &self.escucha {
                e.estado().arp_automatico = self.arp_auto;
            }
        }
        ui.horizontal(|ui| {
            ui.label("Nota (opcional):");
            ui.add(egui::TextEdit::singleline(&mut self.nota).desired_width(ui.available_width() - 200.0));
            if ui.button("Abrir base").clicked() {
                let _ = std::fs::create_dir_all(&self.c.base);
                abrir(&self.c.base.display().to_string());
            }
            if ui.button("Abrir lecturas").clicked() {
                let _ = std::fs::create_dir_all(&self.c.campo);
                abrir(&self.c.campo.display().to_string());
            }
        });
        if !self.anterior.is_empty() {
            ui.label(&self.anterior);
        }
        ui.weak(&self.estado);
        ui.add_space(4.0);
    }

    fn centro(&mut self, ui: &mut egui::Ui) {
        // mejora 2: un guardado que falló queda a la vista hasta que sale bien
        if let Some(error) = self.taller.error_guardado() {
            tarjeta().stroke(egui::Stroke::new(2.0, ERROR)).inner_margin(8).show(ui, |ui| {
                ui.colored_label(ERROR, format!("⚠ {error}. Lo que cambies no queda guardado hasta que se resuelva."));
            });
        }
        if !self.taller.ilegibles.is_empty() {
            ui.colored_label(AVISO, format!("⚠ No pude leer {} archivo(s); se dejan como están: {}", self.taller.ilegibles.len(),
                                              self.taller.ilegibles.join(" · "))).on_hover_text("Corregí o borrá el archivo y volvé a abrir el programa.");
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            for (p, texto) in [(Pestana::Switch, "Switch"), (Pestana::Rack, "Rack"), (Pestana::Juntos, "Switch y Rack"),
                               (Pestana::Detalle, "Detalle de la lectura"), (Pestana::Consola, "Consola")] {
                let elegida = self.pestana == p;
                if solapa(ui, texto, elegida).clicked() && !elegida {
                    self.pestana = p;
                    self.guardar_config();
                }
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.toggle_value(&mut self.ventana_rack, "⧉ Rack en otra ventana");
                ui.toggle_value(&mut self.ventana_switch, "⧉ Switch en otra ventana");
            });
        });
        ui.separator();
        let campo = self.c.campo.clone();
        if self.pestana == Pestana::Consola {
            if let Some(id) = consola::panel(ui, &mut self.est_consola, &mut self.taller, &campo) {
                self.taller.ir_a = Some(id);
                if !self.ventana_switch {
                    self.pestana = Pestana::Switch;
                }
            }
            return;
        }
        if self.pestana == Pestana::Detalle {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.detalle.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            });
            return;
        }
        // lo que está en otra ventana no se dibuja también acá (mismo estado y mismos ids dos veces en un cuadro)
        let ver_switch = matches!(self.pestana, Pestana::Switch | Pestana::Juntos) && !self.ventana_switch;
        let ver_rack = matches!(self.pestana, Pestana::Rack | Pestana::Juntos) && !self.ventana_rack;
        match (ver_switch, ver_rack) {
            (true, true) => {
                ui.columns(2, |columnas| {
                    switch::panel(&mut columnas[0], &mut self.est_switch, &mut self.taller, &mut self.dialogo, &campo);
                    if let Some(id) = rack::panel(&mut columnas[1], &mut self.est_rack, &mut self.taller, &mut self.dialogo, &campo) {
                        self.taller.ir_a = Some(id);
                    }
                });
            }
            (true, false) => switch::panel(ui, &mut self.est_switch, &mut self.taller, &mut self.dialogo, &campo),
            (false, true) => {
                if let Some(id) = rack::panel(ui, &mut self.est_rack, &mut self.taller, &mut self.dialogo, &campo) {
                    self.taller.ir_a = Some(id);
                    if !self.ventana_switch {
                        self.pestana = Pestana::Switch;
                        self.guardar_config();
                    }
                }
            }
            (false, false) => {
                ui.add_space(30.0);
                ui.label(RichText::new("Esta pestaña está abierta en otra ventana.").font(negrita(15.0)));
                if ui.button("Traerla de vuelta a esta ventana").clicked() {
                    self.ventana_switch = false;
                    self.ventana_rack = false;
                }
            }
        }
    }

    // ---------- diálogos ----------

    fn dialogos(&mut self, ctx: &egui::Context) {
        if self.taller.avisar_error && self.dialogo.is_none() {
            self.taller.avisar_error = false;
            self.dialogo = Some(Dialogo::Mensaje { titulo: "No se pudo guardar".into(),
                texto: format!("{}.\n\nEl aviso queda arriba, en rojo, hasta que un guardado salga bien. Revisá que la carpeta exista y que \
                                no esté abierto el archivo.", self.taller.error_guardado().unwrap_or_default()) });
        }
        // con otro diálogo abierto, el aviso espera (antes se perdía)
        if self.dialogo.is_none() && let Some(m) = self.taller.mensajes.pop() {
            self.dialogo = Some(Dialogo::Mensaje { titulo: TITULO.into(), texto: m });
        }
        let Some(mut d) = self.dialogo.take() else { return };
        let ahora_ui = ctx.input(|i| i.time);
        let mut cerrar = false;
        let marco = egui::Frame::popup(&ctx.style_of(egui::Theme::Light)).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::unique("dialogo")).frame(marco).show(ctx, |ui| {
            ui.set_max_width(520.0);
            match &mut d {
                Dialogo::Mensaje { titulo, texto } => {
                    ui.heading(titulo.as_str());
                    ui.label(texto.as_str());
                    cerrar = ui.button("Aceptar").clicked();
                }
                Dialogo::Npcap(estado) => {
                    ui.heading(TITULO);
                    if *estado == EstadoNpcap::Falta {
                        ui.label("Falta Npcap, el programa que deja escuchar la placa de red.\n\nInstalalo con las opciones que trae (no tildes \
                                  «Restrict Npcap driver's access to Administrators only») y volvé a abrir este programa.");
                        ui.horizontal(|ui| {
                            if ui.button("Abrir la página de descarga").clicked() {
                                abrir(URL_NPCAP);
                                cerrar = true;
                            }
                            cerrar |= ui.button("Ahora no").clicked();
                        });
                    } else {
                        ui.label("Npcap está instalado solo para administradores.\n\nCerrá el programa y abrilo con clic derecho → «Ejecutar como administrador».");
                        cerrar = ui.button("Aceptar").clicked();
                    }
                }
                Dialogo::Ayuda => {
                    egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| ui.label(AYUDA.replace("{BASE}", &self.c.base.display().to_string())
                        .replace("{LECTURAS}", &self.c.lecturas().display().to_string())));
                    cerrar = ui.button("Cerrar").clicked();
                }
                Dialogo::NombreSwitch { renombrar, nombre } => {
                    ui.heading(if renombrar.is_some() { "Nombre nuevo" } else { "Switch nuevo" });
                    ui.label("Nombre del switch (por ejemplo SW-PISO2-01):");
                    let r = ui.text_edit_singleline(nombre);
                    r.request_focus();
                    let ok = ui.horizontal(|ui| { let ok = ui.button("Aceptar").clicked(); cerrar = ui.button("Cancelar").clicked(); ok }).inner
                        || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ok {
                        let n = nombre.trim().to_string();
                        let mismo = renombrar.as_ref().and_then(|id| self.taller.switch(id)).is_some_and(|s| s.nombre == n);
                        if mismo || n.is_empty() {
                            cerrar = true;
                        } else if !self.taller.nombre_libre(&n, false) {
                            ui.colored_label(AVISO, format!("Ya hay un equipo «{n}» (o el nombre no sirve para un archivo)."));
                        } else {
                            match renombrar {
                                Some(id) => self.taller.renombrar_switch(id, &n),
                                None => self.est_switch.elegido = Some(self.taller.crear_switch(&n, 24, 4, SWITCH_T)),
                            }
                            cerrar = true;
                        }
                    }
                }
                Dialogo::Achicar { id, cobre, sfp, lista } => {
                    ui.heading("Quedan puertos afuera");
                    ui.label(format!("Con {cobre} puertos{} quedan afuera estos, que tienen equipo:", if *sfp > 0 { format!(" y {sfp} SFP") } else { String::new() }));
                    for l in lista.iter().take(15) { ui.label(format!("   {l}")); }
                    if lista.len() > 15 { ui.label(format!("   … y {} más", lista.len() - 15)); }
                    ui.label("No se borran: vuelven a «Sin asignar». Los cables a esos puertos se quitan.");
                    ui.horizontal(|ui| {
                        if ui.button("Achicar").clicked() {
                            self.taller.redimensionar(id, *cobre, *sfp);
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::Reemplazar { id, p, clave, texto } => {
                    ui.label(texto.as_str());
                    ui.horizontal(|ui| {
                        if ui.button("Reemplazar").clicked() {
                            let (id, p, clave) = (id.clone(), *p, clave.clone());
                            self.est_switch.asignar(&mut self.taller, &id, p, &clave, ahora_ui);
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::Puerto { id, p, titulo, campos, original, info, ocupado } => {
                    ui.heading(titulo.as_str());
                    egui::Grid::new("puerto").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        ui.label("Nombre:");
                        ui.add(egui::TextEdit::singleline(&mut campos[0]).desired_width(300.0));
                        ui.end_row();
                        ui.label("Grupo:");
                        egui::ComboBox::from_id_salt("grupo").selected_text(campos[1].clone()).width(300.0).show_ui(ui, |ui| {
                            for (g, c) in grupos() {
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(12.0), egui::Sense::hover());
                                    ui.painter().rect_filled(r, 2.0, c32(c));
                                    ui.selectable_value(&mut campos[1], g.clone(), g);
                                });
                            }
                        });
                        ui.end_row();
                        ui.label("IP:");
                        ui.add(egui::TextEdit::singleline(&mut campos[2]).desired_width(300.0));
                        ui.end_row();
                        ui.label("Nota:");
                        ui.add(egui::TextEdit::singleline(&mut campos[3]).desired_width(300.0));
                        ui.end_row();
                    });
                    ui.weak(if info.is_empty() { "Puerto libre: completá y guardá para cargarlo a mano." } else { info.as_str() });
                    let con_cable = self.taller.racks.iter().any(|r| r.cable_en(id, *p).is_some());
                    ui.horizontal(|ui| {
                        let liberar = if con_cable { "Liberar el puerto y sacar su cable" } else { "Liberar el puerto" };
                        if (*ocupado || con_cable) && ui.button(liberar).clicked() {
                            if let Some(f) = self.taller.liberar(id, *p) {
                                self.est_switch.transicion(*p, color_de_grupo(&f.grupo), Color32::from_rgb(0x11, 0x18, 0x27), ahora_ui);
                            }
                            cerrar = true;
                        }
                        ui.add_space(16.0);
                        if ui.button("Guardar").clicked() {
                            // mejora 3: solo lo que se tocó
                            let nombres = ["nombre", "grupo", "ip", "nota"];
                            let cambios: Vec<(&str, String)> = (0..4).filter(|i| campos[*i].trim() != original[*i].trim())
                                .map(|i| (nombres[i], campos[i].trim().to_string())).collect();
                            let antes = self.taller.switch(id).and_then(|s| s.puertos.get(p)).map(|f| color_de_grupo(&f.grupo));
                            if !cambios.is_empty() || !*ocupado {
                                let cambios = if *ocupado { cambios } else { (0..4).map(|i| (nombres[i], campos[i].trim().to_string())).collect() };
                                self.taller.poner(id, *p, &cambios);
                                let despues = self.taller.switch(id).and_then(|s| s.puertos.get(p)).map(|f| color_de_grupo(&f.grupo));
                                if let Some(d) = despues {
                                    self.est_switch.transicion(*p, antes.unwrap_or(Color32::from_rgb(0x11, 0x18, 0x27)), d, ahora_ui);
                                }
                            }
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::DescartarFicha { clave, texto } => {
                    ui.label(format!("¿Saco «{texto}» de «Sin asignar»?\n\nSi salió de una lectura, sigue estando en lecturas.csv."));
                    ui.horizontal(|ui| {
                        if ui.button("Sacar").clicked() {
                            self.taller.descartar_de_bandeja(clave);
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::Colores { lista, error } => {
                    ui.heading("Colores de los grupos");
                    ui.label("Cada grupo pinta su puerto en el switch, el cable en el rack y la celda en los Excel. Los grupos que sumes \
                              se eligen a mano en cada puerto (clic derecho → Grupo).");
                    let mut quitar = None;
                    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        egui::Grid::new("colores").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                            for (i, (nombre, original, color)) in lista.iter_mut().enumerate() {
                                ui.color_edit_button_srgb(color);
                                if es_de_fabrica(original) {
                                    ui.label(nombre.as_str());
                                    ui.weak("de fábrica");
                                } else {
                                    ui.add(egui::TextEdit::singleline(nombre).desired_width(260.0).hint_text("Nombre del grupo"));
                                    if ui.small_button("Quitar").clicked() {
                                        quitar = Some(i);
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    });
                    if let Some(i) = quitar {
                        let usos = if lista[i].1.is_empty() { 0 } else { self.taller.usos_de_grupo(&lista[i].1) };
                        if usos > 0 {
                            *error = format!("«{}» está en {usos} puerto(s) o ficha(s): cambiales el grupo antes de quitarlo.", lista[i].1);
                        } else {
                            lista.remove(i);
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button("+ Grupo nuevo").clicked() {
                            lista.push((String::new(), String::new(), [0x80, 0x80, 0x80]));
                        }
                        if ui.button("Colores de fábrica").on_hover_text("Los grupos de fábrica vuelven a su color; los tuyos quedan").clicked() {
                            for (_, original, color) in lista.iter_mut() {
                                if let Some((_, c)) = GRUPOS.iter().find(|(g, _)| *g == original.as_str()) {
                                    *color = rgb(*c);
                                }
                            }
                        }
                    });
                    if !error.is_empty() {
                        ui.colored_label(AVISO, error.as_str());
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Guardar").clicked() {
                            let nombres: Vec<String> = lista.iter().map(|(n, _, _)| n.trim().to_string()).collect();
                            let repetido = nombres.iter().enumerate().find(|(i, n)| nombres[..*i].contains(n)).map(|(_, n)| n.clone());
                            if nombres.iter().any(|n| n.is_empty()) {
                                *error = "Falta el nombre de un grupo.".into();
                            } else if let Some(n) = repetido {
                                *error = format!("El grupo «{n}» está dos veces.");
                            } else {
                                let v = lista.iter().zip(&nombres).map(|((_, _, c), n)| (n.clone(), u32::from_be_bytes([0, c[0], c[1], c[2]]))).collect();
                                let renombrados: Vec<(String, String)> = lista.iter().zip(&nombres)
                                    .filter(|((_, o, _), n)| !o.is_empty() && o != *n).map(|((_, o, _), n)| (o.clone(), n.clone())).collect();
                                self.taller.guardar_grupos(v, &renombrados);
                                cerrar = true;
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            cerrar = true;
                        }
                    });
                }
                Dialogo::Cablear { rack, cables } => {
                    ui.heading("Cablear solo");
                    ui.label(format!("Voy a tender {} cables en «{rack}», sin tocar los que ya están ni usar puertos con algo cargado:", cables.len()));
                    let nombre = |id: &str, p: i32| self.taller.switch(id).map_or(String::new(), |s| format!("{} {}", s.nombre, s.numero(p)));
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for c in cables.iter() {
                            ui.label(format!("{} ↔ {}", nombre(&c.0, c.1), nombre(&c.2, c.3)));
                        }
                    });
                    ui.weak("Es una propuesta para un rack nuevo: en uno que estás relevando, tendé los cables que ves. Se deshace con Ctrl+Z.");
                    ui.horizontal(|ui| {
                        if ui.button("Tenderlos").clicked() {
                            self.taller.conectar_varios(rack, cables);
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::NombreRack { renombrar, nombre, plantilla } => {
                    ui.heading(if renombrar.is_some() { "Nombre nuevo del rack" } else { "Rack nuevo" });
                    ui.label("Nombre del rack (por ejemplo Rack Administración):");
                    let r = ui.text_edit_singleline(nombre);
                    r.request_focus();
                    if renombrar.is_none() {
                        ui.add_space(4.0);
                        ui.label(rubro("Empezar con"));
                        ui.radio_value(plantilla, 0, "Vacío, de 12 unidades");
                        for (i, (que, detalle, ..)) in crate::catalogo::PLANTILLAS.iter().enumerate() {
                            ui.radio_value(plantilla, i + 1, format!("{que}: {detalle}"));
                        }
                        ui.add_space(4.0);
                    }
                    let ok = ui.horizontal(|ui| { let ok = ui.button("Aceptar").clicked(); cerrar = ui.button("Cancelar").clicked(); ok }).inner
                        || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ok {
                        let n = nombre.trim().to_string();
                        if n.is_empty() || renombrar.as_deref() == Some(n.as_str()) {
                            cerrar = true;
                        } else if !self.taller.nombre_libre(&n, true) {
                            ui.colored_label(AVISO, format!("Ya hay un rack «{n}» (o el nombre no sirve para un archivo)."));
                        } else {
                            match renombrar {
                                Some(viejo) => self.taller.renombrar_rack(viejo, &n),
                                None => match plantilla.checked_sub(1) {
                                    Some(i) => self.taller.crear_de_plantilla(&n, &crate::catalogo::PLANTILLAS[i]),
                                    None => self.taller.crear_rack(&n),
                                },
                            }
                            if self.taller.rack(&n).is_some() {
                                self.est_rack.elegido = Some(n);
                            }
                            self.guardar_config();
                            cerrar = true;
                        }
                    }
                }
                Dialogo::EliminarRack(nombre) => {
                    let (equipos, cables) = self.taller.rack(nombre).map(|r| (r.ids().count(), r.cables.len() + r.energia.len())).unwrap_or_default();
                    ui.label(format!("¿Elimino el rack «{nombre}»?\n\nSe van su armado y sus {cables} cables. Los {equipos} equipos y lo cargado \
                                      en sus puertos quedan en la pestaña «Switch».\n\nEl archivo no se borra: queda como respaldo (.borrado, con \
                                      fecha y hora) en la carpeta racks, con sus cables."));
                    ui.horizontal(|ui| {
                        if ui.button("Eliminar").clicked() {
                            if let Err(e) = self.taller.eliminar_rack(nombre) {
                                self.taller.mensajes.push(format!("No pude eliminar el rack: {e}"));
                            }
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::Equipo { tipo, editar, nombre, cobre, sfp } => {
                    self.dialogo_equipo(ui, tipo, editar, nombre, cobre, sfp, &mut cerrar);
                }
                Dialogo::ModeloPropio { modelo, error } => {
                    self.dialogo_modelo(ui, modelo, error, &mut cerrar);
                }
                Dialogo::Config { rack, id, idioma, texto } => {
                    ui.set_width(700.0);
                    let nombre = self.taller.switch(id).map(|s| s.nombre.clone()).unwrap_or_default();
                    ui.heading(format!("Configuración de {nombre}"));
                    ui.label("Es un punto de partida: revisala línea por línea y probala primero en un equipo que no esté en uso. No lleva claves ni las políticas de un \
                              firewall, y Linko no la manda a ningún lado.");
                    let mut otro = *idioma;
                    ui.horizontal(|ui| {
                        ui.label("Escrita para:");
                        let actual = plan_red::IDIOMAS.iter().find(|i| i.0 == otro).map_or("", |i| i.1);
                        egui::ComboBox::from_id_salt("idioma").width(190.0).selected_text(actual).show_ui(ui, |ui| {
                            for (i, nombre) in plan_red::IDIOMAS {
                                ui.selectable_value(&mut otro, i, nombre);
                            }
                        });
                    });
                    if otro != *idioma {
                        if let Dialogo::Config { idioma: i, texto: t, .. } = Dialogo::config(&self.taller, rack, id, otro) {
                            (*idioma, *texto) = (i, t);
                        }
                    }
                    egui::ScrollArea::both().max_height(420.0).auto_shrink([false, false]).show(ui, |ui| {
                        // para mirar y copiar: lo que se escriba acá no cambia nada
                        ui.add(egui::TextEdit::multiline(&mut texto.as_str()).code_editor().desired_width(f32::INFINITY));
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Copiar").clicked() {
                            ui.ctx().copy_text(texto.clone());
                        }
                        if ui.button("Guardar…").clicked() {
                            let planilla = *idioma == Idioma::Planilla;
                            let extension = if planilla { "csv" } else { "txt" };
                            if let Some(ruta) = rfd::FileDialog::new().add_filter(extension, &[extension]).set_directory(&self.c.campo)
                                .set_file_name(format!("{}.{extension}", archivo(&nombre).trim_end_matches(".json"))).save_file() {
                                // Excel necesita la marca del principio para leer los acentos
                                let contenido = if planilla { format!("\u{feff}{texto}") } else { texto.clone() };
                                if let Err(e) = std::fs::write(&ruta, contenido) {
                                    self.taller.mensajes.push(format!("No pude guardar la configuración: {e}"));
                                }
                            }
                        }
                        cerrar |= ui.button("Cerrar").clicked();
                    });
                }
                Dialogo::Renombrar(lista) => {
                    ui.heading("Nombres nuevos");
                    ui.label("Los puertos, los cables y todo lo cargado siguen igual: cambia solo el nombre.");
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        egui::Grid::new("renombrar").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                            for (_, viejo, nuevo) in lista.iter() {
                                ui.label(viejo.as_str());
                                ui.weak("→");
                                ui.label(egui::RichText::new(nuevo.as_str()).font(media(14.0)));
                                ui.end_row();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Renombrar").clicked() {
                            plan_red::renombrar(&mut self.taller, std::mem::take(lista));
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::Sacar { rack, id } => {
                    let sw = self.taller.switch(id).map(|s| s.nombre.clone()).unwrap_or_else(|| format!("el equipo {id}"));
                    let cables = self.taller.rack(rack).map(|r| r.cables.iter().filter(|c| c.de_equipo(id)).count() + r.energia.iter().filter(|e| e.de_equipo(id)).count()).unwrap_or(0);
                    ui.label(format!("¿Saco «{sw}» del rack?{}\n\nLo cargado en sus puertos queda guardado: lo podés volver a agregar.",
                                     if cables > 0 { format!(" Se quitan sus {cables} cables.") } else { String::new() }));
                    ui.horizontal(|ui| {
                        if ui.button("Sacar").clicked() {
                            self.taller.sacar(rack, id);
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
                Dialogo::Eliminar { rack, id } => {
                    let (sw, cargados) = self.taller.switch(id).map(|s| (s.nombre.clone(), s.puertos.len())).unwrap_or_default();
                    ui.label(format!("¿Elimino «{sw}» del todo? Tiene {cargados} puertos cargados.\n\nEl archivo no se borra: queda como respaldo \
                                      (.borrado, con fecha y hora) en la carpeta switches, por si hace falta recuperarlo."));
                    ui.horizontal(|ui| {
                        if ui.button("Eliminar").clicked() {
                            self.taller.sacar(rack, id);
                            if let Err(e) = self.taller.eliminar_switch(id) {
                                self.taller.mensajes.push(format!("No pude eliminar: {e}"));
                            }
                            cerrar = true;
                        }
                        cerrar |= ui.button("Cancelar").clicked();
                    });
                }
            }
        });
        if !(cerrar || modal.should_close()) {
            self.dialogo = Some(d);
        } else if self.siguiente.is_none() {
            self.dialogo_en = None; // si viene otro diálogo atrás, sale en la misma ventana
        }
    }

    /// Agregar un switch o una patchera (nuevo, o uno que ya existe y no está en ningún rack), o cambiarle el nombre y
    /// la cantidad de puertos al que se está editando.
    #[allow(clippy::too_many_arguments)]
    fn dialogo_equipo(&mut self, ui: &mut egui::Ui, tipo: &str, editar: &Option<String>, nombre: &mut String, cobre: &mut u32, sfp: &mut u32,
                      cerrar: &mut bool) {
        let patchera = tipo == PATCHERA;
        let que = if patchera { "patchera" } else { "switch" };
        let sin_bocas = editar.is_some() && *cobre + *sfp == 0; // una tapa, una bandeja: solo el nombre
        ui.heading(if editar.is_some() { nombre.clone() } else { format!("Agregar {que}") });
        let sueltos: Vec<String> = self.taller.switches.iter()
            .filter(|s| s.tipo == tipo && self.taller.en_que_rack(&s.id).is_none()).map(|s| s.nombre.clone()).collect();
        egui::Grid::new("equipo").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Nombre:");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(nombre).desired_width(220.0));
                if editar.is_none() && !sueltos.is_empty() {
                    egui::ComboBox::from_id_salt("sueltos").selected_text("de la lista…").width(140.0).show_ui(ui, |ui| {
                        for s in &sueltos {
                            if ui.selectable_label(false, s).clicked() {
                                *nombre = s.clone();
                                if let Some(existente) = self.taller.por_nombre(s) {
                                    *cobre = existente.cobre;
                                    *sfp = existente.sfp;
                                }
                            }
                        }
                    });
                }
            });
            ui.end_row();
            if sin_bocas {
                return;
            }
            ui.label(if patchera { "Tomas:" } else { "Puertos:" });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(cobre).range(if *sfp > 0 && !patchera { 0 } else { 1 }..=if patchera { MAX_TOMAS } else { MAX_COBRE }));
                if !patchera {
                    ui.label("SFP:");
                    ui.add(egui::DragValue::new(sfp).range(0..=MAX_SFP));
                }
            });
            ui.end_row();
        });
        if editar.is_none() && !sueltos.is_empty() {
            ui.weak(format!("En la lista: los que ya existen y no están en ningún rack. Un nombre nuevo crea el {que}."));
        }
        let Some(rack) = self.est_rack.elegido.clone() else { *cerrar = true; return };
        let mut error = None;
        ui.horizontal(|ui| {
            if ui.button(if editar.is_some() { "Guardar" } else { "Agregar" }).clicked() {
                let texto = nombre.trim().to_string();
                let (c, s) = (*cobre, if patchera { 0 } else { *sfp });
                if texto.is_empty() {
                    return;
                }
                match editar {
                    Some(id) => {
                        let actual = self.taller.switch(id).cloned();
                        if let Some(sw) = actual {
                            if texto != sw.nombre {
                                if !self.taller.nombre_libre(&texto, false) {
                                    error = Some(format!("Ya hay un equipo «{texto}»."));
                                    return;
                                }
                                self.taller.renombrar_switch(id, &texto);
                            }
                            if (c, s) != (sw.cobre, sw.sfp) {
                                let sobran = self.taller.switch(id).map(|x| x.sobran(c, s)).unwrap_or_default();
                                if sobran.is_empty() {
                                    self.taller.redimensionar(id, c, s);
                                } else {
                                    let sw = self.taller.switch(id).unwrap();
                                    let lista = sobran.iter().map(|p| format!("{}: {}", sw.numero(*p), etiqueta(&sw.puertos[p]))).collect();
                                    self.taller.mensajes.clear();
                                    self.dialogo_siguiente(Dialogo::Achicar { id: id.clone(), cobre: c, sfp: s, lista });
                                }
                            }
                            self.est_rack.marcar_equipo(id);
                        }
                        *cerrar = true;
                    }
                    None => {
                        if self.taller.rack(&rack).and_then(|r| r.libre(1, false)).is_none() {
                            error = Some("El rack está lleno: agrandalo con «Unidades».".into());
                            return;
                        }
                        let id = match self.taller.por_nombre(&texto).cloned() {
                            Some(sw) if sw.tipo != tipo || self.taller.en_que_rack(&sw.id).is_some() => {
                                error = Some(format!("«{texto}» ya está en un rack, o es de otro tipo."));
                                return;
                            }
                            Some(sw) => {
                                if (c, s) != (sw.cobre, sw.sfp) && sw.sobran(c, s).is_empty() {
                                    self.taller.redimensionar(&sw.id, c, s);
                                }
                                sw.id
                            }
                            None if !self.taller.nombre_libre(&texto, false) => {
                                error = Some(format!("El nombre «{texto}» no sirve para un archivo, o se parece a otro."));
                                return;
                            }
                            None => self.taller.crear_switch(&texto, c, s, tipo),
                        };
                        self.taller.agregar(&rack, &id);
                        self.est_rack.marcar_equipo(&id);
                        *cerrar = true;
                    }
                }
            }
            *cerrar |= ui.button("Cancelar").clicked();
        });
        if let Some(e) = error {
            self.taller.mensajes.push(e);
        }
    }

    /// Cargar un modelo que no está en el catálogo. Queda en la carpeta de datos, para todos los racks.
    fn dialogo_modelo(&mut self, ui: &mut egui::Ui, m: &mut crate::catalogo::Propio, error: &mut String, cerrar: &mut bool) {
        ui.heading("Modelo propio");
        ui.label("Los datos están en la hoja del equipo. Queda guardado en el catálogo, para todos los racks.");
        let con_bocas = ![ORGANIZADOR, BANDEJA, CIEGA, PDU, UPS_T].contains(&m.tipo.as_str());
        egui::Grid::new("modelo_propio").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            for (que, valor) in [("Marca:", &mut m.marca), ("Modelo:", &mut m.nombre)] {
                ui.label(que);
                ui.add(egui::TextEdit::singleline(valor).desired_width(260.0));
                ui.end_row();
            }
            ui.label("Tipo:");
            let actual = crate::catalogo::TIPOS.iter().find(|t| t.0 == m.tipo).map_or("", |t| t.1);
            egui::ComboBox::from_id_salt("tipo_propio").width(200.0).selected_text(actual).show_ui(ui, |ui| {
                for (tipo, nombre, _) in crate::catalogo::TIPOS {
                    ui.selectable_value(&mut m.tipo, tipo.to_string(), nombre);
                }
            });
            ui.end_row();
            ui.label("Alto:");
            ui.horizontal(|ui| {
                let minimo = if m.tipo == PDU { 0 } else { 1 };
                m.u = m.u.max(minimo);
                ui.add(egui::DragValue::new(&mut m.u).range(minimo..=crate::catalogo::MAX_ALTO).suffix(" U"));
                if m.tipo == PDU { ui.weak("0: vertical, al costado"); }
            });
            ui.end_row();
            if con_bocas {
                ui.label("Bocas:");
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut m.cobre).range(0..=if m.tipo == PATCHERA { MAX_TOMAS } else { MAX_COBRE }));
                    if m.tipo != PATCHERA {
                        ui.label("SFP:");
                        ui.add(egui::DragValue::new(&mut m.sfp).range(0..=MAX_SFP));
                    }
                });
                ui.end_row();
            }
            ui.label(if m.u == 0 { "Largo:" } else { "Fondo:" });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut m.fondo).range(10..=2200).suffix(" mm"));
                ui.label("Peso:");
                ui.add(egui::DragValue::new(&mut m.peso).range(0.0..=400.0).speed(0.1).max_decimals(1).suffix(" kg"));
            });
            ui.end_row();
            ui.label("Consumo:");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut m.watts).range(0..=30000).suffix(" W"));
                ui.label(if m.tipo == UPS_T || m.tipo == PDU { "Entrega:" } else { "PoE:" });
                ui.add(egui::DragValue::new(&mut m.entrega).range(0..=100000).suffix(" W"));
            });
            ui.end_row();
            ui.label("Fuentes:");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut m.fuentes).range(0..=8));
                if m.tipo == UPS_T || m.tipo == PDU {
                    ui.label("Tomas:");
                    ui.add(egui::DragValue::new(&mut m.tomas).range(0..=54));
                }
            });
            ui.end_row();
        });
        if !error.is_empty() {
            ui.colored_label(AVISO, error.as_str());
        }
        ui.horizontal(|ui| {
            if ui.button("Guardar").clicked() {
                let mut listo = m.clone();
                if !con_bocas { (listo.cobre, listo.sfp) = (0, 0); }
                if listo.tipo == PATCHERA { listo.sfp = 0; }
                match crate::catalogo::agregar_propio(&self.c.campo, listo) {
                    Ok(_) => *cerrar = true,
                    Err(e) => *error = e,
                }
            }
            *cerrar |= ui.button("Cancelar").clicked();
        });
    }

    fn dialogo_siguiente(&mut self, d: Dialogo) {
        // se abre después de cerrar el actual
        self.siguiente = Some(d);
    }
}

impl eframe::App for Ventana {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(d) = self.siguiente.take() {
            if self.dialogo.is_none() { self.dialogo = Some(d); } else { self.siguiente = Some(d); }
        }
        self.revisar_enlace();
        if self.escucha.is_some() && ahora() - self.ultimo_tic >= 0.5 {
            self.ultimo_tic = ahora();
            self.tic();
        }
        if let Some(m) = self.barrido.lock().unwrap().take() {
            self.estado = m;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            let completa = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!completa));
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.terminar();
            self.guardar_config();
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.dialogo.is_some() && self.dialogo_en.is_some_and(|v| v != egui::ViewportId::ROOT) {
            ui.disable();
        }
        egui::Panel::top("rotulo").frame(egui::Frame::new().fill(PAPEL)).show_separator_line(false).show(ui, |ui| self.rotulo(ui));
        if !self.avisos.is_empty() || self.puerto_switch.is_some() {
            egui::Panel::top("arriba").show_separator_line(false).show(ui, |ui| {
                ui.add_space(6.0);
                self.arriba(ui);
                ui.add_space(2.0);
            });
        }
        egui::Panel::bottom("abajo").frame(egui::Frame::new().fill(PAPEL_OSCURO).inner_margin(egui::Margin::symmetric(8, 2)))
            .show(ui, |ui| self.abajo(ui));
        egui::CentralPanel::default_margins().show(ui, |ui| self.centro(ui));
        let campo = self.c.campo.clone();
        let mut mostrado = false;
        // «Switch» y «Rack» en su propia ventana: comparten todo con la principal (se ven los mismos cambios al instante)
        for (abierta, id, titulo) in [(self.ventana_switch, "ventana_switch", "Switch"), (self.ventana_rack, "ventana_rack", "Rack")] {
            if !abierta {
                continue;
            }
            let vid = egui::ViewportId::from_hash_of(id);
            let ventana = egui::ViewportBuilder::default().with_title(format!("{titulo} · {TITULO}")).with_inner_size([1200.0, 700.0])
                .with_icon(icono());
            ctx.show_viewport_immediate(vid, ventana, |ui, _| {
                let habia = self.dialogo.is_some();
                egui::CentralPanel::default_margins().show(ui, |ui| {
                    if self.dialogo.is_some() && self.dialogo_en != Some(vid) {
                        ui.disable(); // hay un diálogo abierto en otra ventana: que no se pise
                    }
                    if titulo == "Switch" {
                        switch::panel(ui, &mut self.est_switch, &mut self.taller, &mut self.dialogo, &campo);
                    } else if let Some(id) = rack::panel(ui, &mut self.est_rack, &mut self.taller, &mut self.dialogo, &campo) {
                        self.taller.ir_a = Some(id);
                        if !self.ventana_switch {
                            self.pestana = Pestana::Switch;
                        }
                    }
                });
                if !habia && self.dialogo.is_some() {
                    self.dialogo_en = Some(vid); // lo pidió esta ventana
                }
                if self.dialogo_en == Some(vid) {
                    mostrado = true;
                    let c = ui.ctx().clone();
                    self.dialogos(&c);
                }
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    if titulo == "Switch" { self.ventana_switch = false; } else { self.ventana_rack = false; }
                }
            });
        }
        if !mostrado {
            // la principal, o la ventana que lo pidió ya se cerró
            self.dialogo_en = self.dialogo.as_ref().map(|_| egui::ViewportId::ROOT);
            self.dialogos(&ctx);
        }
    }
}

const AYUDA: &str = "Cómo se usa
1. Conectá el inyector PoE a la corriente y su puerto de datos (LAN / Data In) a la notebook.
2. Elegí la placa de red (↻ si recién enchufaste un adaptador USB) y apretá «Escuchar».
3. Conectá el cable a identificar en la salida PoE del inyector (PoE / Data+Power Out). Si el equipo tiene fuente propia, conectalo directo a la notebook.
4. Esperá: una cámara o un AP tarda hasta 2 o 3 minutos en arrancar y presentarse.
5. Desconectá el cable: la lectura se guarda sola y queda esperando el siguiente.

Switch
Creá el switch con «Nuevo…» y poné cuántos puertos y cuántos SFP tiene. Cada equipo identificado aparece arriba como una ficha con el color de su grupo: clic en un puerto y queda guardado ahí. Si sacás el cable sin elegir puerto, la ficha queda en «Sin asignar» (con la rueda del mouse se corren). Clic en un puerto sin ficha marcada (o clic derecho): corregirlo, liberarlo o cargarlo a mano. «Exportar a Excel» arma el frente con los mismos colores.

Rack
Creá el rack con «Nuevo…» (vacío o de una plantilla) y sumale equipos del «Catálogo», o genéricos con «+ Switch» y «+ Patchera». Clic en una unidad vacía: el próximo equipo va ahí. En «3D», arrastrar gira el rack, el botón derecho lo corre y la rueda acerca; «Sala» muestra todos los racks. En «2D», arrastrá un equipo para cambiarlo de unidad (en las dos, con ↑ y ↓). Clic en un puerto y después en el de la otra punta: queda tendido el cable (entre dos switches es un uplink y los dos puertos quedan cargados en rojo). Clic en un cable y Supr: lo quita. Doble clic en un equipo: lo abre en «Switch». Clic derecho: nombre y puertos, sacarlo del rack o eliminarlo. «Ficha»: el equipo marcado, los controles (UPS, fondo, peso, uplinks), el largo de cada cable y los materiales; las medidas del catálogo son aproximadas. «Cablear solo…» propone los cables que faltan. Ctrl+Z deshace. «Exportar a Excel»: el rack unidad por unidad, los cables, los puertos, los largos, los materiales y los controles. «Informe PDF»: lo mismo para imprimir, con el rack dibujado y los pasos.

Diseñar el rack (las solapas de «Ficha»)
• Montar: «Adelante» o «Atrás», arriba del catálogo. Las PDU verticales van solas al costado. «Modelo propio…» suma uno que falte.
• Energía: «Enchufar solo» reparte las fuentes entre las PDU y las UPS; los de dos fuentes, en dos alimentaciones. Muestra la carga de cada una, sola y repartida, y el calor.
• Red: las VLAN, las IP de gestión, los nombres y una configuración para cada equipo. Es un punto de partida: revisala antes de cargarla. No lleva claves y no se manda a ningún lado.
• Materiales: el precio lo ponés vos. Optimizar: busca un orden con menos cable; no mueve nada hasta «Aplicar». Instalar: el armado paso a paso, para ir tildando.

Qué significa
• «Del otro lado hay un switch»: es un uplink. El programa no transmite nada.
• «Todavía sin IP» después de 3 minutos: equipo con IP fija que no habla y que no está en la base → «Buscar IP por ARP» con sus redes.
• «Pide IP por DHCP (sin respuesta: usa la de fábrica …)»: un UniFi o similar sin servidor DHCP en la notebook; su IP real la da el DHCP de la red.
• «Link: se cortó»: el equipo reinició su puerto (pasa al arrancar). Si vuelve enseguida, sigue la misma lectura.
• Link a 10 Mbps sin datos: PC apagada (Wake-on-LAN).
• «Cámara sin nombre · DVR … · canal …»: está en el listado sin nombre; buscala en ese grabador.

Qué transmite
Solo con un único equipo en el cable, link firme y 3 s de escucha:
• SADP (UDP 37020) a las cámaras Hikvision, cada 10 s hasta que contesten (máximo 18).
• ARP automático (se apaga con su casilla): si el equipo no dijo su IP y está callado hace 5 s, una pregunta «¿quién tiene esta IP?» por cada IP de la base y de fábrica, con IP de origen 0.0.0.0. Para en cuanto el equipo contesta o empieza a hablar solo; si nadie contesta, repite cada 30 s, hasta 6 veces.
• El barrido ARP del botón, a pedido.

Base de nombres
{BASE}
Para sumar relojes o APs, copiá ahí un CSV o Excel con columnas de IP y de nombre. Que el archivo se llame «relojes…» o «aps…».

Lecturas
{LECTURAS} (se abre con Excel) y una captura .pcapng por cable (se abre con Wireshark).

Recomendado: dejar sin IP la placa del cable, para que Windows no mande nada por ahí. PowerShell como administrador:
Disable-NetAdapterBinding -Name \"Ethernet 2\" -ComponentID ms_tcpip, ms_tcpip6
(Para volver: Enable-NetAdapterBinding con lo mismo.)";

/// El ícono: el logo de Linko (`logo.svg`, pasado a `logo.png` de 256 px): la ficha RJ45 con la luz de enlace encendida.
fn icono() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../logo.png")).unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn el_logo_se_lee() {
        let i = super::icono();
        assert_eq!((i.width, i.height, i.rgba.len()), (256, 256, 256 * 256 * 4), "logo.png no se pudo leer");
    }
}

pub fn ejecutar() -> eframe::Result {
    let mut ventana = egui::ViewportBuilder::default().with_title(format!("{TITULO} {}", crate::VERSION))
        .with_inner_size([980.0, 800.0]).with_min_inner_size([700.0, 560.0]).with_icon(icono());
    // mejora 13: que entre en el área libre de la pantalla (una notebook de 1366 × 768), centrada. Se pregunta antes de
    // abrir la ventana: todavía sin escala de pantalla propia, Windows da el área en las mismas unidades que egui.
    if let Some((x, y, ancho_libre, alto_libre)) = red::area_de_trabajo() {
        let (ancho, alto) = (980f32.min(ancho_libre - 20.0), 800f32.min(alto_libre - 50.0));
        ventana = ventana.with_inner_size([ancho, alto])
            .with_position([x + (ancho_libre - ancho) / 2.0, y + ((alto_libre - alto - 32.0) / 2.0).max(0.0)]);
    }
    let opciones = eframe::NativeOptions { viewport: ventana.with_maximized(true), ..Default::default() };
    eframe::run_native(TITULO, opciones, Box::new(|cc| Ok(Box::new(Ventana::new(cc)))))
}
