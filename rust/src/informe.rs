//! El informe del rack en PDF, para imprimir o mandar: el dibujo de las dos caras, los equipos, los controles, la
//! corriente, los cables, la red, los materiales y el armado paso a paso. El PDF se escribe a mano (texto y líneas en
//! Helvetica, que todo lector ya trae): alcanza y no suma ninguna dependencia.

use crate::modelo::*;
use crate::plano::{self, metros, Nivel};
use std::fmt::Write;
use std::path::Path;

const ANCHO: f32 = 595.0; // A4 en puntos
const ALTO: f32 = 842.0;
const MARGEN: f32 = 40.0;
const TINTA: u32 = 0x111111;
const TENUE: u32 = 0x5c5c58;
const ROJO: u32 = 0xc1121f;

/// Lo que mide cada letra de Helvetica, del espacio a la «~», en milésimos del tamaño.
const ANCHOS: [u16; 95] = [278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278,
    584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278,
    278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584];

fn ancho(texto: &str, tamano: f32, gruesa: bool) -> f32 {
    let m: f32 = crate::reglas::sin_tildes(texto).chars().map(|c| ANCHOS.get((c as usize).wrapping_sub(32)).copied().unwrap_or(556) as f32).sum();
    m * tamano / 1000.0 * if gruesa { 1.07 } else { 1.0 }
}

/// El texto en la codificación de las letras de un PDF (Windows-1252), escrito en hexadecimal: así nada hay que escapar.
fn hexa(texto: &str) -> String {
    let texto = texto.replace('↔', "<->").replace('→', "->");
    texto.chars().map(|c| match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
        '…' => 0x85, '•' => 0x95, '–' => 0x96, '—' => 0x97, '€' => 0x80, '“' => 0x93, '”' => 0x94, '’' => 0x92,
        _ => b'?',
    }).fold(String::new(), |mut s, b| { let _ = write!(s, "{b:02X}"); s })
}

/// Las hojas que se van escribiendo; `y` es por dónde va, desde arriba.
struct Pdf {
    hojas: Vec<String>,
    y: f32,
    pie: String,
}

impl Pdf {
    fn new(pie: String) -> Pdf {
        let mut p = Pdf { hojas: vec![], y: 0.0, pie };
        p.hoja_nueva();
        p
    }

    fn hoja_nueva(&mut self) {
        self.hojas.push(String::new());
        self.y = MARGEN;
        let (pie, n) = (self.pie.clone(), self.hojas.len());
        self.linea(MARGEN, ALTO - 30.0, ANCHO - MARGEN, ALTO - 30.0, 0.6, TINTA);
        self.texto(MARGEN, ALTO - 18.0, &pie, 8.0, false, TENUE);
        self.texto(ANCHO - MARGEN - 40.0, ALTO - 18.0, &format!("Hoja {n}"), 8.0, false, TENUE);
    }

    /// Que entren `alto` puntos en esta hoja; si no, otra.
    fn lugar(&mut self, alto: f32) {
        if self.y + alto > ALTO - 42.0 {
            self.hoja_nueva();
        }
    }

    fn color(c: u32) -> String {
        format!("{:.3} {:.3} {:.3}", (c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0)
    }

    /// `y` es la base del renglón, desde arriba de la hoja.
    fn texto(&mut self, x: f32, y: f32, texto: &str, tamano: f32, gruesa: bool, color: u32) {
        let hoja = self.hojas.last_mut().unwrap();
        let _ = writeln!(hoja, "BT /{} {tamano} Tf {} rg {x:.1} {:.1} Td <{}> Tj ET", if gruesa { "G" } else { "F" }, Self::color(color), ALTO - y, hexa(texto));
    }

    /// Un texto que entra en ese ancho; si no, termina en «…».
    #[allow(clippy::too_many_arguments)]
    fn recortado(&mut self, x: f32, y: f32, texto: &str, tamano: f32, gruesa: bool, color: u32, entra: f32) {
        let mut t = texto.replace(['\n', '\r'], " ");
        if ancho(&t, tamano, gruesa) > entra {
            while !t.is_empty() && ancho(&t, tamano, gruesa) + tamano > entra {
                t.pop();
            }
            t = format!("{}…", t.trim_end());
        }
        self.texto(x, y, &t, tamano, gruesa, color);
    }

    fn linea(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, grosor: f32, color: u32) {
        let _ = writeln!(self.hojas.last_mut().unwrap(), "{} RG {grosor} w {x0:.1} {:.1} m {x1:.1} {:.1} l S", Self::color(color), ALTO - y0, ALTO - y1);
    }

    fn caja(&mut self, x: f32, y: f32, w: f32, h: f32, relleno: u32, borde: f32) {
        let _ = writeln!(self.hojas.last_mut().unwrap(), "{} rg {} RG {borde} w {x:.1} {:.1} {w:.1} {h:.1} re B", Self::color(relleno), Self::color(TINTA), ALTO - y - h);
    }

    /// Un título de sección, como los rótulos de la ventana: chico, grueso, en mayúsculas y con su línea.
    fn rubro(&mut self, texto: &str) {
        self.lugar(60.0);
        self.y += 20.0;
        self.texto(MARGEN, self.y, &texto.to_uppercase(), 10.0, true, TINTA);
        self.y += 5.0;
        self.linea(MARGEN, self.y, ANCHO - MARGEN, self.y, 1.2, TINTA);
        self.y += 4.0;
    }

    fn encabezado(&mut self, columnas: &[(&str, f32)]) {
        let mut x = MARGEN;
        self.y += 10.0;
        for (nombre, w) in columnas {
            self.recortado(x, self.y, nombre, 7.5, true, TENUE, w - 6.0);
            x += w;
        }
        self.y += 4.0;
    }

    /// Una tabla que sigue en la hoja que viene, con su encabezado.
    fn tabla(&mut self, columnas: &[(&str, f32)], filas: impl IntoIterator<Item = Vec<String>>) {
        self.encabezado(columnas);
        for fila in filas {
            if self.y + 14.0 > ALTO - 42.0 {
                self.hoja_nueva();
                self.encabezado(columnas);
            }
            self.linea(MARGEN, self.y, ANCHO - MARGEN, self.y, 0.3, 0xdcdad2);
            let mut x = MARGEN;
            for (celda, (_, w)) in fila.iter().zip(columnas) {
                self.recortado(x, self.y + 9.5, celda, 8.5, false, TINTA, w - 6.0);
                x += w;
            }
            self.y += 13.0;
        }
    }

    /// Un párrafo, cortado en renglones.
    fn parrafo(&mut self, x: f32, texto: &str, tamano: f32, color: u32) {
        let mut renglon = String::new();
        let mut renglones = vec![];
        for palabra in texto.split_whitespace() {
            if !renglon.is_empty() && ancho(&format!("{renglon} {palabra}"), tamano, false) > ANCHO - MARGEN - x {
                renglones.push(std::mem::take(&mut renglon));
            }
            if !renglon.is_empty() {
                renglon.push(' ');
            }
            renglon.push_str(palabra);
        }
        renglones.push(renglon);
        for r in renglones {
            self.lugar(tamano * 1.4);
            self.y += tamano * 1.35;
            self.texto(x, self.y, &r, tamano, false, color);
        }
    }

    fn terminar(self) -> Vec<u8> {
        let n = self.hojas.len();
        let mut objetos = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Count {n} /Kids [{}] >>", (0..n).map(|i| format!("{} 0 R", 5 + i * 2)).collect::<Vec<_>>().join(" ")),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".into()];
        for (i, h) in self.hojas.iter().enumerate() {
            objetos.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {ANCHO} {ALTO}] /Resources << /Font << /F 3 0 R /G 4 0 R >> >> /Contents {} 0 R >>", 6 + i * 2));
            objetos.push(format!("<< /Length {} >>\nstream\n{h}endstream", h.len()));
        }
        // todo es ASCII: los textos van en hexadecimal
        let mut t = String::from("%PDF-1.4\n");
        let mut lugares = vec![];
        for (i, o) in objetos.iter().enumerate() {
            lugares.push(t.len());
            let _ = write!(t, "{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let tabla = t.len();
        let _ = write!(t, "xref\n0 {}\n0000000000 65535 f \n", objetos.len() + 1);
        for l in lugares {
            let _ = writeln!(t, "{l:010} 00000 n ");
        }
        let _ = write!(t, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{tabla}\n%%EOF\n", objetos.len() + 1);
        t.into_bytes()
    }
}

/// Una cara del rack: los que tienen ahí su frente, llenos; los de la otra cara, en gris.
fn elevacion(p: &mut Pdf, taller: &Taller, rack: &Rack, x: f32, y: f32, w: f32, hu: f32, atras: bool) {
    p.texto(x, y - 6.0, if atras { "ATRÁS" } else { "FRENTE" }, 8.0, true, TINTA);
    let alto = rack.unidades as f32 * hu;
    p.caja(x, y, w, alto, 0xffffff, 1.5);
    for u in 1..=rack.unidades {
        let base = y + u as f32 * hu;
        p.linea(x, base, x + w, base, 0.2, 0xb8b6ae);
        p.texto(x - 13.0, base - hu * 0.3, &u.to_string(), (hu * 0.6).min(7.0), false, TENUE);
    }
    let mut equipos: Vec<(&String, &u32)> = rack.equipos.iter().collect();
    equipos.sort_by_key(|(id, u)| (rack.atras.contains(*id) == atras, **u)); // los de esta cara, encima
    for (id, u) in equipos {
        let (de_aca, h) = (rack.atras.contains(id) == atras, rack.alto(id) as f32 * hu);
        let arriba = y + (*u - 1) as f32 * hu;
        let sw = taller.switch(id);
        let gris = match sw.map(|s| s.tipo.as_str()) { _ if !de_aca => 0xf4f3ee, Some(SWITCH_T | FIREWALL) => 0xd5d9de, Some(PATCHERA) => 0xeeeeea, Some(UPS_T | PDU) => 0xc4c8cd, _ => 0xe2e4e6 };
        p.caja(x, arriba, w, h, gris, if de_aca { 0.8 } else { 0.3 });
        let (nombre, modelo) = sw.map_or(("(no se pudo leer)", ""), |s| (s.nombre.as_str(), s.modelo.as_str()));
        let t = (hu * 0.62).min(8.0);
        let base = arriba + h / 2.0 + t * 0.35;
        p.recortado(x + 5.0, base, nombre, t, true, if de_aca { TINTA } else { TENUE }, w * 0.36);
        p.recortado(x + w * 0.38, base, modelo, t * 0.9, false, TENUE, w * 0.6);
    }
}

/// El PDF, como bytes.
pub fn armar(taller: &Taller, rack: &Rack) -> Vec<u8> {
    let por_id = taller.por_id();
    let hoy = crate::red::hora_local("%d/%m/%Y");
    let t = plano::totales(rack, &por_id);
    let calor = crate::energia::calor(rack, &por_id);
    let mut p = Pdf::new(format!("{} · {hoy} · hecho con Linko", rack.nombre));

    // ---------- la primera hoja: el resumen y el dibujo ----------
    p.recortado(MARGEN, 62.0, &rack.nombre, 24.0, true, TINTA, ANCHO - 2.0 * MARGEN);
    p.texto(MARGEN, 78.0, &format!("Informe del rack · {hoy} · {} mm de fondo", rack.fondo), 10.0, false, TENUE);
    p.linea(MARGEN, 88.0, ANCHO - MARGEN, 88.0, 1.5, TINTA);
    let datos = [("UNIDADES", format!("{} de {}", t.usadas, rack.unidades)), ("EQUIPOS", rack.ids().count().to_string()),
                 ("CABLES", (rack.cables.len() + rack.energia.len()).to_string()), ("PESO", format!("{:.0} kg", t.peso)), ("CONSUMO", format!("{} W", t.watts)), ("POE", format!("{} W", t.poe)),
                 ("CALOR", format!("{} BTU/h", calor.btu))];
    let paso = (ANCHO - 2.0 * MARGEN) / datos.len() as f32;
    for (i, (que, valor)) in datos.iter().enumerate() {
        let x = MARGEN + i as f32 * paso;
        p.texto(x, 101.0, que, 7.0, true, TENUE);
        p.recortado(x, 114.0, valor, 9.5, true, TINTA, paso - 4.0);
    }
    p.linea(MARGEN, 122.0, ANCHO - MARGEN, 122.0, 0.6, TINTA);
    let hu = (630.0 / rack.unidades as f32).min(20.0);
    let w = (ANCHO - 2.0 * MARGEN - 40.0) / 2.0;
    elevacion(&mut p, taller, rack, MARGEN + 14.0, 148.0, w, hu, false);
    elevacion(&mut p, taller, rack, MARGEN + 14.0 + w + 26.0, 148.0, w, hu, true);
    p.y = 148.0 + rack.unidades as f32 * hu;
    let verticales: Vec<String> = rack.verticales.iter().filter_map(|(id, l)| Some(format!("{} ({}) al costado {}", por_id.get(id)?.nombre, por_id[id].modelo, if *l < 0 { "izquierdo" } else { "derecho" }))).collect();
    if !verticales.is_empty() {
        p.parrafo(MARGEN, &format!("PDU verticales, mirando de frente: {}.", verticales.join("; ")), 8.0, TENUE);
    }

    p.hoja_nueva();
    p.rubro("Equipos");
    let mut equipos: Vec<(u32, &Switch)> = rack.ids().filter_map(|id| por_id.get(id).map(|s| (rack.equipos.get(id).copied().unwrap_or(0), *s))).collect();
    equipos.sort_by_key(|(u, s)| (*u, rack.atras.contains(&s.id)));
    p.tabla(&[("Unidad", 50.0), ("Nombre", 95.0), ("Modelo", 165.0), ("Cara", 45.0), ("IP", 75.0), ("Peso", 40.0), ("Consumo", 45.0)], equipos.iter().map(|(u, s)| {
        let (m, alto) = (s.del_catalogo(), rack.alto(&s.id));
        vec![if *u == 0 { "costado".into() } else if alto > 1 { format!("{u} a {}", u + alto - 1) } else { u.to_string() }, s.nombre.clone(),
             if s.modelo.is_empty() { format!("{} (sin modelo)", s.tipo) } else { s.modelo.clone() }, if *u == 0 || rack.atras.contains(&s.id) { "atrás" } else { "frente" }.into(),
             taller.plan.ips.get(&s.id).cloned().unwrap_or_default(), m.map_or(String::new(), |m| format!("{} kg", m.peso).replace('.', ",")),
             m.filter(|m| m.watts > 0).map_or(String::new(), |m| format!("{} W", m.watts))]
    }));

    p.rubro("Controles");
    for (nivel, texto, _) in plano::controles(rack, &por_id) {
        let (que, color) = match nivel { Nivel::Error => ("Corregir: ", ROJO), Nivel::Aviso => ("Revisar: ", 0x9a4a00), Nivel::Dato => ("", TINTA) };
        p.parrafo(MARGEN, &format!("• {que}{texto}"), 9.0, color);
    }

    let cargas = crate::energia::cargas(rack, &por_id);
    if !cargas.is_empty() {
        p.rubro("Corriente");
        p.tabla(&[("PDU o UPS", 110.0), ("Alimentación", 65.0), ("Viene de", 90.0), ("Tomas", 55.0), ("Repartida", 60.0), ("Si queda sola", 70.0), ("Entrega", 60.0)], cargas.iter().map(|c| {
            vec![c.nombre.clone(), c.letra.to_string(), c.detras.clone().unwrap_or("la pared".into()), format!("{} de {}", c.usadas, c.tomas), format!("{} W", c.watts),
                 format!("{} W ({} %)", c.sola, c.porciento()), format!("{} W", c.entrega)]
        }));
        p.parrafo(MARGEN, &format!("Calor a sacar: {} W, {} BTU/h; unos {} m³/h de aire para que salga 11 °C más caliente. No incluye el PoE (se gasta en la otra punta) ni lo que pierde la UPS.",
                                   calor.watts, calor.btu, calor.m3_hora), 8.0, TENUE);
    }
    let cable = |c: plano::CableMedido| vec![c.etiqueta, c.puntas[0].clone(), c.puntas[1].clone(),
        if c.propio { "el suyo".into() } else { c.pedir.map_or(if c.mm > 0.0 { "a medida".into() } else { "sin medir".into() }, metros) }];
    let columnas = [("Etiqueta", 55.0), ("Desde", 185.0), ("Hasta", 185.0), ("Largo", 80.0)];
    if !rack.energia.is_empty() {
        p.rubro("Cables de corriente");
        p.tabla(&columnas, plano::cables_corriente(rack, &por_id).into_iter().map(cable));
    }
    if !rack.cables.is_empty() {
        p.rubro("Cables de datos");
        p.tabla(&columnas, plano::cables(rack, &por_id).into_iter().map(cable));
    }
    if !taller.plan.vlans.is_empty() {
        p.rubro("VLANs");
        p.tabla(&[("VLAN", 50.0), ("Nombre", 150.0), ("Uso", 100.0), ("Red", 110.0), ("Puerta", 100.0)], taller.plan.vlans.iter().map(|v| {
            let uso = crate::plan_red::USOS.iter().find(|u| u.0 == v.uso).map_or("", |u| u.1);
            vec![v.id.to_string(), v.nombre.clone(), uso.into(), v.red.clone(), v.puerta().map_or(String::new(), |g| g.to_string())]
        }));
    }
    p.rubro("Materiales");
    let materiales = plano::materiales(rack, &por_id);
    let (total, sin_precio) = taller.precios.total(&materiales);
    let con_precio = total > 0.0;
    p.tabla(&[("Rubro", 115.0), ("Qué", 225.0), ("Cantidad", 50.0), (if con_precio { "Cada uno" } else { "" }, 62.0), (if con_precio { "Total" } else { "" }, 63.0)], materiales.iter().map(|(rubro, que, n)| {
        let precio = taller.precios.cada_uno.get(que).copied().filter(|x| *x > 0.0);
        vec![rubro.clone(), que.clone(), n.to_string(), precio.map_or(String::new(), |x| taller.precios.plata(x)), precio.map_or(String::new(), |x| taller.precios.plata(x * *n as f64))]
    }));
    if con_precio {
        let falta = if sin_precio > 0 { format!(" (faltan los precios de {sin_precio} renglones)") } else { String::new() };
        p.parrafo(MARGEN, &format!("Total: {}{falta}", taller.precios.plata(total)), 10.0, TINTA);
    }

    p.hoja_nueva();
    p.rubro("Armado paso a paso");
    let mut parte = "";
    for x in crate::armado::pasos(rack, &por_id) {
        if x.parte != parte {
            parte = x.parte;
            p.lugar(50.0);
            p.y += 14.0;
            p.texto(MARGEN, p.y, parte, 9.5, true, TENUE);
            p.y += 3.0;
        }
        p.lugar(28.0);
        let y = p.y;
        p.caja(MARGEN, y + 4.0, 8.0, 8.0, if rack.hecho.contains(&x.clave) { TINTA } else { 0xffffff }, 0.8);
        p.y += 1.0;
        p.parrafo(MARGEN + 16.0, &x.texto, 9.0, TINTA);
        p.parrafo(MARGEN + 16.0, &x.detalle, 7.5, TENUE);
        p.y += 3.0;
    }
    p.y += 6.0;
    p.parrafo(MARGEN, "La profundidad, el peso y el consumo son los aproximados del catálogo: para comprar o dimensionar, usá la hoja de datos de cada equipo.", 8.0, TENUE);
    p.terminar()
}

pub fn guardar(taller: &Taller, rack: &Rack, ruta: &Path) -> std::io::Result<()> {
    std::fs::write(ruta, armar(taller, rack))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_pdf_esta_bien_formado() {
        let c = std::env::temp_dir().join(format!("informe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let mut t = Taller::cargar(&c);
        t.crear_de_plantilla("Sala «Ñandú»", &crate::catalogo::PLANTILLAS[2]);
        t.plan.vlans = crate::plan_red::PlanRed::de_ejemplo();
        let texto = String::from_utf8(armar(&t, t.rack("Sala «Ñandú»").unwrap())).unwrap();
        assert!(texto.is_ascii() && texto.starts_with("%PDF-1.4") && texto.ends_with("%%EOF\n"));
        // cada objeto está donde dice la tabla
        let desde: usize = texto.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        for (i, l) in texto[desde..].lines().skip(3).take_while(|l| l.ends_with(" n ")).enumerate() {
            let lugar: usize = l[..10].parse().unwrap();
            assert!(texto[lugar..].starts_with(&format!("{} 0 obj", i + 1)), "objeto {}", i + 1);
        }
        for trozo in texto.split("/Length ").skip(1) {
            let largo: usize = trozo.split(' ').next().unwrap().parse().unwrap();
            let cuerpo = trozo.split_once("stream\n").unwrap().1;
            assert!(cuerpo[largo..].starts_with("endstream"));
        }
        assert!(texto.contains(&hexa("Sala «Ñandú»")) && texto.contains(&hexa("CABLES DE CORRIENTE")) && texto.contains(&hexa("PDU-01")));
        assert_eq!(hexa("Ñ→"), "D12D3E");
        assert!((ancho("Hola", 10.0, false) - 20.56).abs() < 0.01);
    }
}
