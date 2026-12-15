//! Lectura de texto como la hace Python: el módulo `csv` (dialecto excel), `str.splitlines()` y la
//! decodificación de los exports (UTF-8 con o sin BOM, o UTF-16 de PowerShell 5).

/// Todas las filas de un texto CSV, con campos entre comillas que pueden tener separadores y saltos de línea.
pub fn leer(texto: &str, separador: char) -> Vec<Vec<String>> {
    let mut filas = Vec::new();
    let mut fila: Vec<String> = Vec::new();
    let mut campo = String::new();
    let mut chars = texto.chars().peekable();
    let (mut entre_comillas, mut empezado) = (false, false);
    while let Some(c) = chars.next() {
        if entre_comillas {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    campo.push('"');
                } else {
                    entre_comillas = false;
                }
            } else {
                campo.push(c);
            }
            continue;
        }
        match c {
            '"' if campo.is_empty() && !empezado => {
                entre_comillas = true;
                empezado = true;
            }
            c if c == separador => {
                fila.push(std::mem::take(&mut campo));
                empezado = false;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if !fila.is_empty() || !campo.is_empty() || empezado {
                    fila.push(std::mem::take(&mut campo));
                    filas.push(std::mem::take(&mut fila));
                }
                empezado = false;
            }
            otro => {
                campo.push(otro);
                empezado = true;
            }
        }
    }
    if !fila.is_empty() || !campo.is_empty() || empezado {
        fila.push(campo);
        filas.push(fila);
    }
    filas
}

/// Los campos de una sola línea (como `csv.reader([linea])`).
pub fn campos(linea: &str, separador: char) -> Vec<String> {
    leer(linea, separador).into_iter().next().unwrap_or_default()
}

/// `str.splitlines()` de Python.
pub fn renglones(texto: &str) -> Vec<&str> {
    let mut salida = Vec::new();
    let mut inicio = 0;
    let mut iter = texto.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        let corte = matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}');
        if corte {
            salida.push(&texto[inicio..i]);
            let mut fin = i + c.len_utf8();
            if c == '\r' && iter.peek().map(|(_, s)| *s) == Some('\n') {
                iter.next();
                fin += 1;
            }
            inicio = fin;
        }
    }
    if inicio < texto.len() {
        salida.push(&texto[inicio..]);
    }
    salida
}

/// Texto de un archivo, sea UTF-8 (Notepad, PuTTY) o UTF-16 (redirección de PowerShell 5).
pub fn decodificar(datos: &[u8]) -> String {
    if datos.len() >= 2 && (datos[..2] == [0xFF, 0xFE] || datos[..2] == [0xFE, 0xFF]) {
        let little = datos[0] == 0xFF;
        let unidades: Vec<u16> = datos[2..]
            .chunks(2)
            .map(|p| {
                let par = [p[0], *p.get(1).unwrap_or(&0)];
                if little { u16::from_le_bytes(par) } else { u16::from_be_bytes(par) }
            })
            .collect();
        return char::decode_utf16(unidades).map(|r| r.unwrap_or('\u{FFFD}')).collect();
    }
    let sin_bom = datos.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(datos);
    String::from_utf8_lossy(sin_bom).into_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn como_python() {
        assert_eq!(campos(r#""a,b",c,"d""e""#, ','), vec!["a,b", "c", "d\"e"]);
        assert_eq!(campos("x;;y", ';'), vec!["x", "", "y"]);
        assert_eq!(leer("a,\"b\nc\"\r\nd,e\n", ','), vec![vec!["a", "b\nc"], vec!["d", "e"]]);
        assert_eq!(renglones("a\r\nb\rc\n\nd"), vec!["a", "b", "c", "", "d"]);
        assert_eq!(decodificar(b"\xEF\xBB\xBFhola"), "hola");
        assert_eq!(decodificar(&[0xFF, 0xFE, b'o', 0, b'k', 0]), "ok");
    }
}
