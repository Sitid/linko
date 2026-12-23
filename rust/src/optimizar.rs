//! Propone otro orden para los equipos de adelante: con qué criterio lo elige el usuario, y dentro de eso se busca el
//! que usa menos cable. No cambia los puertos ni los cables: solo en qué unidad va cada equipo. Nada se mueve hasta que
//! se acepta, y se puede deshacer.

use crate::modelo::*;
use crate::plano::{self, Punta, U};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Estilo {
    #[default]
    RedArriba,
    TodoArriba,
    TodoAbajo,
    ConAire,
    PatcheraCerca,
}

pub const ESTILOS: [(Estilo, &str, &str); 5] = [
    (Estilo::RedArriba, "Red arriba, pesado abajo", "Patcheras, switches y firewalls arriba; servidores, discos y UPS abajo; el lugar libre queda en el medio."),
    (Estilo::TodoArriba, "Todo arriba", "Todo junto desde arriba: el lugar libre queda abajo."),
    (Estilo::TodoAbajo, "Todo abajo", "Todo junto desde abajo: el lugar libre queda arriba."),
    (Estilo::ConAire, "Con aire", "Como el primero, con una unidad libre después de cada equipo que calienta, mientras haya lugar."),
    (Estilo::PatcheraCerca, "Patchera junto a su switch", "Cada patchera pegada al switch donde van sus cables: la mitad arriba y la mitad abajo."),
];

pub struct Propuesta {
    /// id → unidad, solo los que se mueven
    pub lugares: BTreeMap<String, u32>,
    /// (nombre, de qué unidad, a cuál)
    pub mueve: Vec<(String, u32, u32)>,
    /// metros de cable, antes y después
    pub antes: f32,
    pub despues: f32,
}

/// En qué parte del rack va cada cosa: 0 la red, 1 lo que no molesta, 2 los servidores y los discos, 3 las UPS.
fn grupo(s: &Switch) -> u8 {
    match s.tipo.as_str() {
        PATCHERA | ORGANIZADOR | SWITCH_T | FIREWALL | PDU => 0,
        SERVIDOR_T | ALMACENAMIENTO => 2,
        UPS_T => 3,
        _ => 1,
    }
}

/// Los dos extremos de cada cable con los equipos donde están ahora; al probar otro orden solo cambia la altura.
struct Cableado<'a> {
    puntas: Vec<[(&'a str, u32, Punta); 2]>,
}

impl<'a> Cableado<'a> {
    fn new(rack: &'a Rack, por_id: &HashMap<String, &Switch>) -> Cableado<'a> {
        let u = |id: &str| rack.equipos.get(id).copied().unwrap_or(0); // 0: una PDU vertical, que no se mueve
        let datos = rack.cables.iter().filter_map(|c| Some([(c.0.as_str(), u(&c.0), plano::boca(rack, por_id.get(&c.0)?, c.1)?),
                                                            (c.2.as_str(), u(&c.2), plano::boca(rack, por_id.get(&c.2)?, c.3)?)]));
        let corriente = rack.energia.iter().filter_map(|e| Some([(e.0.as_str(), u(&e.0), plano::entrada(rack, por_id.get(&e.0)?, e.1)?),
                                                                 (e.2.as_str(), u(&e.2), plano::toma(rack, por_id.get(&e.2)?, e.3)?)]));
        Cableado { puntas: datos.chain(corriente).collect() }
    }

    /// Los metros de cable con los equipos en esas unidades.
    fn metros(&self, equipos: &BTreeMap<String, u32>) -> f32 {
        self.puntas.iter().map(|p| {
            let [a, b] = p.map(|(id, antes, (mut q, sale))| {
                q[1] -= (equipos.get(id).copied().unwrap_or(antes) as f32 - antes as f32) * U;
                (q, sale)
            });
            plano::largo(&plano::ruta(a, b))
        }).sum::<f32>() / 1000.0
    }
}

/// Pone la lista en orden desde arriba (o la de abajo, desde abajo), salteando lo que no se mueve. Falso si no entra.
fn colocar(r: &mut Rack, lista: &[&Switch], desde_abajo: bool, aire: &mut u32) -> bool {
    let mut u = if desde_abajo { r.unidades as i64 } else { 1 };
    for s in lista {
        let alto = r.alto(&s.id) as i64;
        if desde_abajo { u -= alto - 1; }
        while !(u >= 1 && r.entra(u as u32, alto as u32, false, None)) {
            u += if desde_abajo { -1 } else { 1 };
            if u < 1 || u > r.unidades as i64 {
                return false;
            }
        }
        r.equipos.insert(s.id.clone(), u as u32);
        u += if desde_abajo { -1 } else { alto };
        // calienta: más de 60 W por unidad
        if *aire > 0 && s.del_catalogo().is_some_and(|m| m.watts >= 60 * m.u.max(1)) {
            *aire -= 1;
            u += if desde_abajo { -1 } else { 1 };
        }
    }
    true
}

/// Cada patchera al lado del switch donde van más de sus cables; lo que no tiene switch, arriba de todo.
fn junto_a_su_switch<'a>(rack: &Rack, red: &[&'a Switch]) -> Vec<&'a Switch> {
    let suyo = |p: &Switch| {
        let mut n: BTreeMap<&str, u32> = BTreeMap::new();
        for c in rack.cables.iter().filter(|c| c.de_equipo(&p.id)) {
            *n.entry(if c.0 == p.id { &c.2 } else { &c.0 }).or_default() += 1;
        }
        n.into_iter().filter(|(id, _)| red.iter().any(|s| s.id == *id && s.tipo == SWITCH_T)).max_by_key(|(_, n)| *n).map(|(id, _)| id.to_string())
    };
    let pasivas: Vec<(&Switch, Option<String>)> = red.iter().filter(|s| s.es_patchera()).map(|s| (*s, suyo(s))).collect();
    let mut organizadores = red.iter().filter(|s| s.tipo == ORGANIZADOR).copied();
    let mut v: Vec<&Switch> = red.iter().filter(|s| ![PATCHERA, ORGANIZADOR, SWITCH_T].contains(&s.tipo.as_str())).copied().collect();
    v.extend(pasivas.iter().filter(|(_, d)| d.is_none()).map(|(s, _)| *s));
    for w in red.iter().filter(|s| s.tipo == SWITCH_T) {
        let suyas: Vec<&Switch> = pasivas.iter().filter(|(_, d)| d.as_deref() == Some(w.id.as_str())).map(|(s, _)| *s).collect();
        let (arriba, abajo) = suyas.split_at(suyas.len().div_ceil(2));
        v.extend(arriba);
        v.push(w);
        v.extend(organizadores.next());
        v.extend(abajo);
    }
    v.extend(organizadores);
    v
}

/// El mejor lugar que encuentra con ese criterio, o por qué no hay nada para proponer. Los de atrás, los que no se
/// pudieron leer y los `fijos` no se mueven.
pub fn proponer(rack: &Rack, por_id: &HashMap<String, &Switch>, estilo: Estilo, fijos: &BTreeSet<String>) -> Result<Propuesta, String> {
    let mut moviles: Vec<&Switch> = rack.equipos.keys().filter(|id| !rack.atras.contains(*id) && !fijos.contains(*id)).filter_map(|id| por_id.get(id).copied()).collect();
    if moviles.is_empty() {
        return Err("No hay equipos para mover.".into());
    }
    let peso = |s: &Switch| s.del_catalogo().map_or(0, |m| (m.peso * 10.0) as i32);
    moviles.sort_by_key(|s| (grupo(s), if grupo(s) >= 2 { peso(s) } else { 0 }, rack.equipos[&s.id]));
    let tapas: Vec<&Switch> = moviles.iter().filter(|s| s.tipo == CIEGA).copied().collect();
    moviles.retain(|s| s.tipo != CIEGA);
    let mut base = rack.clone();
    base.equipos.retain(|id, _| !moviles.iter().chain(&tapas).any(|s| s.id == *id));
    let libres = (1..=base.unidades).filter(|u| base.en_cara(*u, false).is_none()).count() as u32;
    let ocupan: u32 = moviles.iter().chain(&tapas).map(|s| rack.alto(&s.id)).sum();
    let aire = if estilo == Estilo::ConAire { libres.saturating_sub(ocupan) } else { 0 };
    let armar = |orden: &[&Switch]| -> Option<BTreeMap<String, u32>> {
        let (mut r, mut aire) = (base.clone(), aire);
        let corte = orden.iter().position(|s| grupo(s) >= 2).unwrap_or(orden.len());
        let entra = match estilo {
            Estilo::TodoArriba => colocar(&mut r, orden, false, &mut aire),
            Estilo::TodoAbajo => { let v: Vec<&Switch> = orden.iter().rev().copied().collect(); colocar(&mut r, &v, true, &mut aire) }
            _ => {
                let abajo: Vec<&Switch> = orden[corte..].iter().rev().copied().collect();
                colocar(&mut r, &abajo, true, &mut aire) && colocar(&mut r, &orden[..corte], false, &mut aire)
            }
        };
        (entra && colocar(&mut r, &tapas, false, &mut 0)).then_some(r.equipos)
    };
    let cables = Cableado::new(rack, por_id);
    let red = moviles.iter().take_while(|s| grupo(s) == 0).count();
    let intercalado: Vec<&Switch> = junto_a_su_switch(rack, &moviles[..red]).into_iter().chain(moviles[red..].iter().copied()).collect();
    let salidas = if estilo == Estilo::PatcheraCerca { vec![intercalado] } else { vec![moviles.clone(), intercalado] };
    let mut mejor: Option<(f32, Vec<&Switch>, BTreeMap<String, u32>)> = None;
    for orden in salidas {
        if let Some(e) = armar(&orden) {
            let m = cables.metros(&e);
            if mejor.as_ref().is_none_or(|x| m < x.0 - 0.01) {
                mejor = Some((m, orden, e));
            }
        }
    }
    let Some((mut metros, mut orden, mut equipos)) = mejor else { return Err("Con ese criterio no entran: hay equipos fijos en el medio o el rack está justo.".into()) };
    // se cambian de a dos los de la red mientras se ahorre cable (en «patchera junto a su switch» el orden ya está dado)
    let limite = Instant::now() + Duration::from_millis(700);
    let mut mejora = estilo != Estilo::PatcheraCerca;
    while mejora {
        mejora = false;
        for (i, j) in (0..red).flat_map(|i| (i + 1..red).map(move |j| (i, j))) {
            if Instant::now() > limite {
                break;
            }
            orden.swap(i, j);
            match armar(&orden).map(|e| (cables.metros(&e), e)) {
                Some((m, e)) if m < metros - 0.01 => (metros, equipos, mejora) = (m, e, true),
                _ => orden.swap(i, j),
            }
        }
        mejora &= Instant::now() < limite;
    }
    let lugares: BTreeMap<String, u32> = equipos.into_iter().filter(|(id, u)| rack.equipos.get(id) != Some(u)).collect();
    if lugares.is_empty() {
        return Err("Ya está así: no hay nada para mover.".into());
    }
    let mut mueve: Vec<(String, u32, u32)> = lugares.iter().map(|(id, u)| (por_id[id].nombre.clone(), rack.equipos[id], *u)).collect();
    mueve.sort_by_key(|x| x.2);
    Ok(Propuesta { antes: cables.metros(&rack.equipos), despues: metros, lugares, mueve })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn taller(nombre: &str, unidades: u32, modelos: &[(&str, u32)]) -> (Taller, Vec<String>) {
        let c = std::env::temp_dir().join(format!("optimizar-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let mut t = Taller::cargar(&c);
        t.crear_rack("R");
        t.cambiar_unidades("R", unidades).unwrap();
        let ids = modelos.iter().map(|(m, u)| t.agregar_modelo("R", crate::catalogo::buscar(m).unwrap(), Some(*u)).unwrap()).collect();
        (t, ids)
    }

    const MEZCLADO: [(&str, u32); 7] = [("Genérico UPS 2U", 1), ("Dell PowerEdge R750", 3), ("Genérico Patchera 24 Cat6", 5), ("Genérico Tapa ciega 1U", 6),
                                        ("Aruba CX 6200F 24G PoE4", 18), ("Genérico Patchera 24 Cat6", 9), ("Aruba CX 6200F 24G PoE4", 11)];

    #[test]
    fn todos_los_criterios_dejan_un_rack_valido() {
        let (mut t, ids) = taller("todos", 20, &MEZCLADO);
        for p in 1..=24 {
            t.conectar("R", (&ids[2], p), (&ids[4], p)).unwrap();
            t.conectar("R", (&ids[5], p), (&ids[6], p)).unwrap();
        }
        let original = t.rack("R").unwrap().clone();
        for (estilo, nombre, _) in ESTILOS {
            let p = proponer(&original, &t.por_id(), estilo, &BTreeSet::new()).unwrap_or_else(|e| panic!("{nombre}: {e}"));
            assert!(t.acomodar("R", &p.lugares), "{nombre}: se pisan");
            let (r, por_id) = (t.rack("R").unwrap(), t.por_id());
            assert_eq!((r.equipos.len(), &r.cables), (7, &original.cables), "{nombre}: los cables no cambian");
            let de_la_lista: f32 = plano::cables(r, &por_id).iter().map(|c| c.mm).sum::<f32>() / 1000.0;
            assert!((de_la_lista - p.despues).abs() < 0.05, "{nombre}: dice {} m y la lista {de_la_lista}", p.despues);
            assert!(p.despues < p.antes, "{nombre}: {} → {}", p.antes, p.despues);
            assert!(r.equipos[&ids[0]] > r.equipos[&ids[1]] && r.equipos[&ids[1]] > r.equipos[&ids[4]], "{nombre}: la UPS abajo del servidor, y este abajo de la red");
            if estilo == Estilo::PatcheraCerca {
                assert_eq!(r.equipos[&ids[2]].abs_diff(r.equipos[&ids[4]]), 1, "cada patchera pegada a su switch");
            }
            t.restaurar_rack(&original);
        }
    }

    #[test]
    fn los_fijos_no_se_mueven_y_sin_lugar_avisa() {
        let (t, ids) = taller("fijos", 20, &MEZCLADO);
        let fijos = BTreeSet::from([ids[0].clone()]);
        let p = proponer(t.rack("R").unwrap(), &t.por_id(), Estilo::RedArriba, &fijos).unwrap();
        assert!(!p.lugares.contains_key(&ids[0]) && p.lugares.values().all(|u| *u > 2));
        let todos: BTreeSet<String> = ids.iter().cloned().collect();
        assert!(proponer(t.rack("R").unwrap(), &t.por_id(), Estilo::RedArriba, &todos).is_err());
        let mut mal = t.rack("R").unwrap().equipos.clone();
        mal.insert(ids[3].clone(), 1);
        let mut t = t;
        assert!(!t.acomodar("R", &mal), "dos en el mismo lugar: no mueve nada");
        assert_eq!(t.rack("R").unwrap().equipos[&ids[3]], 6);
    }
}
