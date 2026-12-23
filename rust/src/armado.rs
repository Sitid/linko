//! El armado paso a paso, para quien está delante del rack: qué se monta, dónde y con qué, después la corriente y después
//! los cables. Cada paso tiene una clave que no cambia, y con ella se guarda en el rack que ya está hecho.

use crate::modelo::*;
use crate::plano::{self, metros};
use std::collections::HashMap;

/// Qué hay que resaltar en el dibujo.
#[derive(Clone, PartialEq, Debug)]
pub enum Donde {
    Nada,
    Equipo(String),
    Cable(usize),
    Corriente(usize),
}

pub struct Paso {
    pub clave: String,
    pub parte: &'static str,
    pub texto: String,
    pub detalle: String,
    pub donde: Donde,
}

pub fn pasos(rack: &Rack, por_id: &HashMap<String, &Switch>) -> Vec<Paso> {
    let mut v = vec![];
    let mut paso = |clave: String, parte, texto: String, detalle: String, donde| v.push(Paso { clave, parte, texto, detalle, donde });
    paso("gabinete".into(), "Preparar", format!("Nivelar y fijar el gabinete de {} unidades y {} mm de fondo", rack.unidades, rack.fondo),
         "Con las patas apoyadas y el cable de tierra puesto.".into(), Donde::Nada);
    let nombre = |s: &Switch| if s.modelo.is_empty() { s.nombre.clone() } else { format!("{} · {}", s.nombre, s.modelo) };
    for (id, lado) in &rack.verticales {
        let Some(s) = por_id.get(id) else { continue };
        paso(format!("equipo:{id}"), "Montar", format!("PDU vertical {}", nombre(s)),
             format!("Al costado {}, mirando de frente, contra el fondo. Todavía sin corriente.", if *lado < 0 { "izquierdo" } else { "derecho" }), Donde::Equipo(id.clone()));
    }
    // de abajo hacia arriba: lo pesado primero, y nadie trabaja debajo de un equipo a medio poner
    let mut equipos: Vec<(u32, &Switch)> = rack.equipos.iter().filter_map(|(id, u)| por_id.get(id).map(|s| (*u, *s))).collect();
    equipos.sort_by_key(|(u, s)| (std::cmp::Reverse(*u), rack.atras.contains(&s.id)));
    for (u, s) in equipos {
        let (alto, m) = (rack.alto(&s.id), s.del_catalogo());
        let donde = if alto > 1 { format!("Unidades {u} a {}", u + alto - 1) } else { format!("Unidad {u}") };
        let como = if m.is_some_and(|m| m.fondo >= 450 && [SERVIDOR_T, ALMACENAMIENTO, UPS_T].contains(&m.tipo)) { "sobre sus rieles".to_string() }
                   else { format!("con {} tornillos M6 y tuercas enjauladas", if alto > 2 { 8 } else { 4 }) };
        let entre_dos = m.filter(|m| m.peso >= 18.0).map_or(String::new(), |m| format!(" Entre dos: pesa unos {:.0} kg.", m.peso));
        paso(format!("equipo:{}", s.id), "Montar", format!("{donde}: {}", nombre(s)),
             format!("{}, {como}.{}", if rack.atras.contains(&s.id) { "En los parantes de atrás" } else { "Adelante" }, entre_dos),
             Donde::Equipo(s.id.clone()));
    }
    let largo = |c: &plano::CableMedido| if c.propio { "su propio cable".into() } else { c.pedir.map_or("a medida".into(), |l| format!("cable de {}", metros(l))) };
    for (i, (e, c)) in rack.energia.iter().zip(plano::cables_corriente(rack, por_id)).enumerate() {
        paso(format!("corriente:{}:{}", e.0, e.1), "Corriente", format!("{}: {} a {}", c.etiqueta, c.puntas[0], c.puntas[1]), format!("Con {}.", largo(&c)), Donde::Corriente(i));
    }
    for (i, (r, c)) in rack.cables.iter().zip(plano::cables(rack, por_id)).enumerate() {
        paso(format!("cable:{}:{}:{}:{}", r.0, r.1, r.2, r.3), "Cables", format!("{}: {} a {}", c.etiqueta, c.puntas[0], c.puntas[1]),
             format!("{} {}. La etiqueta, en las dos puntas.", if c.fibra { "Fibra o DAC," } else { "Patch cord," }, largo(&c)), Donde::Cable(i));
    }
    let abiertas = (1..=rack.unidades).filter(|u| rack.en_cara(*u, false).is_none()).count();
    if abiertas > 0 && !rack.equipos.is_empty() {
        paso("tapas".into(), "Terminar", format!("Tapas ciegas en las {abiertas} unidades libres de adelante"), "Así el aire caliente no vuelve al frente.".into(), Donde::Nada);
    }
    paso("encender".into(), "Terminar", "Dar corriente: primero las UPS, después las PDU, y encender de a uno".into(),
         "Las bocas a la pared, cada alimentación en su circuito. De eso se ocupa un electricista matriculado.".into(), Donde::Nada);
    if crate::energia::alimentaciones(rack, por_id).len() > 1 {
        paso("corte".into(), "Terminar", "Probar el corte: apagar una alimentación por vez".into(), "Los equipos de dos fuentes tienen que seguir andando.".into(), Donde::Nada);
    }
    v
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_abajo_hacia_arriba_y_con_clave_propia() {
        let c = std::env::temp_dir().join(format!("armado-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let mut t = Taller::cargar(&c);
        t.crear_de_plantilla("R", &crate::catalogo::PLANTILLAS[2]);
        let (r, por_id) = (t.rack("R").unwrap(), t.por_id());
        let p = pasos(r, &por_id);
        let claves: std::collections::HashSet<_> = p.iter().map(|x| x.clave.as_str()).collect();
        assert_eq!(claves.len(), p.len(), "ninguna clave se repite");
        assert!(p.len() > r.equipos.len() + r.cables.len() + r.energia.len());
        let lugar = |x: &str| p.iter().position(|p| p.texto.contains(x)).unwrap_or_else(|| panic!("falta {x}"));
        assert!(lugar("PDU vertical") < lugar("Smart-UPS") && lugar("Smart-UPS") < lugar("Patchera") && lugar("Patchera") < lugar("E001") && lugar("E001") < lugar("C001"));
        let ups = &p[lugar("Smart-UPS")];
        assert_eq!(ups.detalle, "Adelante, sobre sus rieles. Entre dos: pesa unos 59 kg.");
        t.marcar_hecho("R", "gabinete", true);
        assert!(Taller::cargar(&c).rack("R").unwrap().hecho.contains("gabinete"), "queda guardado");
        t.marcar_hecho("R", "gabinete", false);
        assert!(t.rack("R").unwrap().hecho.is_empty());
    }
}
