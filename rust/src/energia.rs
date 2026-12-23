//! La corriente del rack: de dónde sale cada fuente, cuánto lleva cada PDU y cada UPS (también si se corta la otra), qué
//! falta enchufar y cuánto calor hay que sacar. Los consumos son los máximos aproximados del catálogo.

use crate::modelo::*;
use crate::plano::{self, Control, Nivel};
use std::collections::{BTreeMap, HashMap, HashSet};

type PorId<'a> = HashMap<String, &'a Switch>;

/// Lo que puede llegar a pedir de la toma: lo propio más lo que entrega por PoE.
pub fn consumo(sw: &Switch) -> u32 {
    sw.del_catalogo().map_or(0, |m| m.watts + if es_origen(sw) { 0 } else { m.entrega })
}

fn es_origen(sw: &Switch) -> bool {
    sw.tipo == PDU || sw.tipo == UPS_T
}

/// Las PDU y las UPS que tienen tomas: primero las PDU verticales (izquierda y derecha) y después de arriba hacia abajo.
pub fn origenes<'a>(rack: &Rack, por_id: &PorId<'a>) -> Vec<&'a Switch> {
    let mut v: Vec<&Switch> = rack.ids().filter_map(|id| por_id.get(id).copied()).filter(|s| s.tomas() > 0).collect();
    v.sort_by_key(|s| (s.tipo == UPS_T, rack.verticales.get(&s.id).map_or(1000 + rack.equipos.get(&s.id).copied().unwrap_or(0) as i32, |l| *l as i32)));
    v
}

/// De dónde viene, al final, lo que sale de esa PDU: la UPS a la que está enchufada, o ella misma si va a la pared.
pub fn raiz(rack: &Rack, id: &str) -> String {
    let mut actual = id;
    for _ in 0..8 { // una PDU detrás de otra; el tope corta un círculo
        match rack.enchufe_de(actual, 1) { Some(e) => actual = &e.2, None => break }
    }
    actual.to_string()
}

/// Las alimentaciones independientes, con su letra: la A, la B…
pub fn alimentaciones(rack: &Rack, por_id: &PorId) -> Vec<(char, String)> {
    let mut v: Vec<(char, String)> = Vec::new();
    for s in origenes(rack, por_id) {
        let r = raiz(rack, &s.id);
        if !v.iter().any(|(_, x)| *x == r) {
            v.push(((b'A' + v.len().min(25) as u8) as char, r));
        }
    }
    v
}

/// La letra de la alimentación que da ese origen.
pub fn letra(alimentaciones: &[(char, String)], rack: &Rack, origen: &str) -> char {
    let r = raiz(rack, origen);
    alimentaciones.iter().find(|(_, x)| *x == r).map_or('?', |(l, _)| *l)
}

pub struct Carga {
    pub id: String,
    pub nombre: String,
    pub letra: char,
    /// va enchufada a una UPS
    pub detras: Option<String>,
    pub usadas: u32,
    pub tomas: u32,
    /// con todo andando: los de dos fuentes reparten
    pub watts: u32,
    /// si se corta la otra alimentación y queda sola
    pub sola: u32,
    pub entrega: u32,
}

impl Carga {
    pub fn porciento(&self) -> u32 {
        (self.sola * 100).checked_div(self.entrega).unwrap_or(0)
    }
}

/// Los equipos que cuelgan de ese origen, directo o por una PDU: id → por cuántas fuentes.
fn cuelgan(rack: &Rack, por_id: &PorId, origen: &str, nivel: u32, v: &mut BTreeMap<String, u32>) {
    for e in rack.energia.iter().filter(|e| e.2 == origen) {
        match por_id.get(&e.0) {
            Some(s) if es_origen(s) => if nivel < 8 { cuelgan(rack, por_id, &e.0, nivel + 1, v) },
            _ => *v.entry(e.0.clone()).or_default() += 1,
        }
    }
}

pub fn cargas(rack: &Rack, por_id: &PorId) -> Vec<Carga> {
    let letras = alimentaciones(rack, por_id);
    origenes(rack, por_id).into_iter().map(|s| {
        let mut de = BTreeMap::new();
        cuelgan(rack, por_id, &s.id, 0, &mut de);
        let pide = |id: &str| por_id.get(id).map_or(0, |s| consumo(s));
        let conectadas = |id: &str| rack.energia.iter().filter(|e| e.0 == id).count().max(1) as u32;
        Carga { id: s.id.clone(), nombre: s.nombre.clone(), letra: letra(&letras, rack, &s.id),
                detras: rack.enchufe_de(&s.id, 1).and_then(|e| por_id.get(&e.2)).map(|o| o.nombre.clone()),
                usadas: rack.energia.iter().filter(|e| e.2 == s.id).count() as u32, tomas: s.tomas(),
                watts: de.iter().map(|(id, n)| pide(id) * n / conectadas(id)).sum(), sola: de.keys().map(|id| pide(id)).sum(),
                entrega: s.del_catalogo().map_or(0, |m| m.entrega) }
    }).collect()
}

pub fn controles(rack: &Rack, por_id: &PorId) -> Vec<Control> {
    let mut v: Vec<Control> = Vec::new();
    let origenes = origenes(rack, por_id);
    if origenes.is_empty() {
        return v;
    }
    let letras = alimentaciones(rack, por_id);
    let mut sueltos = vec![];
    for s in rack.ids().filter_map(|id| por_id.get(id)).filter(|s| s.fuentes() > 0 && !es_origen(s)) {
        let suyos: Vec<&Enchufe> = rack.energia.iter().filter(|e| e.0 == s.id).collect();
        let distintas: HashSet<char> = suyos.iter().map(|e| letra(&letras, rack, &e.2)).collect();
        if suyos.is_empty() {
            sueltos.push(s.nombre.as_str());
        } else if s.fuentes() > 1 && suyos.len() == 1 {
            v.push((Nivel::Aviso, format!("{} tiene {} fuentes y una sola enchufada", s.nombre, s.fuentes()), Some(s.id.clone())));
        } else if suyos.len() > 1 && distintas.len() == 1 && letras.len() > 1 {
            v.push((Nivel::Aviso, format!("{} tiene todas sus fuentes en la alimentación {}: si se corta, se apaga", s.nombre, letra(&letras, rack, &suyos[0].2)), Some(s.id.clone())));
        }
    }
    if !sueltos.is_empty() {
        v.push((Nivel::Aviso, format!("{} equipo(s) sin enchufar a una PDU o UPS: {}", sueltos.len(), sueltos.join(", ")), None));
    }
    for c in cargas(rack, por_id).into_iter().filter(|c| c.sola > 0 && c.entrega > 0) {
        let nivel = match c.porciento() { 0..=80 => Nivel::Dato, 81..=100 => Nivel::Aviso, _ => Nivel::Error };
        v.push((nivel, format!("{} (alimentación {}) queda al {} % si lleva todo sola: {} W de {} W", c.nombre, c.letra, c.porciento(), c.sola, c.entrega), Some(c.id)));
    }
    for s in origenes.iter().filter(|s| rack.verticales.contains_key(&s.id)) {
        if plano::fondo(s) > rack.unidades as f32 * plano::U {
            v.push((Nivel::Error, format!("{} mide {} mm de largo y el rack {:.0} mm por dentro", s.nombre, plano::fondo(s), rack.unidades as f32 * plano::U), Some(s.id.clone())));
        }
    }
    v
}

/// La toma libre de `origen` que le queda más cerca a esa fuente.
pub fn toma_cercana(rack: &Rack, sw: &Switch, fuente: u32, origen: &Switch) -> Option<u32> {
    let y = plano::entrada(rack, sw, fuente).map_or(0.0, |(p, _)| p[1]);
    (1..=origen.tomas()).filter(|n| !rack.energia.iter().any(|e| e.2 == origen.id && e.3 == *n))
        .min_by_key(|n| plano::toma(rack, origen, *n).map_or(0, |(p, _)| (p[1] - y).abs() as i32))
}

/// Los cables de corriente que faltan: las PDU a las UPS, los de dos fuentes a dos alimentaciones distintas, los de una
/// sola a una con UPS, repartiendo la carga y en la toma que queda más cerca.
pub fn proponer(rack: &Rack, por_id: &PorId) -> Vec<Enchufe> {
    let mut r = rack.clone(); // se va armando acá, así cada decisión ve las anteriores
    let origenes = origenes(rack, por_id);
    let (upses, pdus): (Vec<&Switch>, Vec<&Switch>) = origenes.iter().partition(|s| s.tipo == UPS_T);
    // cada PDU a su UPS; si hay más PDU que UPS, las que sobran quedan a la pared: es la segunda alimentación
    for (p, u) in pdus.iter().zip(&upses) {
        if rack.enchufe_de(&p.id, 1).is_none() && rack.energia.iter().all(|e| e.0 != u.id) {
            if let Some(n) = toma_cercana(&r, p, 1, u) {
                r.energia.push(Enchufe(p.id.clone(), 1, u.id.clone(), n));
            }
        }
    }
    let mut equipos: Vec<&Switch> = rack.equipos.keys().filter_map(|id| por_id.get(id).copied()).filter(|s| s.fuentes() > 0 && !es_origen(s)).collect();
    equipos.sort_by_key(|s| (s.fuentes() > 1, rack.equipos[&s.id]));
    let mut carga: HashMap<&str, u32> = cargas(rack, por_id).iter().filter_map(|c| origenes.iter().find(|o| o.id == c.id).map(|o| (o.id.as_str(), c.watts))).collect();
    for s in equipos {
        for f in 1..=s.fuentes() {
            if r.enchufe_de(&s.id, f).is_some() {
                continue;
            }
            let suyas: Vec<String> = r.energia.iter().filter(|e| e.0 == s.id).map(|e| raiz(&r, &e.2)).collect();
            let elegido = origenes.iter().enumerate().filter_map(|(i, o)| toma_cercana(&r, s, f, o).map(|n| (i, *o, n))).min_by_key(|(i, o, _)| {
                let de = raiz(&r, &o.id);
                let con_ups = por_id.get(&de).is_some_and(|x| x.tipo == UPS_T);
                (suyas.contains(&de), o.tipo == UPS_T && !pdus.is_empty(), s.fuentes() == 1 && !con_ups, carga.get(o.id.as_str()).copied().unwrap_or(0), *i)
            });
            let Some((_, o, n)) = elegido else { break };
            *carga.entry(&o.id).or_default() += consumo(s) / s.fuentes();
            r.energia.push(Enchufe(s.id.clone(), f, o.id.clone(), n));
        }
    }
    r.energia.split_off(rack.energia.len())
}

/// El calor que queda en el rack. Lo que se entrega por PoE no cuenta: se gasta en la otra punta del cable.
pub struct Calor {
    pub watts: u32,
    pub btu: u32,
    /// el aire que hace falta para que salga unos 11 °C más caliente de lo que entra
    pub m3_hora: u32,
    /// unidades sin nada adelante, por donde el aire caliente vuelve
    pub abiertas: u32,
}

pub fn calor(rack: &Rack, por_id: &PorId) -> Calor {
    let watts = plano::totales(rack, por_id).watts;
    Calor { watts, btu: (watts as f32 * 3.412).round() as u32, m3_hora: (watts as f32 * 0.27).round() as u32,
            abiertas: (1..=rack.unidades).filter(|u| rack.en_cara(*u, false).is_none()).count() as u32 }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn taller(nombre: &str, modelos: &[(&str, u32)]) -> (Taller, Vec<String>) {
        let c = std::env::temp_dir().join(format!("energia-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let mut t = Taller::cargar(&c);
        t.crear_rack("R");
        t.cambiar_unidades("R", 42).unwrap();
        t.cambiar_fondo("R", 1000);
        let ids = modelos.iter().map(|(m, u)| t.agregar_modelo("R", crate::catalogo::buscar(m).unwrap(), Some(*u)).unwrap()).collect();
        (t, ids)
    }

    const DOS_LADOS: [(&str, u32); 6] = [("Genérico Vertical 24 tomas 16A", 0), ("Genérico Vertical 24 tomas 16A", 0), ("APC Smart-UPS SMT3000RMI2U", 41),
                                         ("APC Smart-UPS SMT3000RMI2U", 39), ("Dell PowerEdge R750", 20), ("Aruba CX 6200F 48G PoE4", 1)];

    #[test]
    fn dos_alimentaciones() {
        let (mut t, ids) = taller("dos", &DOS_LADOS);
        assert_eq!(t.rack("R").unwrap().verticales.values().copied().collect::<HashSet<_>>(), HashSet::from([-1, 1]));
        assert!(t.agregar_modelo("R", crate::catalogo::buscar("Genérico Vertical 24 tomas 16A").unwrap(), None).is_none(), "una por costado");
        let nuevos = proponer(t.rack("R").unwrap(), &t.por_id());
        assert_eq!(t.enchufar("R", &nuevos), 5, "dos PDU, dos fuentes del servidor y el switch: {nuevos:?}");
        let (r, por_id) = (t.rack("R").unwrap(), t.por_id());
        assert!(proponer(r, &por_id).is_empty(), "la segunda vez no falta nada");
        assert_eq!(alimentaciones(r, &por_id).len(), 2);
        let c = cargas(r, &por_id);
        assert!(c.iter().all(|c| c.sola >= 1100), "cualquiera de las dos puede quedar con el servidor entero");
        assert_eq!(c.iter().filter(|c| c.detras.is_none()).map(|c| c.watts).sum::<u32>(), 1100 + 820, "la suma de las dos es el consumo");
        assert!(!controles(r, &por_id).iter().any(|(n, ..)| *n != Nivel::Dato), "{:?}", controles(r, &por_id));
        // el servidor con las dos en el mismo lado
        let (srv, a) = (ids[4].clone(), r.enchufe_de(&ids[4], 1).unwrap().2.clone());
        t.desenchufar("R", &srv, 2);
        assert!(controles(t.rack("R").unwrap(), &t.por_id()).iter().any(|(_, x, _)| x.contains("una sola enchufada")));
        assert_eq!(t.enchufar("R", &[Enchufe(srv.clone(), 2, a, 20)]), 1);
        assert!(controles(t.rack("R").unwrap(), &t.por_id()).iter().any(|(_, x, _)| x.contains("todas sus fuentes en la alimentación")));
    }

    #[test]
    fn sobrecarga_tomas_ocupadas_y_sacar() {
        let (mut t, ids) = taller("sobre", &[("Genérico UPS 2U", 41), ("Dell PowerEdge R760", 10), ("Dell PowerEdge R760", 12)]);
        let (ups, a, b) = (ids[0].clone(), ids[1].clone(), ids[2].clone());
        assert_eq!(t.enchufar("R", &[Enchufe(a.clone(), 1, ups.clone(), 1), Enchufe(b.clone(), 1, ups.clone(), 1), Enchufe(b.clone(), 3, ups.clone(), 2),
                                     Enchufe(b.clone(), 1, ups.clone(), 99), Enchufe(ups.clone(), 1, ups.clone(), 3)]), 1, "la toma ocupada, la fuente y la toma que no existen, no");
        assert!(controles(t.rack("R").unwrap(), &t.por_id()).iter().any(|(n, x, _)| *n == Nivel::Error && x.contains("130 %")));
        let antes = t.rack("R").unwrap().clone();
        t.sacar("R", &a);
        assert!(t.rack("R").unwrap().energia.is_empty(), "se va con sus cables de corriente");
        t.restaurar_rack(&antes);
        assert_eq!(t.rack("R").unwrap(), &antes, "y vuelve al deshacer");
        // un círculo en un archivo tocado a mano no cuelga el programa
        let mut r = antes;
        r.energia = vec![Enchufe("x".into(), 1, "y".into(), 1), Enchufe("y".into(), 1, "x".into(), 1)];
        raiz(&r, "x");
    }

    #[test]
    fn calor_sin_el_poe() {
        let (t, _) = taller("calor", &[("Aruba CX 6200F 48G PoE4", 1)]);
        let c = calor(t.rack("R").unwrap(), &t.por_id());
        assert_eq!((c.watts, c.btu, c.abiertas), (80, 273, 41));
    }
}
