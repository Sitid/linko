//! La configuración de un switch (`show running-config` / `display current-configuration`) → qué tiene cada puerto:
//! modo, VLAN, VLANs etiquetadas, voz, descripción, velocidad y si está apagado. Entiende los dos estilos que hay en la
//! red: por interfaz (Aruba CX, Cisco y Hikvision, HPE Comware, HPE 1920S) y por VLAN (Ruckus, HP ProCurve).

use crate::modelo::ConfigPuerto;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug)]
pub struct Leida {
    pub nombre: String,
    pub puertos: BTreeMap<i32, ConfigPuerto>,
    pub vlans: BTreeMap<u16, String>,
    /// interfaces físicas que no caen en ningún puerto del switch: tiene más puertos que los cargados, son de otro
    /// switch del stack, o dos interfaces caen en la misma boca
    pub sin_ubicar: Vec<String>,
    /// (bocas, bocas del módulo de subida) cuando la configuración las nombra todas (Aruba CX, Cisco, Comware,
    /// ProCurve): así se ve si el switch cargado tiene otro tamaño que el real
    pub tamano: Option<(u32, u32)>,
}

impl Leida {
    /// La boca de la interfaz, para cargarle sus datos. None (y queda en «no entran») si no hay boca o ya es de otra
    /// interfaz (FastEthernet0/1 y GigabitEthernet0/1). «ethernet 1/1/5» y «1/1/5» son la misma (Ruckus: la interfaz
    /// y la lista de la VLAN).
    fn tomar(&mut self, nombre: &str, cobre: u32, sfp: u32) -> Option<i32> {
        if let Some(p) = ubicar(nombre, cobre, sfp) {
            let c = self.puertos.entry(p).or_default();
            if c.interfaz.is_empty() {
                c.interfaz = nombre.trim().to_string();
            }
            if sin_ethe(&c.interfaz) == sin_ethe(nombre) {
                return Some(p);
            }
        }
        if fisica(nombre) && !self.sin_ubicar.iter().any(|x| sin_ethe(x) == sin_ethe(nombre)) {
            self.sin_ubicar.push(nombre.trim().to_string());
        }
        None
    }
}

/// Lo que conviene revisar antes de guardar la configuración en ese switch (vacío: coincide).
pub fn avisos(l: &Leida, switch: &str, cobre: u32, sfp: u32) -> Vec<String> {
    let mut v = Vec::new();
    if !l.nombre.is_empty() && !l.nombre.eq_ignore_ascii_case(switch.trim()) {
        v.push(format!("Es la configuración de «{}» y la vas a guardar en «{switch}».", l.nombre));
    }
    let corregir = "Corregí «Puertos» y «SFP» en la pestaña «Switch» antes de guardar: si no, las bocas que sobran o faltan caen en otro lugar.";
    if !l.sin_ubicar.is_empty() {
        let lista = l.sin_ubicar.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        let mas = if l.sin_ubicar.len() > 6 { "…" } else { "" };
        v.push(format!("No entran {} interfaces ({lista}{mas}) en {cobre} + {sfp} SFP: el switch real tiene más puertos, son de otro switch \
                        del stack, o dos interfaces caen en la misma boca. {corregir}", l.sin_ubicar.len()));
    } else if let Some((bocas, modulo)) = l.tamano.filter(|(b, m)| b + m != cobre + sfp) {
        v.push(format!("La configuración nombra {} bocas y «{switch}» está cargado con {cobre} + {sfp} SFP = {}. {corregir}",
                       bocas + modulo, cobre + sfp));
    }
    v
}

const NO_FISICAS: &[&str] = &["vlan", "loopback", "lag", "port-channel", "bridge-aggregation", "route-aggregation", "mgmt",
                              "management", "null", "tunnel", "ve ", "oob", "trk", "aux", "console", "nve", "vxlan"];

fn fisica(nombre: &str) -> bool {
    let bajo = nombre.trim().to_lowercase();
    !NO_FISICAS.iter().any(|x| bajo.starts_with(x)) && bajo.chars().any(|c| c.is_ascii_digit())
}

/// El puerto del switch (1..cobre; SFP: -1..-sfp) de un nombre de interfaz: `1/1/23`, `GigabitEthernet1/0/5`, `Gi1/1/2`,
/// `ethernet 1/2/1`, `25`, `A1`. Lo usan la configuración y el puerto que anuncia el switch por LLDP/CDP.
pub fn ubicar(nombre: &str, cobre: u32, sfp: u32) -> Option<i32> {
    if !fisica(nombre) || nombre.contains([':', '.']) {
        return None; // una MAC o una IP como «puerto» (LLDP)
    }
    let sin_tipo = sin_ethe(nombre);
    // con tipo delante (Gi, GigabitEthernet, Ten-GigabitEthernet…): estilo Cisco/Comware, donde 1/1/x es el módulo de subida
    let con_tipo = sin_tipo.starts_with(|c: char| c.is_ascii_alphabetic()) && sin_tipo.contains('/');
    let numeros: Vec<i64> = sin_tipo.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
    let &n = numeros.last()?;
    if numeros.len() == 3 && numeros[0] >= 2 {
        return None; // 2/1/5, GigabitEthernet2/0/5: otro switch del stack, no una boca de este
    }
    let letra_de_modulo = !sin_tipo.contains('/') && sin_tipo.starts_with(|c: char| c.is_ascii_alphabetic()); // ProCurve A1
    let modulo = letra_de_modulo || (numeros.len() == 3 && ((con_tipo && numeros[1] >= 1) || (!con_tipo && numeros[1] >= 2)));
    let (cobre, sfp) = (cobre as i64, sfp as i64);
    let p = if modulo { if n <= sfp { -n } else { return None } }
            else if n <= cobre { n }
            else if n - cobre <= sfp { -(n - cobre) }
            else { return None };
    (n >= 1).then_some(p as i32)
}

/// El nombre sin «ethernet» / «ethe» delante: «ethernet 1/1/5» y «1/1/5» son la misma interfaz.
fn sin_ethe(nombre: &str) -> String {
    nombre.trim().to_lowercase().trim_start_matches("ethernet").trim_start_matches("ethe").trim().to_string()
}

/// La boca de lo que anuncia el switch por LLDP/CDP: primero el puerto, si no la descripción; y el nombre con el que
/// se ubicó (se guarda como interfaz: con él se vuelve a ubicar si cambia el tamaño del switch). El Ruckus ICX
/// anuncia la MAC como puerto y «GigabitEthernet1/1/5» como descripción: ahí 1/1 es la base (no un módulo como en
/// Cisco), así que se ubica sin el tipo.
pub fn ubicar_anunciado(puerto: &str, descripcion: &str, modelo: &str, cobre: u32, sfp: u32) -> Option<(i32, String)> {
    let modelo = modelo.to_lowercase();
    let ruckus = ["icx", "ruckus", "fastiron", "brocade"].iter().any(|x| modelo.contains(x));
    let sin_tipo = |n: &str| if ruckus { n.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '-').to_string() } else { n.to_string() };
    [sin_tipo(puerto), sin_tipo(descripcion)].into_iter().find_map(|n| ubicar(&n, cobre, sfp).map(|p| (p, n)))
}

/// Saca de la copia guardada lo que viene después de «password», «secret», «community», «key»…: las claves no quedan
/// en disco (la lectura de los puertos usa el texto completo, en memoria).
pub fn sin_claves(texto: &str) -> String {
    // auth / priv: SNMPv3 de Ruckus y Cisco; cipher, simple y plain: Comware; securityname: la comunidad, en Comware.
    // También lo que termina en -key o -password (ntp authentication-key, super-user-password)
    const CLAVES: &[&str] = &["password", "passwd", "secret", "community", "key", "key-string", "psk", "psksecret", "passphrase", "priv-pass", "auth-pass",
                              "auth", "priv", "cipher", "ciphertext", "simple", "plain", "plaintext", "md5", "securityname"];
    texto.lines().map(|linea| {
        let sangria = &linea[..linea.len() - linea.trim_start().len()];
        let fichas: Vec<&str> = linea.split_whitespace().collect();
        let bajas: Vec<String> = fichas.iter().map(|f| f.to_lowercase()).collect();
        let es_clave = |f: &String| CLAVES.contains(&f.as_str()) || f.ends_with("-key") || f.ends_with("-password");
        // después de la dirección viene la comunidad, sin una palabra que la anuncie; en VRRP y HSRP, después de «authentication»
        let sin_anunciar = match bajas.first().map(String::as_str) {
            Some("snmp-server") if bajas.get(1).is_some_and(|x| x == "host") => Some(2),
            Some("vrrp" | "standby" | "glbp") => bajas.iter().position(|f| f == "authentication"),
            _ => None,
        };
        match bajas.iter().position(es_clave).into_iter().chain(sin_anunciar).min() {
            Some(i) if i + 1 < fichas.len() => format!("{sangria}{} (oculto)", fichas[..=i].join(" ")),
            _ => linea.to_string(),
        }
    }).collect::<Vec<_>>().join("\n")
}

/// «1 10 40 to 45», «1,10,40-45» → «1,10,40-45»; «all» → «todas».
fn lista_vlans(texto: &str) -> String {
    let t = texto.to_lowercase().replace(" to ", "-");
    t.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|x| match x {
        "all" => Some("todas"),
        "none" => Some("ninguna"), // no es lo mismo que no tener lista: un troncal sin lista lleva todas
        x if !x.is_empty() && x.chars().all(|c| c.is_ascii_digit() || c == '-') => Some(x),
        _ => None,
    }).collect::<Vec<_>>().join(",")
}

fn sumar_lista(destino: &mut String, nueva: &str) {
    if nueva.is_empty() {
        return;
    }
    if !destino.is_empty() {
        destino.push(',');
    }
    destino.push_str(nueva);
}

fn sin_comillas(t: &str) -> String {
    t.trim().trim_matches('"').trim_matches('\'').trim().to_string()
}

/// Los puertos de una línea «ethe 1/1/1 to 1/1/24 ethe 1/1/30» (Ruckus) o «1-12,A1-A2» (ProCurve).
fn puertos_de_lista(texto: &str) -> Vec<String> {
    let mut v = Vec::new();
    let fichas: Vec<&str> = texto.split_whitespace().filter(|x| !matches!(*x, "ethe" | "ethernet" | "e")).collect();
    if fichas.iter().any(|x| x.contains('/')) {
        let mut i = 0;
        while i < fichas.len() {
            let desde = fichas[i];
            match (fichas.get(i + 1), fichas.get(i + 2), desde.rfind('/')) {
                (Some(&"to"), Some(hasta), Some(corte)) => {
                    let a = desde[corte + 1..].parse::<u32>().unwrap_or(0);
                    let b = hasta.rsplit('/').next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
                    v.extend((a..=b.min(a + 200)).map(|n| format!("{}{n}", &desde[..=corte])));
                    i += 3;
                }
                _ => {
                    v.push(desde.to_string());
                    i += 1;
                }
            }
        }
        return v;
    }
    for parte in texto.split(|c: char| c == ',' || c.is_whitespace()).filter(|x| !x.is_empty()) {
        let letra: String = parte.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let resto = &parte[letra.len()..];
        match resto.split_once('-') {
            Some((a, b)) => {
                let b = b.trim_start_matches(|c: char| c.is_ascii_alphabetic());
                if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                    v.extend((a..=b.min(a + 200)).map(|n| format!("{letra}{n}")));
                }
            }
            None if !resto.is_empty() => v.push(parte.to_string()),
            None => {}
        }
    }
    v
}

enum Bloque {
    Nada,
    Interfaz(Option<i32>),
    Vlan(u16),
}

/// El número tal cual de una interfaz de este switch (+ boca, − módulo de subida), para ver cuántas nombra la configuración.
fn anotar(bocas: &mut BTreeSet<i32>, nombre: &str) {
    if let Some(n) = ubicar(nombre, 100_000, 100_000) {
        bocas.insert(n);
    }
}

pub fn leer(texto: &str, cobre: u32, sfp: u32) -> Leida {
    let mut l = Leida::default();
    let mut bocas = BTreeSet::new();
    let mut bloque = Bloque::Nada;
    for crudo in texto.lines() {
        let linea = crudo.trim_end();
        let t = linea.trim();
        if t.is_empty() {
            continue;
        }
        let bajo = t.to_lowercase();
        if matches!(t, "!" | "#" | "exit" | "quit") {
            bloque = Bloque::Nada;
            continue;
        }
        if !linea.starts_with([' ', '\t']) {
            bloque = Bloque::Nada;
            if bajo.starts_with("interface ") {
                let nombre = t[10..].trim();
                anotar(&mut bocas, nombre);
                bloque = Bloque::Interfaz(l.tomar(nombre, cobre, sfp));
            } else if let Some(resto) = bajo.strip_prefix("vlan ") {
                if let Ok(n) = resto.split_whitespace().next().unwrap_or("").parse::<u16>() {
                    // Ruckus: «vlan 10 name DATOS by port»
                    if let Some(i) = bajo.find(" name ") {
                        let nombre = t[i + 6..].trim();
                        l.vlans.insert(n, sin_comillas(nombre.strip_suffix("by port").unwrap_or(nombre)));
                    }
                    bloque = Bloque::Vlan(n);
                }
            } else if let Some(x) = ["hostname ", "sysname "].iter().find(|x| bajo.starts_with(**x)) {
                l.nombre = sin_comillas(&t[x.len()..]);
            }
            continue;
        }
        if bajo.starts_with("sysname ") {
            l.nombre = sin_comillas(&t[8..]); // Comware lo pone con sangría
            continue;
        }
        match bloque {
            Bloque::Nada | Bloque::Interfaz(None) => {}
            Bloque::Vlan(n) => {
                let lista = bajo.strip_prefix("untagged ").map(|r| (false, r)).or_else(|| bajo.strip_prefix("tagged ").map(|r| (true, r)));
                if bajo.starts_with("name ") {
                    l.vlans.insert(n, sin_comillas(&t[5..]));
                } else if let Some((etiquetada, resto)) = lista {
                    for nombre in puertos_de_lista(resto) {
                        anotar(&mut bocas, &nombre);
                        let Some(p) = l.tomar(&nombre, cobre, sfp) else { continue }; // queda en «no entran», no se mezcla
                        let c = l.puertos.entry(p).or_default();
                        if etiquetada {
                            sumar_lista(&mut c.etiquetadas, &n.to_string());
                            c.modo = "troncal".into();
                        } else {
                            c.vlan = Some(n);
                        }
                    }
                }
            }
            Bloque::Interfaz(Some(p)) => {
                let c = l.puertos.entry(p).or_default();
                let numero = || bajo.split_whitespace().last().and_then(|n| n.parse::<u16>().ok());
                let empieza = |lista: &[&str]| lista.iter().find(|x| bajo.starts_with(**x)).map(|x| x.len());
                if let Some(n) = empieza(&["description ", "port-name ", "name "]) {
                    c.descripcion = sin_comillas(&t[n..]);
                } else if bajo == "shutdown" || bajo == "disable" {
                    c.apagado = true;
                } else if bajo == "no shutdown" || bajo == "enable" {
                    c.apagado = false;
                } else if empieza(&["vlan access ", "switchport access vlan ", "port access vlan "]).is_some() {
                    c.vlan = numero();
                    if c.modo.is_empty() {
                        c.modo = "acceso".into();
                    }
                } else if empieza(&["vlan trunk native ", "switchport trunk native vlan ", "port trunk pvid vlan ", "port hybrid pvid vlan ",
                                    "vlan pvid ", "dual-mode "]).is_some() {
                    c.vlan = numero();
                } else if let Some(n) = empieza(&["vlan trunk allowed ", "switchport trunk allowed vlan add ", "switchport trunk allowed vlan ",
                                                  "port trunk permit vlan ", "vlan tagging "]) {
                    sumar_lista(&mut c.etiquetadas, &lista_vlans(&bajo[n..]));
                    c.modo = "troncal".into();
                } else if let Some(lista) = bajo.strip_prefix("port hybrid vlan ").and_then(|r| r.strip_suffix(" tagged")) {
                    sumar_lista(&mut c.etiquetadas, &lista_vlans(lista));
                } else if let Some(m) = bajo.strip_prefix("switchport mode ").or_else(|| bajo.strip_prefix("port link-type ")) {
                    c.modo = match m.trim() { "access" => "acceso", "trunk" => "troncal", "hybrid" => "híbrido", otro => otro }.to_string();
                } else if empieza(&["switchport voice vlan ", "voice-vlan "]).is_some() {
                    c.voz = numero();
                } else if let Some(n) = empieza(&["speed-duplex ", "speed ", "duplex "]) {
                    if !c.velocidad.is_empty() {
                        c.velocidad.push(' ');
                    }
                    c.velocidad.push_str(t[n..].trim());
                }
            }
        }
    }
    for c in l.puertos.values_mut() {
        if c.modo.is_empty() && c.vlan.is_some() {
            c.modo = if c.etiquetadas.is_empty() { "acceso" } else { "troncal" }.into();
        }
    }
    // si nombra todas las bocas (1..N sin huecos), N es el tamaño del switch real
    let base = bocas.last().copied().filter(|n| *n > 0).unwrap_or(0);
    let modulo = bocas.first().copied().filter(|n| *n < 0).map_or(0, |n| -n);
    if base > 0 && (1..=base).all(|n| bocas.contains(&n)) && (1..=modulo).all(|n| bocas.contains(&-n)) {
        l.tamano = Some((base as u32, modulo as u32));
    }
    l
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ubica_los_nombres_de_cada_marca() {
        assert_eq!(ubicar("1/1/23", 48, 4), Some(23)); // Aruba CX
        assert_eq!(ubicar("1/1/49", 48, 4), Some(-1));
        assert_eq!(ubicar("GigabitEthernet1/0/5", 24, 4), Some(5)); // Cisco, Comware
        assert_eq!(ubicar("Gi1/1/2", 24, 4), Some(-2)); // módulo de subida Cisco
        assert_eq!(ubicar("GigabitEthernet1/0/26", 24, 4), Some(-2)); // HPE 1920: SFP 25-28
        assert_eq!(ubicar("ethernet 1/2/1", 24, 4), Some(-1)); // Ruckus
        assert_eq!(ubicar("A1", 24, 4), Some(-1)); // ProCurve
        assert_eq!(ubicar("25", 24, 4), Some(-1));
        assert_eq!(ubicar("vlan 10", 24, 4), None);
        assert_eq!(ubicar("lag 1", 24, 4), None);
        assert_eq!(ubicar("1/1/60", 48, 4), None);
        // revisión 1: el Ruckus anuncia la MAC como puerto y «GigabitEthernet1/1/5» como descripción
        assert_eq!(ubicar_anunciado("aa:bb:cc:dd:ee:ff", "GigabitEthernet1/1/5", "Ruckus ICX7150-48P, IronWare", 48, 4),
                   Some((5, "1/1/5".to_string())));
        let boca = |p: &str, d: &str, m: &str, c: u32| ubicar_anunciado(p, d, m, c, 4).map(|x| x.0);
        assert_eq!(boca("aa:bb:cc:dd:ee:ff", "GigabitEthernet1/2/1", "Ruckus ICX7150-48P", 48), Some(-1));
        assert_eq!(boca("Gi1/1/1", "", "Cisco IOS", 24), Some(-1));
        assert_eq!(boca("1/1/23", "CAMARA 3", "Aruba JL678A", 48), Some(23));
        assert_eq!(boca("2/1/5", "", "Aruba JL678A", 48), None); // otro switch del stack (auditoría 5)
        assert_eq!(lista_vlans("all"), "todas"); // revisión 6
    }

    #[test]
    fn el_tamano_equivocado_y_los_stacks_se_avisan() {
        let aruba = |hasta: u32| (1..=hasta).map(|n| format!("interface 1/1/{n}\n    vlan access 10\n")).collect::<String>();
        // un 24 + 4 real cargado como 48 + 4: todo entra, pero sobran bocas
        let l = leer(&aruba(28), 48, 4);
        assert_eq!((l.tamano, l.sin_ubicar.len()), (Some((28, 0)), 0));
        assert_eq!(avisos(&l, "SW", 48, 4).len(), 1);
        assert!(avisos(&leer(&aruba(28), 24, 4), "SW", 24, 4).is_empty());
        // un 48 + 4 real cargado como 24 + 4: 24 no entran
        let l = leer(&aruba(52), 24, 4);
        assert_eq!(l.sin_ubicar.len(), 24);
        assert!(avisos(&l, "SW", 24, 4)[0].starts_with("No entran 24"));
        // Ruckus (por VLAN) de 48 en 24 + 4: lo que no entra se avisa, y la 1/1/25 y la 1/2/1 no se mezclan en el SFP 1
        let ruckus = "vlan 10 by port\n untagged ethe 1/1/1 to 1/1/48\n tagged ethe 1/2/1\n!\nvlan 20 by port\n untagged ethe 2/1/5\n!\n";
        let l = leer(ruckus, 24, 4);
        assert_eq!(l.sin_ubicar.len(), 20 + 1 + 1, "1/1/29..48, 1/2/1 y 2/1/5: {:?}", l.sin_ubicar);
        assert_eq!((l.puertos[&-1].interfaz.as_str(), l.puertos[&-1].etiquetadas.as_str()), ("1/1/25", ""));
        assert_eq!(l.puertos[&5].vlan, Some(10), "el 2/1/5 es de otro switch del stack: no pisa la boca 5");
        // la configuración de otro switch
        let l = leer("hostname SW-A\ninterface 1/1/1\n vlan access 10\n", 24, 4);
        assert!(avisos(&l, "sw-a", 24, 4).iter().all(|a| !a.contains("Es la configuración")));
        assert!(avisos(&l, "SW-B", 24, 4)[0].contains("«SW-A»"));
    }

    #[test]
    fn al_corregir_el_tamano_la_configuracion_se_reubica() {
        use crate::modelo::{Switch, SWITCH_T};
        let t: String = (1..=28).map(|n| format!("interface 1/1/{n}\n    vlan access 10\n")).collect();
        let mut sw = Switch::nuevo("SW", 48, 4, SWITCH_T);
        sw.config = leer(&t, 48, 4).puertos; // cargado con el tamaño equivocado: los SFP reales quedaron en 25..28
        sw.redimensionar(24, 4);
        assert_eq!(sw.config.len(), 28);
        assert_eq!(sw.config[&-1].interfaz, "1/1/25");
        assert!(!sw.config.contains_key(&25));
    }

    #[test]
    fn dos_interfaces_en_la_misma_boca_no_se_mezclan() {
        let t = "interface FastEthernet0/1\n description PC\n switchport access vlan 10\n!\ninterface GigabitEthernet0/1\n description UPLINK\n \
                 switchport mode trunk\n!\n";
        let l = leer(t, 24, 2);
        let p1 = &l.puertos[&1];
        assert_eq!((p1.interfaz.as_str(), p1.descripcion.as_str(), p1.modo.as_str()), ("FastEthernet0/1", "PC", "acceso"));
        assert_eq!(l.sin_ubicar, ["GigabitEthernet0/1"]);
    }

    #[test]
    fn la_copia_guardada_no_lleva_claves() {
        let t = "snmp-server community publica123 ro\nuser admin group administrators password ciphertext AQBapXYZ\n\
                 radius-server host 10.0.0.1 key clave\n    description Sala key\ninterface 1/1/1\n    vlan access 10";
        assert_eq!(sin_claves(t), "snmp-server community (oculto)\nuser admin group administrators password (oculto)\n\
                                   radius-server host 10.0.0.1 key (oculto)\n    description Sala key\ninterface 1/1/1\n    vlan access 10");
        // auditoría 1: SNMPv3 de Ruckus, la clave de enable de Ruckus y el usuario SNMPv3 de Comware
        for linea in ["snmp-server user inventario grupo v3 encrypted auth sha 2a0bXYZ priv encrypted aes 2c1dXYZ",
                      "enable super-user-password 8 $1$abcXYZ",
                      " snmp-agent usm-user v3 inventario grupo cipher authentication-mode sha $c$3$XYZ privacy-mode aes128 $c$3$XYZ"] {
            assert!(!sin_claves(linea).contains("XYZ"), "{}", sin_claves(linea));
        }
        // las que no anuncia una palabra de la lista, o la anuncia una más larga
        for linea in ["snmp-server host 10.0.0.9 version 2c XYZ", "snmp-server host 10.0.0.9 XYZ", "snmp-server host 10.0.0.9 community XYZ",
                      "snmp-agent target-host trap address udp-domain 10.0.0.9 params securityname XYZ v2c",
                      "ntp authentication-key 1 md5 XYZ", " ip ospf message-digest-key 1 md5 XYZ", " ip ospf authentication-key XYZ",
                      " vrrp 1 authentication XYZ", " standby 1 authentication XYZ", " vrrp vrid 1 authentication-mode simple plain XYZ",
                      "set system login user x authentication encrypted-password \"XYZ\"", "set passwd ENC XYZ"] {
            assert!(!sin_claves(linea).contains("XYZ"), "{}", sin_claves(linea));
        }
        let queda = "aaa authentication login default group radius local\nservice password-encryption\nsnmp-server host 10.0.0.9\nvrrp 1 priority 110";
        assert_eq!(sin_claves(queda), queda, "lo que no es una clave se sigue leyendo");
    }

    #[test]
    fn aruba_cx_por_interfaz() {
        let t = "hostname SW-EJEMPLO\nvlan 10\n    name DATOS\ninterface 1/1/5\n    no shutdown\n    description CAMARA 3\n    vlan access 10\n\
                 interface 1/1/49\n    no shutdown\n    vlan trunk native 10\n    vlan trunk allowed 1,10,40,45\ninterface 1/1/7\n    shutdown\n\
                 interface vlan 10\n    ip address 10.0.0.2/24\ninterface 1/1/60\n    no shutdown\n";
        let l = leer(t, 48, 4);
        assert_eq!(l.nombre, "SW-EJEMPLO");
        assert_eq!(l.vlans.get(&10).map(String::as_str), Some("DATOS"));
        let p5 = &l.puertos[&5];
        assert_eq!((p5.modo.as_str(), p5.vlan, p5.descripcion.as_str(), p5.apagado, p5.interfaz.as_str()),
                   ("acceso", Some(10), "CAMARA 3", false, "1/1/5"));
        let p49 = &l.puertos[&-1];
        assert_eq!((p49.modo.as_str(), p49.vlan, p49.etiquetadas.as_str()), ("troncal", Some(10), "1,10,40,45"));
        assert!(l.puertos[&7].apagado);
        assert_eq!(l.sin_ubicar, ["1/1/60"]);
    }

    #[test]
    fn cisco_y_comware() {
        let cisco = "hostname SW1\n!\ninterface GigabitEthernet1/0/3\n description PC Juan\n switchport mode access\n switchport access vlan 20\n \
                     switchport voice vlan 45\n speed 100\n duplex full\n!\ninterface GigabitEthernet1/1/1\n switchport mode trunk\n \
                     switchport trunk allowed vlan 1,20\n switchport trunk allowed vlan add 45\n!\n";
        let l = leer(cisco, 24, 4);
        let p3 = &l.puertos[&3];
        assert_eq!((p3.vlan, p3.voz, p3.velocidad.as_str(), p3.modo.as_str()), (Some(20), Some(45), "100 full", "acceso"));
        assert_eq!(l.puertos[&-1].etiquetadas, "1,20,45");
        let comware = "#\n sysname SW-1920\n#\ninterface GigabitEthernet1/0/8\n port access vlan 30\n#\ninterface GigabitEthernet1/0/28\n \
                       port link-type trunk\n port trunk permit vlan 1 30 to 32\n port trunk pvid vlan 30\n#\n";
        let l = leer(comware, 24, 4);
        assert_eq!(l.nombre, "SW-1920");
        assert_eq!(l.puertos[&8].vlan, Some(30));
        let p = &l.puertos[&-4];
        assert_eq!((p.modo.as_str(), p.vlan, p.etiquetadas.as_str()), ("troncal", Some(30), "1,30-32"));
    }

    #[test]
    fn ruckus_y_procurve_por_vlan() {
        let ruckus = "vlan 1 name DEFAULT-VLAN by port\n!\nvlan 10 name CCTV by port\n tagged ethe 1/2/1 to 1/2/2\n untagged ethe 1/1/1 to 1/1/3 ethe 1/1/9\n!\n\
                      interface ethernet 1/1/2\n port-name Camara puerta\n disable\n!\n";
        let l = leer(ruckus, 24, 4);
        assert_eq!(l.vlans[&10], "CCTV");
        assert_eq!([1, 2, 3, 9].map(|p| l.puertos[&p].vlan), [Some(10); 4]);
        assert_eq!(l.puertos[&2].descripcion, "Camara puerta");
        assert!(l.puertos[&2].apagado);
        assert_eq!((l.puertos[&-1].etiquetadas.as_str(), l.puertos[&-2].modo.as_str()), ("10", "troncal"));
        let procurve = "hostname \"HP-2530\"\nvlan 20\n   name \"VOZ\"\n   untagged 1-4,A1\n   tagged 25-26\n   exit\n";
        let l = leer(procurve, 24, 4);
        assert_eq!(l.nombre, "HP-2530");
        assert_eq!(l.vlans[&20], "VOZ");
        assert_eq!([1, 4, -1].map(|p| l.puertos[&p].vlan), [Some(20); 3]);
        assert_eq!(l.puertos[&-2].etiquetadas, "20");
    }
}
