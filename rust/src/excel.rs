//! Exportación a Excel del switch y del rack: las mismas hojas y colores que la versión Python. Todo se escribe como
//! texto (nunca como fórmula), así que un nombre que empieza con «=» queda como texto (mejora 9).

use crate::modelo::*;
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, FormatPattern, Workbook, Worksheet, XlsxError};
use std::collections::HashMap;
use std::path::Path;

pub const COLUMNAS_LISTA: [&str; 9] = ["Puerto", "Grupo", "Nombre", "IP", "Marca", "Modelo", "MAC", "Nota", "Fecha"];

fn base_puerto() -> Format {
    Format::new().set_align(FormatAlign::Center).set_align(FormatAlign::VerticalCenter).set_text_wrap()
        .set_border(FormatBorder::Thin).set_border_color(Color::RGB(0x808080)).set_bold()
}

fn pintado(formato: Format, color: u32) -> Format {
    formato.set_background_color(Color::RGB(color)).set_pattern(FormatPattern::Solid).set_font_color(Color::RGB(texto_sobre(color)))
        .set_bold()
}

/// Un puerto del frente: su número y lo que tiene, con el color del grupo (sin color: libre). Fila y columna desde 1.
fn celda_puerto(hoja: &mut Worksheet, fila: u32, columna: u16, texto: &str, color: Option<u32>) -> Result<(), XlsxError> {
    let f = match color {
        Some(c) => pintado(base_puerto(), c),
        None => base_puerto().set_font_color(Color::RGB(0x808080)),
    };
    hoja.write_string_with_format(fila - 1, columna - 1, texto, &f)?;
    Ok(())
}

/// (fila, columna) del puerto, desde 1: como en el frente, y los SFP después de una columna angosta.
pub fn celda_de(sw: &Switch, p: i32, fila: u32, columna: u16) -> (u32, u16) {
    let (c, f) = sw.lugar(p);
    (fila + f, columna + c as u16 + if p < 0 { sw.columnas() as u16 + 1 } else { 0 })
}

fn texto(hoja: &mut Worksheet, fila: u32, columna: u16, valor: &str, formato: Option<&Format>) -> Result<(), XlsxError> {
    if valor.is_empty() && formato.is_none() {
        return Ok(());
    }
    match formato {
        Some(f) => hoja.write_string_with_format(fila - 1, columna - 1, valor, f)?,
        None => hoja.write_string(fila - 1, columna - 1, valor)?,
    };
    Ok(())
}

fn titulo(hoja: &mut Worksheet, nombre: &str, subtitulo: &str) -> Result<(), XlsxError> {
    hoja.write_string_with_format(0, 0, nombre, &Format::new().set_bold().set_font_size(16))?;
    hoja.write_string_with_format(1, 0, subtitulo, &Format::new().set_font_color(Color::RGB(0x666666)))?;
    Ok(())
}

/// La leyenda de colores, desde esa fila (desde 1).
fn referencias(hoja: &mut Worksheet, fila: u32) -> Result<(), XlsxError> {
    hoja.write_string_with_format(fila - 1, 0, "Referencias", &Format::new().set_bold())?;
    let mut por_color: Vec<(u32, Vec<&str>)> = Vec::new();
    let paleta = grupos();
    for (grupo, color) in paleta.iter().map(|(g, c)| (g.as_str(), *c)) {
        match por_color.iter_mut().find(|(c, _)| *c == color) {
            Some(par) => par.1.push(grupo),
            None => por_color.push((color, vec![grupo])),
        }
    }
    let borde = Format::new().set_border(FormatBorder::Thin).set_border_color(Color::RGB(0x808080));
    let mut f = fila;
    for (color, grupos) in &por_color {
        f += 1;
        hoja.write_blank(f - 1, 0, &pintado(borde.clone(), *color))?;
        hoja.write_string(f - 1, 1, grupos.join(", "))?;
    }
    hoja.write_blank(f, 0, &borde)?;
    hoja.write_string(f, 1, "Libre")?;
    Ok(())
}

/// El puerto como fila de una lista: el puerto va como texto (Excel no lo toma por número ni por fecha).
fn fila_de_lista(sw: &Switch, p: i32) -> Vec<String> {
    let mut v = vec![sw.numero(p).to_string()];
    match sw.puertos.get(&p) {
        Some(f) => v.extend([f.grupo.clone(), etiqueta(f), f.ip.clone(), f.marca.clone(), f.modelo.clone(), f.mac.clone(),
                             f.nota.clone(), f.fecha.clone()]),
        None => v.push("Libre".into()),
    }
    v
}

/// Escribe una lista: encabezado en negrita y fijo, anchos, y el grupo de cada fila con su color.
fn lista(hoja: &mut Worksheet, encabezado: &[&str], filas: &[Vec<Celda>], anchos: &[f64], columna_grupo: Option<usize>) -> Result<(), XlsxError> {
    let negrita = Format::new().set_bold();
    for (c, e) in encabezado.iter().enumerate() {
        hoja.write_string_with_format(0, c as u16, *e, &negrita)?;
    }
    for (i, fila) in filas.iter().enumerate() {
        let r = i as u32 + 1;
        for (c, valor) in fila.iter().enumerate() {
            let pintar = (Some(c) == columna_grupo).then(|| match valor { Celda::T(t) => grupos().iter().find(|(g, _)| g == t).map(|(_, x)| *x), _ => None }).flatten();
            match (valor, pintar) {
                (Celda::T(t), Some(color)) => { hoja.write_string_with_format(r, c as u16, t, &pintado(Format::new(), color))?; }
                (Celda::Pintada(t, color), _) => { hoja.write_string_with_format(r, c as u16, t, &pintado(Format::new(), *color))?; }
                (Celda::T(t), None) if !t.is_empty() => { hoja.write_string(r, c as u16, t)?; }
                (Celda::N(n), _) => { hoja.write_number(r, c as u16, *n)?; }
                _ => {}
            }
        }
    }
    for (c, ancho) in anchos.iter().enumerate() {
        hoja.set_column_width(c as u16, *ancho)?;
    }
    hoja.set_freeze_panes(1, 0)?;
    Ok(())
}

enum Celda {
    T(String),
    N(f64),
    Pintada(String, u32),
}

fn apaisar(hoja: &mut Worksheet) {
    hoja.set_landscape();
    hoja.set_print_fit_to_pages(1, 0);
}

/// Excel del switch: «Vista» (el frente, como en pantalla, con los colores) y «Lista» (una fila por puerto).
pub fn exportar_switch(sw: &Switch, ruta: &Path) -> Result<(), XlsxError> {
    let mut libro = Workbook::new();
    let vista = libro.add_worksheet().set_name("Vista")?;
    let que = if sw.es_patchera() { "tomas" } else { "puertos" };
    titulo(vista, &sw.nombre, &format!("{} {que}{} · {} ocupados · {}", sw.cobre,
                                       if sw.sfp > 0 { format!(" + {} SFP", sw.sfp) } else { String::new() },
                                       sw.puertos.len(), crate::red::hora_local("%d/%m/%Y")))?;
    vista.set_row_height(3, 48)?;
    vista.set_row_height(4, 48)?;
    if sw.sfp > 0 {
        vista.set_column_width(sw.columnas() as u16, 2)?;
    }
    for p in sw.ids() {
        let (fila, columna) = celda_de(sw, p, 4, 1);
        let f = sw.puertos.get(&p);
        let texto = match f {
            Some(f) => format!("{}\n{}", sw.numero(p), etiqueta(f)),
            None => sw.numero(p).to_string(),
        };
        celda_puerto(vista, fila, columna, &texto, f.map(color_de))?;
        vista.set_column_width(columna - 1, if p > 0 { 13 } else { 18 })?;
    }
    referencias(vista, 7)?;
    apaisar(vista);

    let hoja = libro.add_worksheet().set_name("Lista")?;
    // con la configuración del switch cargada, también lo que dice de cada puerto
    let con_config = !sw.config.is_empty();
    let mut columnas = COLUMNAS_LISTA.to_vec();
    let mut anchos = vec![8.0, 28.0, 30.0, 16.0, 22.0, 22.0, 19.0, 34.0, 17.0];
    if con_config {
        columnas.extend(["Interfaz", "VLAN", "Modo", "Etiquetadas", "Voz", "Descripción en el switch", "Velocidad", "Estado"]);
        anchos.extend([14.0, 8.0, 10.0, 18.0, 6.0, 30.0, 12.0, 10.0]);
    }
    let filas: Vec<Vec<Celda>> = sw.ids().iter().map(|p| {
        let mut fila = fila_de_lista(sw, *p);
        if con_config {
            let c = sw.config.get(p).cloned().unwrap_or_default();
            fila.resize(COLUMNAS_LISTA.len(), String::new());
            fila.extend([c.interfaz, c.vlan.map(|v| v.to_string()).unwrap_or_default(), c.modo, c.etiquetadas,
                         c.voz.map(|v| v.to_string()).unwrap_or_default(), c.descripcion, c.velocidad,
                         if c.apagado { "apagado".into() } else { String::new() }]);
        }
        fila.into_iter().map(Celda::T).collect()
    }).collect();
    lista(hoja, &columnas, &filas, &anchos, Some(1))?;
    apaisar(hoja);
    libro.save(ruta)
}

/// Excel del rack: «Rack» (cada unidad con el frente de su equipo, como en pantalla), «Cables» y «Puertos».
pub fn exportar_rack(rack: &Rack, por_id: &HashMap<String, &Switch>, ruta: &Path) -> Result<(), XlsxError> {
    let mut libro = Workbook::new();
    let hoja = libro.add_worksheet().set_name("Rack")?;
    let en_unidad: HashMap<u32, &str> = rack.equipos.iter().map(|(id, u)| (*u, id.as_str())).collect();
    titulo(hoja, &rack.nombre, &format!("{} unidades · {} equipos · {} cables · {}", rack.unidades, rack.equipos.len(),
                                        rack.cables.len(), crate::red::hora_local("%d/%m/%Y")))?;
    hoja.set_column_width(0, 5)?;
    hoja.set_column_width(1, 24)?;
    let nombre_f = Format::new().set_bold().set_align(FormatAlign::VerticalCenter).set_text_wrap();
    let mut fila = 4u32;
    for u in 1..=rack.unidades {
        let Some(id) = en_unidad.get(&u) else {
            celda_puerto(hoja, fila, 1, &u.to_string(), None)?;
            fila += 1;
            continue;
        };
        let Some(sw) = por_id.get(*id) else {
            celda_puerto(hoja, fila, 1, &u.to_string(), None)?;
            texto(hoja, fila, 2, &format!("(equipo que no se pudo leer: {id})"), Some(&nombre_f))?;
            fila += 1;
            continue;
        };
        let que = if sw.es_patchera() { format!("Patchera · {} tomas", sw.cobre) }
                  else { format!("{} puertos{}", sw.cobre, if sw.sfp > 0 { format!(" + {} SFP", sw.sfp) } else { String::new() }) };
        let filas = sw.filas();
        for n in 0..filas {
            hoja.set_row_height(fila - 1 + n, 46)?;
        }
        if filas > 1 {
            hoja.merge_range(fila - 1, 0, fila - 1 + filas - 1, 0, &u.to_string(), &base_puerto().set_font_color(Color::RGB(0x808080)))?;
            hoja.merge_range(fila - 1, 1, fila - 1 + filas - 1, 1, &format!("{}\n{que}", sw.nombre), &nombre_f)?;
        } else {
            celda_puerto(hoja, fila, 1, &u.to_string(), None)?;
            texto(hoja, fila, 2, &format!("{}\n{que}", sw.nombre), Some(&nombre_f))?;
        }
        for p in sw.ids() {
            let (t, color) = lo_que_hay(rack, por_id, sw, p);
            let (f, c) = celda_de(sw, p, fila, 3);
            celda_puerto(hoja, f, c, &if t.is_empty() { sw.numero(p).to_string() } else { format!("{}\n{t}", sw.numero(p)) }, color)?;
            hoja.set_column_width(c - 1, 13)?;
        }
        fila += filas;
    }
    referencias(hoja, fila + 1)?;
    apaisar(hoja);

    let punta = |id: &str, p: i32| -> Vec<Celda> {
        match por_id.get(id) {
            Some(sw) => vec![Celda::T(sw.nombre.clone()), Celda::T(sw.numero(p).to_string()),
                             match sw.puertos.get(&p) { Some(f) => Celda::Pintada(etiqueta(f), color_de(f)), None => Celda::T(String::new()) }],
            None => vec![Celda::T("(no se pudo leer)".into()), Celda::T(p.to_string()), Celda::T(String::new())],
        }
    };
    let cables: Vec<Vec<Celda>> = rack.cables.iter().map(|c| { let mut v = punta(&c.0, c.1); v.extend(punta(&c.2, c.3)); v }).collect();
    let hoja = libro.add_worksheet().set_name("Cables")?;
    lista(hoja, &["Equipo", "Puerto", "Qué tiene", "Equipo", "Puerto", "Qué tiene"], &cables, &[22.0, 8.0, 30.0, 22.0, 8.0, 30.0], None)?;
    apaisar(hoja);

    let mut puertos = Vec::new();
    let mut por_unidad: Vec<(u32, &Switch)> = rack.equipos.iter().filter_map(|(id, u)| por_id.get(id).map(|s| (*u, *s))).collect();
    por_unidad.sort_by_key(|(u, _)| *u);
    for (u, sw) in por_unidad {
        for p in sw.ids() {
            let mut fila = vec![Celda::T(sw.nombre.clone()), Celda::N(u as f64)];
            let detalle = fila_de_lista(sw, p);
            let largo = detalle.len();
            fila.extend(detalle.into_iter().map(Celda::T));
            fila.extend((largo..COLUMNAS_LISTA.len()).map(|_| Celda::T(String::new())));
            let cable = rack.otra_punta(&sw.id, p).map(|(o, q)| match por_id.get(&o) {
                Some(otro) => format!("{} {}", otro.nombre, otro.numero(q)),
                None => "(no se pudo leer)".into(),
            });
            fila.push(Celda::T(cable.unwrap_or_default()));
            puertos.push(fila);
        }
    }
    let encabezado: Vec<&str> = ["Equipo", "Unidad"].into_iter().chain(COLUMNAS_LISTA).chain(["Cable a"]).collect();
    let hoja = libro.add_worksheet().set_name("Puertos")?;
    lista(hoja, &encabezado, &puertos, &[22.0, 8.0, 8.0, 28.0, 30.0, 16.0, 22.0, 22.0, 19.0, 34.0, 17.0, 26.0], Some(3))?;
    apaisar(hoja);
    libro.save(ruta)
}
