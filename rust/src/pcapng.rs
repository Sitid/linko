//! Capturas en disco: se escribe .pcapng (se abre con Wireshark) y se leen .pcapng y .pcap.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

fn bloque(salida: &mut impl Write, tipo: u32, cuerpo: &[u8]) -> std::io::Result<()> {
    let relleno = (4 - cuerpo.len() % 4) % 4;
    let largo = (12 + cuerpo.len() + relleno) as u32;
    salida.write_all(&tipo.to_le_bytes())?;
    salida.write_all(&largo.to_le_bytes())?;
    salida.write_all(cuerpo)?;
    salida.write_all(&[0u8; 3][..relleno])?;
    salida.write_all(&largo.to_le_bytes())
}

/// Tope de cada captura. Para identificar un equipo alcanzan los primeros minutos; escuchando horas en una boca con
/// cientos de equipos, una captura llegó a 233 MB. Pasado el tope no se guardan más tramas (el análisis sigue igual).
const MAX_CAPTURA: u64 = 50_000_000;

/// Escritor de .pcapng: una sección, una interfaz Ethernet, marcas de tiempo en microsegundos.
pub struct Escritor {
    salida: BufWriter<File>,
    escrito: u64,
    tope: u64,
}

impl Escritor {
    pub fn crear(ruta: &Path) -> std::io::Result<Escritor> {
        Escritor::con_tope(ruta, MAX_CAPTURA)
    }

    fn con_tope(ruta: &Path, tope: u64) -> std::io::Result<Escritor> {
        let mut salida = BufWriter::new(File::create(ruta)?);
        let mut seccion = Vec::new();
        seccion.extend_from_slice(&0x1A2B3C4Du32.to_le_bytes());
        seccion.extend_from_slice(&1u16.to_le_bytes());
        seccion.extend_from_slice(&0u16.to_le_bytes());
        seccion.extend_from_slice(&u64::MAX.to_le_bytes());
        bloque(&mut salida, 0x0A0D0D0A, &seccion)?;
        let mut interfaz = Vec::new();
        interfaz.extend_from_slice(&1u16.to_le_bytes()); // Ethernet
        interfaz.extend_from_slice(&0u16.to_le_bytes());
        interfaz.extend_from_slice(&65535u32.to_le_bytes());
        bloque(&mut salida, 1, &interfaz)?;
        Ok(Escritor { salida, escrito: 0, tope })
    }

    pub fn escribir(&mut self, trama: &[u8], momento: f64) -> std::io::Result<()> {
        if self.escrito >= self.tope {
            return Ok(());
        }
        self.escrito += 32 + trama.len() as u64; // la trama y su cabecera de bloque
        let micros = (momento * 1e6).round() as u64;
        let mut cuerpo = Vec::with_capacity(20 + trama.len());
        cuerpo.extend_from_slice(&0u32.to_le_bytes());
        cuerpo.extend_from_slice(&((micros >> 32) as u32).to_le_bytes());
        cuerpo.extend_from_slice(&(micros as u32).to_le_bytes());
        cuerpo.extend_from_slice(&(trama.len() as u32).to_le_bytes());
        cuerpo.extend_from_slice(&(trama.len() as u32).to_le_bytes());
        cuerpo.extend_from_slice(trama);
        bloque(&mut self.salida, 6, &cuerpo)
    }

    pub fn cerrar(mut self) -> std::io::Result<()> {
        self.salida.flush()
    }
}

/// Todas las tramas de un .pcapng o .pcap, con su momento en segundos.
pub fn leer(ruta: &Path) -> Result<Vec<(Vec<u8>, f64)>, String> {
    let datos = std::fs::read(ruta).map_err(|e| e.to_string())?;
    if datos.len() < 24 {
        return Err("archivo vacío o cortado".into());
    }
    let magia = u32::from_le_bytes([datos[0], datos[1], datos[2], datos[3]]);
    match magia {
        0x0A0D0D0A => leer_pcapng(&datos),
        0xA1B2C3D4 | 0xA1B23C4D | 0xD4C3B2A1 | 0x4D3CB2A1 => leer_pcap(&datos),
        _ => Err("no es una captura .pcap ni .pcapng".into()),
    }
}

fn leer_pcap(d: &[u8]) -> Result<Vec<(Vec<u8>, f64)>, String> {
    let le = matches!(u32::from_le_bytes([d[0], d[1], d[2], d[3]]), 0xA1B2C3D4 | 0xA1B23C4D);
    let u32_en = |i: usize| -> u32 {
        let b = [d[i], d[i + 1], d[i + 2], d[i + 3]];
        if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    };
    let nano = matches!(u32_en(0), 0xA1B23C4D);
    let mut tramas = Vec::new();
    let mut i = 24;
    while i + 16 <= d.len() {
        let (seg, frac, largo) = (u32_en(i), u32_en(i + 4), u32_en(i + 8) as usize);
        let Some(trama) = d.get(i + 16..i + 16 + largo) else { break };
        tramas.push((trama.to_vec(), seg as f64 + frac as f64 / if nano { 1e9 } else { 1e6 }));
        i += 16 + largo;
    }
    Ok(tramas)
}

fn leer_pcapng(d: &[u8]) -> Result<Vec<(Vec<u8>, f64)>, String> {
    let mut le = true;
    let mut resoluciones: Vec<f64> = Vec::new();
    let mut tramas = Vec::new();
    let mut i = 0;
    while i + 12 <= d.len() {
        let tipo_crudo = u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        if tipo_crudo == 0x0A0D0D0A {
            le = u32::from_le_bytes([d[i + 8], d[i + 9], d[i + 10], d[i + 11]]) == 0x1A2B3C4D;
            resoluciones.clear();
        }
        let u32_en = |j: usize| -> u32 {
            let b = [d[j], d[j + 1], d[j + 2], d[j + 3]];
            if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
        };
        let (tipo, largo) = (u32_en(i), u32_en(i + 4) as usize);
        if largo < 12 || i + largo > d.len() {
            break;
        }
        let cuerpo = &d[i + 8..i + largo - 4];
        match tipo {
            1 => {
                // interfaz: if_tsresol (opción 9) dice la unidad de las marcas de tiempo
                let mut resolucion = 1e-6;
                let mut j = 8;
                while j + 4 <= cuerpo.len() {
                    let (codigo, largo_op) = if le {
                        (u16::from_le_bytes([cuerpo[j], cuerpo[j + 1]]), u16::from_le_bytes([cuerpo[j + 2], cuerpo[j + 3]]) as usize)
                    } else {
                        (u16::from_be_bytes([cuerpo[j], cuerpo[j + 1]]), u16::from_be_bytes([cuerpo[j + 2], cuerpo[j + 3]]) as usize)
                    };
                    if codigo == 0 {
                        break;
                    }
                    if codigo == 9 && largo_op >= 1 && j + 4 < cuerpo.len() {
                        let v = cuerpo[j + 4];
                        resolucion = if v & 0x80 == 0 { 10f64.powi(-(v as i32)) } else { 2f64.powi(-((v & 0x7F) as i32)) };
                    }
                    j += 4 + largo_op.div_ceil(4) * 4;
                }
                resoluciones.push(resolucion);
            }
            6 if cuerpo.len() >= 20 => {
                let interfaz = u32_en(i + 8) as usize;
                let marca = ((u32_en(i + 12) as u64) << 32) | u32_en(i + 16) as u64;
                let capturado = u32_en(i + 20) as usize;
                if let Some(trama) = cuerpo.get(20..20 + capturado) {
                    let resolucion = resoluciones.get(interfaz).copied().unwrap_or(1e-6);
                    tramas.push((trama.to_vec(), marca as f64 * resolucion));
                }
            }
            3 if cuerpo.len() >= 4 => {
                let original = u32_en(i + 8) as usize;
                let trama = &cuerpo[4..(4 + original).min(cuerpo.len())];
                tramas.push((trama.to_vec(), 0.0));
            }
            _ => {}
        }
        i += largo;
    }
    Ok(tramas)
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn escribe_y_lee() {
        let ruta = std::env::temp_dir().join(format!("prueba-{}.pcapng", std::process::id()));
        let mut e = super::Escritor::crear(&ruta).unwrap();
        e.escribir(&[1, 2, 3, 4, 5], 1_700_000_000.25).unwrap();
        e.escribir(&[9; 64], 1_700_000_001.5).unwrap();
        e.cerrar().unwrap();
        let tramas = super::leer(&ruta).unwrap();
        assert_eq!(tramas.len(), 2);
        assert_eq!(tramas[0].0, vec![1, 2, 3, 4, 5]);
        assert!((tramas[1].1 - 1_700_000_001.5).abs() < 1e-6);
        std::fs::remove_file(ruta).ok();
    }

    #[test]
    fn la_captura_para_en_el_tope() {
        let ruta = std::env::temp_dir().join(format!("tope-{}.pcapng", std::process::id()));
        let mut e = super::Escritor::con_tope(&ruta, 1_000).unwrap();
        for i in 0..100 {
            e.escribir(&[7; 60], i as f64).unwrap();
        }
        e.cerrar().unwrap();
        let tramas = super::leer(&ruta).unwrap();
        assert_eq!(tramas.len(), 11, "hasta pasar los 1000 bytes (92 por trama), y el archivo sigue siendo válido");
        std::fs::remove_file(ruta).ok();
    }
}
