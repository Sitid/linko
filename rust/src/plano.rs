//! El rack en milímetros: dónde está cada boca, por dónde va cada cable y cuánto mide, y lo que sale de ahí: los controles
//! (consumo, peso, profundidad…), los materiales y los cables que se pueden tender solos. No dibuja nada: lo usan la
//! vista 3D, los paneles y el Excel, así los tres dicen lo mismo.
//!
//! Ejes: x hacia la derecha mirando de frente (0, el centro), y hacia arriba (0, la base de la última unidad) y z hacia
//! quien mira (0, el plano de los parantes de adelante; el fondo del rack es negativo).

use crate::modelo::*;
use crate::ui::dibujo;
use egui::{Pos2, Rect, Vec2};
use std::collections::{BTreeMap, HashMap, HashSet};

pub type P3 = [f32; 3];
/// Un punto donde se enchufa algo y para dónde sale el cable: 1 hacia adelante, -1 hacia atrás.
pub type Punta = (P3, f32);

/// Una unidad de rack (1,75") y el ancho del frente (19") y del cuerpo de un equipo.
pub const U: f32 = 44.45;
pub const ANCHO_FRENTE: f32 = 482.6;
pub const ANCHO_CUERPO: f32 = 440.0;
/// Lo que sobresale la chapa del frente.
pub const CHAPA: f32 = 4.0;
/// El canal de los cables, entre los equipos y el costado del gabinete.
pub const CANAL: f32 = 257.0;
/// Lo que sobresale el gabinete adelante de los parantes.
pub const ADELANTE: f32 = 60.0;
/// Lo que se separa un cable de la boca antes de doblar.
const SALIDA: f32 = 45.0;
/// Los largos que se consiguen armados, en metros.
const LARGOS: [f32; 9] = [0.3, 0.5, 1.0, 1.5, 2.0, 3.0, 5.0, 7.0, 10.0];
const LARGOS_CORRIENTE: [f32; 6] = [0.5, 1.0, 1.5, 2.0, 3.0, 5.0];

/// Profundidad del equipo: la del catálogo o, si es genérico, una común.
pub fn fondo(sw: &Switch) -> f32 {
    sw.del_catalogo().map_or(if sw.es_patchera() { 110.0 } else { 300.0 }, |m| m.fondo as f32)
}

/// La altura del borde de arriba de una unidad (la 1 es la de arriba del rack).
pub fn techo(rack: &Rack, u: u32) -> f32 {
    (rack.unidades as f32 - u as f32 + 1.0) * U
}

/// Dónde están los parantes de atrás.
pub fn riel_atras(rack: &Rack) -> f32 {
    -(rack.fondo as f32 - 160.0).clamp(150.0, 760.0)
}

/// Un punto del dibujo de una cara del equipo (el frente, o la de atrás vista desde atrás), en el rack.
fn en_el_rack(rack: &Rack, sw: &Switch, trasera: bool, c: Pos2) -> Option<Punta> {
    let y = techo(rack, *rack.equipos.get(&sw.id)?) - c.y;
    let (p, s) = if trasera { ([ANCHO_CUERPO / 2.0 - c.x, y, -fondo(sw)], -1.0) } else { ([c.x - ANCHO_FRENTE / 2.0, y, CHAPA], 1.0) };
    // el que va en los parantes de atrás está dado vuelta
    Some(if rack.atras.contains(&sw.id) { ([-p[0], y, riel_atras(rack) - p[2]], -s) } else { (p, s) })
}

fn cara(rack: &Rack, sw: &Switch, trasera: bool) -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(if trasera { ANCHO_CUERPO } else { ANCHO_FRENTE }, rack.alto(&sw.id) as f32 * U))
}

/// Dónde está la boca de un puerto, si el equipo está en el rack y tiene ese puerto.
pub fn boca(rack: &Rack, sw: &Switch, p: i32) -> Option<Punta> {
    let atras = sw.bocas_atras();
    let c = dibujo::cajas(sw, cara(rack, sw, atras)).into_iter().find(|(q, _)| *q == p)?.1.center();
    en_el_rack(rack, sw, atras, c)
}

/// La caja de una PDU vertical: contra el fondo del gabinete, al costado, a media altura.
pub fn caja_vertical(rack: &Rack, sw: &Switch) -> Option<(P3, P3)> {
    let lado = *rack.verticales.get(&sw.id)? as f32;
    let alto = rack.unidades as f32 * U;
    let largo = fondo(sw).min(alto);
    let (z, y) = (ADELANTE - rack.fondo as f32 + 50.0, (alto - largo) / 2.0); // con lugar atrás para las fichas
    let (a, b) = (lado * 240.0, lado * 292.0);
    Some(([a.min(b), y, z], [a.max(b), y + largo, z + 40.0]))
}

/// Dónde está una toma de una PDU o una UPS, contando desde 1.
pub fn toma(rack: &Rack, sw: &Switch, n: u32) -> Option<Punta> {
    let i = n.checked_sub(1)? as usize;
    if let Some((min, max)) = caja_vertical(rack, sw) {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(max[0] - min[0], max[1] - min[1]));
        let c = dibujo::tomas(sw, r).get(i)?.center();
        return Some(([max[0] - c.x, max[1] - c.y, min[2]], -1.0)); // sus tomas miran hacia atrás
    }
    let trasera = sw.tipo == UPS_T;
    en_el_rack(rack, sw, trasera, dibujo::tomas(sw, cara(rack, sw, trasera)).get(i)?.center())
}

/// Dónde entra la corriente de esa fuente, contando desde 1.
pub fn entrada(rack: &Rack, sw: &Switch, fuente: u32) -> Option<Punta> {
    if let Some((min, max)) = caja_vertical(rack, sw) {
        return Some(([(min[0] + max[0]) / 2.0, min[1] + 15.0, min[2]], -1.0));
    }
    en_el_rack(rack, sw, true, dibujo::enchufes(sw, cara(rack, sw, true)).get(fuente.checked_sub(1)? as usize)?.center())
}

/// Por dónde va el cable: entre bocas cercanas de la misma cara cuelga derecho; si no, por el canal del costado.
pub fn ruta((a, sa): Punta, (b, sb): Punta) -> Vec<P3> {
    if sa == sb && (a[1] - b[1]).abs() < 3.2 * U && (a[2] - b[2]).abs() < 500.0 {
        let baja = 12.0 + (a[0] - b[0]).abs() * 0.12;
        let z = if sa > 0.0 { a[2].max(b[2]) } else { a[2].min(b[2]) } + sa * SALIDA * 1.3;
        let (c, d) = ([a[0], a[1] - baja, z], [b[0], b[1] - baja, z]);
        return (0..=14).map(|i| {
            let t = i as f32 / 14.0;
            let r = 1.0 - t;
            std::array::from_fn(|k| a[k] * r * r * r + 3.0 * c[k] * r * r * t + 3.0 * d[k] * r * t * t + b[k] * t * t * t)
        }).collect();
    }
    // por atrás se sube al lado de los equipos, sin taparle las tomas a una PDU vertical
    let (al_costado, atras) = ([a[0], b[0]].into_iter().find(|x| x.abs() > 235.0), sa < 0.0 && sb < 0.0);
    let x = if al_costado.is_some() || atras { 230.0 } else { CANAL } * al_costado.unwrap_or(if a[0] + b[0] >= 0.0 { 1.0 } else { -1.0 }).signum();
    let (za, zb) = (a[2] + sa * SALIDA, b[2] + sb * SALIDA);
    // las dos atrás: el tramo de costado va por detrás del equipo más profundo
    let (za, zb) = if atras { (za.min(zb), za.min(zb)) } else { (za, zb) };
    let mut r = vec![a, [a[0], a[1], za], [x, a[1], za], [x, b[1], za]];
    if za != zb {
        r.push([x, b[1], zb]);
    }
    r.extend([[b[0], b[1], zb], b]);
    r
}

/// Lo que mide un recorrido, en mm.
pub fn largo(ruta: &[P3]) -> f32 {
    ruta.windows(2).map(|t| (0..3).map(|k| (t[1][k] - t[0][k]).powi(2)).sum::<f32>().sqrt()).sum()
}

/// El largo armado que alcanza: 10 % de sobra y 5 cm por las curvas de las fichas.
fn pedir(mm: f32, largos: &[f32]) -> Option<f32> {
    largos.iter().copied().find(|l| *l >= (mm * 1.1 + 50.0) / 1000.0).filter(|_| mm > 0.0)
}

pub struct CableMedido {
    /// «C001», para la etiqueta de las dos puntas
    pub etiqueta: String,
    pub puntas: [String; 2],
    /// lo que recorre, en mm
    pub mm: f32,
    /// el largo armado que hay que pedir, en metros; None: es más largo que los que se consiguen
    pub pedir: Option<f32>,
    pub fibra: bool,
    /// el cable con que ya viene una PDU: no hay que pedirlo
    pub propio: bool,
}

/// Los cables del rack con su recorrido. Con un equipo que no se pudo leer no hay cómo medirlo: queda en 0.
/// shortcut: la etiqueta es el lugar en la lista, así que al sacar un cable se corren las que siguen; guardarla en el
/// cable cuando se impriman etiquetas de a tandas.
pub fn cables(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Vec<CableMedido> {
    rack.cables.iter().enumerate().map(|(i, c)| {
        let punta = |id: &str, p: i32| por_id.get(id).map_or("(no se pudo leer)".to_string(), |s| format!("{} {}", s.nombre, s.numero(p)));
        let lugar = |id: &str, p: i32| por_id.get(id).and_then(|s| boca(rack, s, p));
        let mm = lugar(&c.0, c.1).zip(lugar(&c.2, c.3)).map_or(0.0, |(a, b)| largo(&ruta(a, b)));
        CableMedido { etiqueta: format!("C{:03}", i + 1), puntas: [punta(&c.0, c.1), punta(&c.2, c.3)], mm, pedir: pedir(mm, &LARGOS),
                      fibra: c.1 < 0 || c.3 < 0, propio: false }
    }).collect()
}

/// Los cables de corriente, con su recorrido.
pub fn cables_corriente(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Vec<CableMedido> {
    rack.energia.iter().enumerate().map(|(i, e)| {
        let nombre = |id: &str| por_id.get(id).map_or("(no se pudo leer)".to_string(), |s| s.nombre.clone());
        let propio = por_id.get(&e.0).is_some_and(|s| s.tipo == PDU);
        let mm = por_id.get(&e.0).and_then(|s| entrada(rack, s, e.1)).zip(por_id.get(&e.2).and_then(|s| toma(rack, s, e.3)))
            .map_or(0.0, |(a, b)| largo(&ruta(a, b)));
        CableMedido { etiqueta: format!("E{:03}", i + 1), puntas: [format!("{} fuente {}", nombre(&e.0), e.1), format!("{} toma {}", nombre(&e.2), e.3)],
                      mm, pedir: pedir(mm, &LARGOS_CORRIENTE).filter(|_| !propio), fibra: false, propio }
    }).collect()
}

/// «0,5 m»
pub fn metros(m: f32) -> String {
    format!("{m} m").replace('.', ",")
}

/// Lo que suma el rack con lo que se sabe de cada equipo.
#[derive(Default, Debug, PartialEq)]
pub struct Totales {
    pub usadas: u32,
    pub watts: u32,
    pub poe: u32,
    pub ups: u32,
    pub peso: f32,
    /// equipos sin modelo del catálogo: no suman consumo ni peso
    pub sin_modelo: usize,
}

pub fn totales(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Totales {
    let mut t = Totales { usadas: (1..=rack.unidades).filter(|u| rack.en_cara(*u, false).or(rack.en_cara(*u, true)).is_some()).count() as u32, ..Default::default() };
    for id in rack.ids() {
        match por_id.get(id).and_then(|s| s.del_catalogo()) {
            Some(m) => {
                t.watts += m.watts;
                t.peso += m.peso;
                match m.tipo { UPS_T => t.ups += m.entrega, PDU => {}, _ => t.poe += m.entrega }
            }
            None => t.sin_modelo += 1,
        }
    }
    t
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Nivel {
    Error,
    Aviso,
    Dato,
}

/// Algo para revisar: qué tan grave, el texto y el equipo del que habla.
pub type Control = (Nivel, String, Option<String>);

/// Revisa el armado: primero lo que hay que corregir.
pub fn controles(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Vec<Control> {
    let mut v: Vec<Control> = Vec::new();
    let t = totales(rack, por_id);
    let mut en_orden: Vec<(u32, &Switch)> = rack.equipos.iter().filter_map(|(id, u)| por_id.get(id).map(|s| (*u, *s))).collect();
    en_orden.sort_by_key(|(u, _)| *u);
    let maximo = t.watts + t.poe;
    if t.ups > 0 && maximo > 0 {
        let carga = |w: u32| w * 100 / t.ups;
        let texto = format!("La UPS queda al {} % sin PoE y al {} % con todo el PoE entregado ({} W de {} W)", carga(t.watts), carga(maximo), maximo, t.ups);
        v.push((if carga(t.watts) > 100 { Nivel::Error } else if carga(maximo) > 80 { Nivel::Aviso } else { Nivel::Dato }, texto, None));
    } else if t.watts > 0 {
        v.push((Nivel::Aviso, "No hay UPS: con un corte de luz se cae todo el rack".into(), None));
    }
    for (u, s) in &en_orden {
        let id = Some(s.id.clone());
        // atrás hacen falta unos 10 cm para las fichas y el aire
        if fondo(s) + 100.0 > rack.fondo as f32 {
            v.push((Nivel::Error, format!("{} mide {} mm de fondo y el gabinete {} mm: no queda lugar para los cables", s.nombre, fondo(s), rack.fondo), id.clone()));
        }
        let peso = s.del_catalogo().map_or(0.0, |m| m.peso);
        if peso >= 18.0 && (*u as f32) < rack.unidades as f32 / 2.0 {
            v.push((Nivel::Aviso, format!("{} pesa unos {peso} kg y está en la mitad de arriba: conviene abajo", s.nombre), id.clone()));
        }
        let solo = |otro: &dyn Fn(&Switch) -> bool| !rack.cables.iter().any(|c| c.de_equipo(&s.id)
            && [&c.0, &c.2].into_iter().any(|o| *o != s.id && por_id.get(o).is_some_and(|o| otro(o))));
        if s.tipo == SWITCH_T && en_orden.iter().filter(|(_, o)| o.es_red()).count() > 1 && solo(&|o| o.es_red()) {
            v.push((Nivel::Aviso, format!("{} no tiene uplink a otro equipo de red de este rack", s.nombre), id.clone()));
        }
        if [SERVIDOR_T, ALMACENAMIENTO, GRABADOR].contains(&s.tipo.as_str()) && solo(&|_| true) {
            v.push((Nivel::Aviso, format!("{} no tiene ningún cable de red", s.nombre), id));
        }
    }
    for (c, m) in rack.cables.iter().zip(cables(rack, por_id)) {
        if (c.1 < 0) != (c.3 < 0) {
            v.push((Nivel::Aviso, format!("{} va de un SFP a una boca de cobre ({} ↔ {}): hace falta un módulo RJ45", m.etiqueta, m.puntas[0], m.puntas[1]), None));
        }
    }
    v.extend(crate::energia::controles(rack, por_id));
    // uno adelante y otro atrás en la misma unidad: entre los dos tiene que quedar aire
    let entre = -riel_atras(rack);
    for (u, a) in en_orden.iter().filter(|(_, s)| !rack.atras.contains(&s.id)) {
        for (x, b) in en_orden.iter().filter(|(_, s)| rack.atras.contains(&s.id)) {
            if *u < x + rack.alto(&b.id) && *x < u + rack.alto(&a.id) && fondo(a) + fondo(b) + 50.0 > entre {
                v.push((Nivel::Error, format!("{} (adelante) y {} (atrás) no entran espalda con espalda: suman {} mm y hay {entre} mm", a.nombre, b.nombre, fondo(a) + fondo(b)), Some(b.id.clone())));
            }
        }
    }
    let ilegibles = rack.ids().count() - rack.ids().filter(|id| por_id.contains_key(*id)).count();
    if ilegibles > 0 {
        v.push((Nivel::Aviso, format!("{ilegibles} equipo(s) no se pudieron leer: no entran en estos controles"), None));
    }
    let libres = rack.unidades.saturating_sub(t.usadas);
    v.push((if libres == 0 { Nivel::Aviso } else { Nivel::Dato }, format!("{libres} de {} unidades libres", rack.unidades), None));
    if t.peso > 0.0 {
        v.push((Nivel::Dato, format!("Los equipos pesan unos {:.0} kg", t.peso), None));
    }
    if t.sin_modelo > ilegibles {
        v.push((Nivel::Dato, format!("{} equipo(s) sin modelo: no suman consumo ni peso (se elige en «Equipo»)", t.sin_modelo - ilegibles), None));
    }
    v.sort_by_key(|(n, ..)| *n);
    v
}

/// Lo que hay que comprar o llevar: (rubro, qué, cuántos).
pub fn materiales(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Vec<(String, String, u32)> {
    let mut v = vec![("Gabinete".to_string(), format!("Rack de {} unidades, {} mm de fondo", rack.unidades, rack.fondo), 1)];
    let mut equipos: BTreeMap<(usize, String), u32> = BTreeMap::new();
    for s in rack.ids().filter_map(|id| por_id.get(id)) {
        let orden = crate::catalogo::TIPOS.iter().position(|t| t.0 == s.tipo).unwrap_or(0);
        let que = if !s.modelo.is_empty() { s.modelo.clone() }
                  else if s.es_patchera() { format!("Patchera de {} tomas (sin modelo)", s.cobre) }
                  else { format!("Switch de {} puertos + {} SFP (sin modelo)", s.cobre, s.sfp) };
        *equipos.entry((orden, que)).or_default() += 1;
    }
    v.extend(equipos.into_iter().map(|((orden, que), n)| (crate::catalogo::TIPOS[orden].1.to_string(), que, n)));
    let mut largos: BTreeMap<(bool, u32), u32> = BTreeMap::new();
    for c in cables(rack, por_id).iter().filter(|c| c.mm > 0.0) {
        *largos.entry((c.fibra, c.pedir.map_or(u32::MAX, |l| (l * 10.0).round() as u32))).or_default() += 1;
    }
    v.extend(largos.into_iter().map(|((fibra, l), n)| {
        let que = if fibra { "Fibra o DAC" } else { "Patch cord" };
        ("Cables".to_string(), if l == u32::MAX { format!("{que} a medida") } else { format!("{que} de {}", metros(l as f32 / 10.0)) }, n)
    }));
    let mut corriente: BTreeMap<u32, u32> = BTreeMap::new();
    for c in cables_corriente(rack, por_id).iter().filter(|c| c.mm > 0.0 && !c.propio) {
        *corriente.entry(c.pedir.map_or(u32::MAX, |l| (l * 10.0).round() as u32)).or_default() += 1;
    }
    v.extend(corriente.into_iter().map(|(l, n)| ("Cables de corriente".to_string(),
        if l == u32::MAX { "Cable C13-C14 a medida".to_string() } else { format!("Cable C13-C14 de {}", metros(l as f32 / 10.0)) }, n)));
    let tornillos: u32 = rack.equipos.keys().map(|id| if rack.alto(id) > 2 { 8 } else { 4 }).sum();
    if tornillos > 0 {
        v.push(("Fijación".into(), "Tornillo M6 con tuerca enjaulada".into(), tornillos));
    }
    v
}

/// Los cables que faltan para dejar el rack andando, sin tocar los que hay ni usar un puerto que ya tiene algo cargado:
/// los switches al de más arriba, los firewalls y los servidores a un switch, y cada toma al switch más cercano.
pub fn proponer(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Vec<Cable> {
    let mut en_orden: Vec<(u32, &Switch)> = rack.equipos.iter().filter_map(|(id, u)| por_id.get(id).map(|s| (*u, *s))).collect();
    en_orden.sort_by_key(|(u, _)| *u);
    let de = |tipos: &[&str]| -> Vec<(u32, &Switch)> { en_orden.iter().filter(|(_, s)| tipos.contains(&s.tipo.as_str())).copied().collect() };
    let switches = de(&[SWITCH_T]);
    let Some((_, central)) = switches.first().copied() else { return vec![] };
    let mut usados: HashSet<(String, i32)> = rack.cables.iter().flat_map(|c| [(c.0.clone(), c.1), (c.2.clone(), c.3)]).collect();
    let mut nuevos = Vec::new();
    let libre = |s: &Switch, p: &i32, usados: &HashSet<(String, i32)>| !s.puertos.contains_key(p) && !usados.contains(&(s.id.clone(), *p));
    let primera = |s: &Switch, usados: &HashSet<(String, i32)>| (1..=s.cobre as i32).find(|p| libre(s, p, usados));
    let ultima = |s: &Switch, usados: &HashSet<(String, i32)>| (1..=s.cobre as i32).rev().find(|p| libre(s, p, usados));
    let sfp = |s: &Switch, usados: &HashSet<(String, i32)>| (1..=s.sfp as i32).map(|p| -p).find(|p| libre(s, p, usados));
    let mut tender = |a: &Switch, pa: i32, b: &Switch, pb: i32, usados: &mut HashSet<(String, i32)>| {
        usados.extend([(a.id.clone(), pa), (b.id.clone(), pb)]);
        nuevos.push(Cable(a.id.clone(), pa, b.id.clone(), pb));
    };
    let suelto = |s: &Switch| !rack.cables.iter().any(|c| c.de_equipo(&s.id) && [&c.0, &c.2].into_iter()
        .any(|o| *o != s.id && por_id.get(o).is_some_and(|o| o.es_red())));
    for (_, s) in switches.iter().skip(1).filter(|(_, s)| suelto(s)) {
        let par = sfp(central, &usados).zip(sfp(s, &usados)).or_else(|| ultima(central, &usados).zip(ultima(s, &usados)));
        if let Some((a, b)) = par {
            tender(central, a, s, b, &mut usados);
        }
    }
    for (_, s) in de(&[FIREWALL]).iter().filter(|(_, s)| suelto(s)) {
        if let Some((a, b)) = primera(s, &usados).zip(ultima(central, &usados)) {
            tender(s, a, central, b, &mut usados);
        }
    }
    for (_, s) in de(&[SERVIDOR_T, ALMACENAMIENTO, GRABADOR, UPS_T]).iter().filter(|(_, s)| suelto(s)) {
        // un servidor, a dos switches si los hay
        let cuantos = if s.tipo == SERVIDOR_T { 2 } else { 1 };
        for (_, w) in switches.iter().take(cuantos) {
            if let Some((a, b)) = primera(s, &usados).zip(ultima(w, &usados)) {
                tender(s, a, w, b, &mut usados);
            }
        }
    }
    for (u, s) in de(&[PATCHERA]) {
        let mut cercanos = switches.clone();
        cercanos.sort_by_key(|(x, _)| x.abs_diff(u));
        for toma in 1..=s.cobre as i32 {
            if usados.contains(&(s.id.clone(), toma)) {
                continue;
            }
            let Some((w, p)) = cercanos.iter().find_map(|(_, w)| primera(w, &usados).map(|p| (*w, p))) else { break };
            tender(s, toma, w, p, &mut usados);
        }
    }
    nuevos
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn taller(nombre: &str) -> Taller {
        let c = std::env::temp_dir().join(format!("plano-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let mut t = Taller::cargar(&c);
        t.crear_rack("R");
        t.cambiar_unidades("R", 20).unwrap();
        t
    }

    fn poner(t: &mut Taller, clave: &str, u: u32) -> String {
        t.agregar_modelo("R", crate::catalogo::buscar(clave).unwrap(), Some(u)).unwrap()
    }

    #[test]
    fn adelante_y_atras_en_la_misma_unidad_se_cuenta_una_vez() {
        let mut t = taller("usadas");
        let m = |clave| crate::catalogo::buscar(clave).unwrap();
        t.agregar_modelo_en("R", m("Dell PowerEdge R750"), Some(5), false).unwrap(); // 5 y 6
        t.agregar_modelo_en("R", m("Aruba CX 6200F 24G PoE4"), Some(6), true).unwrap();
        t.agregar_modelo_en("R", m("Aruba CX 6200F 24G PoE4"), Some(9), true).unwrap();
        let (r, ids) = (t.rack("R").unwrap(), t.por_id());
        assert_eq!(totales(r, &ids).usadas, 3);
        assert!(controles(r, &ids).iter().any(|c| c.1 == "17 de 20 unidades libres"));
    }

    #[test]
    fn bocas_rutas_y_largos() {
        let mut t = taller("rutas");
        let p = poner(&mut t, "Genérico Patchera 24 Cat6", 1);
        let s = poner(&mut t, "Aruba CX 6200F 24G PoE4", 2);
        let srv = poner(&mut t, "Dell PowerEdge R750", 15);
        t.conectar_varios("R", &[Cable(p.clone(), 1, s.clone(), 1), Cable(srv.clone(), 1, s.clone(), 24)]);
        let (r, ids) = (t.rack("R").unwrap(), t.por_id());
        let a = boca(r, ids[&p], 1).unwrap().0;
        assert!(a[0] < 0.0 && a[1] > 19.0 * U && a[1] < 20.0 * U && a[2] == CHAPA, "adelante, a la izquierda y en la unidad 1: {a:?}");
        let b = boca(r, ids[&srv], 1).unwrap().0;
        assert!(b[2] == -740.0 && b[1] > 4.0 * U && b[1] < 6.0 * U, "atrás y entre la 15 y la 16: {b:?}");
        assert!(boca(r, ids[&srv], 9).is_none(), "no tiene esa boca");
        let c = cables(r, &ids);
        assert_eq!((c[0].etiqueta.as_str(), c[0].pedir), ("C001", Some(0.3)), "{}", c[0].mm);
        // baja 13 unidades por adelante, va hasta el fondo por el costado y vuelve hasta la boca
        assert!(c[1].mm > 13.0 * U + 740.0 && c[1].mm < 2200.0 && c[1].pedir == Some(3.0), "{}", c[1].mm);
        let m = materiales(r, &ids);
        assert!(m.contains(&("Cables".into(), "Patch cord de 0,3 m".into(), 1)) && m.contains(&("Servidores".into(), "Dell PowerEdge R750".into(), 1)), "{m:?}");
    }

    #[test]
    fn montado_atras() {
        let mut t = taller("atras");
        t.cambiar_fondo("R", 1000);
        let srv = poner(&mut t, "Dell PowerEdge R750", 5);
        let m = crate::catalogo::buscar("Aruba CX 6200F 24G PoE4").unwrap();
        let s = t.agregar_modelo_en("R", m, Some(5), true).unwrap();
        let (r, ids) = (t.rack("R").unwrap(), t.por_id());
        assert_eq!((r.en_cara(5, false), r.en_cara(5, true)), (Some(srv.as_str()), Some(s.as_str())), "comparten la unidad");
        let ((a, sale), (p, _)) = (boca(r, ids[&s], 1).unwrap(), entrada(r, ids[&s], 1).unwrap());
        assert!(a[0] > 0.0 && a[2] == -764.0 && sale == -1.0, "dado vuelta, y el cable sale hacia atrás: {a:?}");
        assert!(p[2] == -760.0 + 325.0, "la corriente le entra por adentro: {p:?}");
        let hay = |t: &Taller, x: &str| controles(t.rack("R").unwrap(), &t.por_id()).iter().any(|(_, s, _)| s.contains(x));
        assert!(hay(&t, "espalda con espalda"), "740 + 325 no entran en 760");
        t.mover("R", &s, 9);
        assert!(!hay(&t, "espalda con espalda"));
        assert_eq!(t.rack("R").unwrap().equipos[&srv], 5, "no cambió lugar con el de adelante");
        assert!(t.dar_vuelta("R", &s) && t.rack("R").unwrap().atras.is_empty());
        assert!(!serde_json::to_string(t.rack("R").unwrap()).unwrap().contains("atras"), "sin nada atrás, el archivo es el de siempre");
    }

    #[test]
    fn controles_de_consumo_fondo_y_peso() {
        let mut t = taller("controles");
        let srv = poner(&mut t, "Dell PowerEdge R750", 1);
        poner(&mut t, "Genérico UPS 2U", 19);
        t.crear_switch("Suelto", 24, 4, SWITCH_T);
        let hay = |t: &Taller, n: Nivel, texto: &str| controles(t.rack("R").unwrap(), &t.por_id()).iter().any(|(x, s, _)| *x == n && s.contains(texto));
        assert!(hay(&t, Nivel::Error, "La UPS queda al 110 %"));
        assert!(hay(&t, Nivel::Error, "no queda lugar"), "740 + 100 no entran en 800");
        assert!(hay(&t, Nivel::Aviso, "conviene abajo") && hay(&t, Nivel::Aviso, "ningún cable de red"));
        t.cambiar_fondo("R", 1000);
        t.mover("R", &srv, 15);
        assert!(!hay(&t, Nivel::Error, "no queda lugar") && !hay(&t, Nivel::Aviso, "conviene abajo"));
        assert!(hay(&t, Nivel::Dato, "16 de 20 unidades libres"));
    }

    #[test]
    fn los_cables_propuestos_no_pisan_nada() {
        let mut t = taller("proponer");
        let p = poner(&mut t, "Genérico Patchera 48 Cat6 2U", 1);
        let s1 = poner(&mut t, "Aruba CX 6200F 24G PoE4", 3);
        let s2 = poner(&mut t, "Aruba CX 6200F 48G PoE4", 4);
        let fw = poner(&mut t, "Fortinet FortiGate 100F", 6);
        let srv = poner(&mut t, "Genérico Servidor 1U", 10);
        t.poner(&s1, 1, &[("nombre", "AP real".into())]);
        t.conectar("R", (&p, 2), (&s1, 5)).unwrap();
        let nuevos = proponer(t.rack("R").unwrap(), &t.por_id());
        assert!(nuevos.contains(&Cable(s1.clone(), -1, s2.clone(), -1)), "uplink entre los switches, por SFP");
        assert!(nuevos.contains(&Cable(fw.clone(), 1, s1.clone(), 24)));
        assert_eq!(nuevos.iter().filter(|c| c.0 == srv).count(), 2, "el servidor, a los dos switches");
        assert!(!nuevos.iter().any(|c| c.toca(&s1, 1) || c.toca(&s1, 5) || c.toca(&p, 2)), "ni lo cargado ni lo cableado");
        assert_eq!(nuevos.iter().filter(|c| c.0 == p).count(), 47);
        assert_eq!(t.conectar_varios("R", &nuevos), nuevos.len(), "ninguno se repite");
        assert!(proponer(t.rack("R").unwrap(), &t.por_id()).is_empty(), "la segunda vez no hay nada que tender");
    }
}
