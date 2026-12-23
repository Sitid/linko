<p align="center"><img src="rust/logo.svg" width="112" alt="Logo de Linko: una ficha RJ45 dibujada como plano"></p>

# Linko

Qué hay en la punta de un cable de red, y en qué puerto de qué switch y de qué rack va.

![La ventana de Linko: el rótulo con la lectura y la regla de pasos, un switch con un uplink en la boca 20 y el rack con sus cables](rust/portada.png)

Linko es un programa para Windows pensado para relevar una red cableada. Conectás el cable a la notebook (con un
inyector PoE si el equipo se alimenta por el cable) y Linko escucha lo que el equipo anuncia al arrancar: DHCP, ARP,
LLDP, CDP, mDNS, SSDP, SADP, ONVIF. Con eso dice qué es (cámara, access point, teléfono, reloj, impresora, PC…), de qué
fabricante, cómo se llama y qué IP tiene. Después lo ubicás en el puerto del switch y en el rack, y sale un Excel por
switch y por rack.

## Descargar

**[Descargar Linko 2.1.1 para Windows](https://github.com/Sitid/linko/releases/download/v2.1.1/Linko-2.1.1-windows-x64.exe)**
(`Linko-2.1.1-windows-x64.exe`, 38 MB) · [la última versión y las anteriores](https://github.com/Sitid/linko/releases)

- No se instala: se abre directo. Hace falta [Npcap](https://npcap.com/#download) para escuchar la placa de red.
- El ejecutable no está firmado: si Windows muestra «Windows protegió su PC», tocá «Más información» y después
  «Ejecutar de todas formas».
- Los datos se guardan en `Documentos\Identificar equipo`. La base de nombres arranca vacía: los exports van en la
  carpeta que abre «Abrir base».

## Qué hace

- **Identificar:** escucha la placa de red sin transmitir nada. Solo si el equipo no dice su IP se puede preguntar por
  ARP a las IPs de la base, a pedido o en automático. Al desconectar el cable guarda la lectura y espera el siguiente.
- **Base de nombres:** cruza la IP y la MAC con exports de Active Directory, DNS, DHCP y listados de cámaras (CSV o
  Excel) para ponerle nombre a cada equipo.
- **Switch:** el frente del switch con sus bocas; cada lectura se marca y se asigna a su puerto con un clic, con el
  color de su grupo.
- **Rack:** los equipos en el gabinete, en 3D (de frente, de atrás, de costado, todos los racks en la sala) o en 2D, con
  los cables entre bocas. Catálogo de unos 1.000 modelos por marca (Aruba, Cisco, Ubiquiti, MikroTik, Fortinet, Dell,
  APC…) y los que cargues, plantillas, montaje adelante y atrás, cableado automático, largo de cada cable y lista de
  materiales. Las medidas del catálogo son aproximadas: para comprar, mirá la hoja de datos del fabricante.
- **Corriente y calor:** qué fuente va a qué toma, con PDU verticales y dos alimentaciones; cuánto carga cada PDU y UPS, qué
  pasa si una se cae y cuánto calor hay que sacar.
- **Plan de red:** VLAN, direcciones de gestión, nombres por patrón y un texto de configuración por equipo como punto de
  partida. Hay que revisarlo antes de usarlo; Linko no lo manda a ningún lado.
- **Optimizar e instalar:** otro orden de los equipos que use menos cable, y el armado paso a paso con lo que ya se hizo.
- **Consola:** lee la configuración del switch por el cable de consola (COM) y la carga por puerto (VLAN, modo, voz,
  descripción). Aruba CX, Cisco, HPE Comware, 1920S, Ruckus y ProCurve. No guarda el usuario ni la clave.
- **El puerto por LLDP/CDP:** con la notebook en cualquier boca, muestra qué puerto es y su VLAN, velocidad y PoE,
  según lo que anuncia el switch.
- **Excel y PDF:** un Excel por switch y uno por rack, y el informe del rack en PDF. Los precios los ponés vos.

## Requisitos

- Windows 10 u 11.
- [Npcap](https://npcap.com/#download), para escuchar la placa de red.
- Para armarlo: [Rust](https://rustup.rs) (edition 2024).

## Armar y probar

```
cd rust
cargo build
cargo test
```

`rust/construir.bat` hace lo mismo y deja `Linko.exe` en la carpeta de arriba. El ejecutable queda en
`target/debug/Linko.exe` (perfil de prueba, con el código del programa optimizado; ver `rust/LEEME.md`).

La base de nombres se puede meter dentro del `.exe` al armarlo: `rust/build.rs` lee los exports de una carpeta
`muestras` al lado de `rust`. Esa carpeta no está en el repositorio; sin ella la base va vacía y se carga después.

## Qué hay en cada lado

| Dónde | Qué |
|---|---|
| `rust/src` | El programa: captura (`escucha.rs`, `npcap.rs`, `pcapng.rs`), análisis (`analizador.rs`, `reglas.rs`), base de nombres (`base.rs`), switches y racks (`modelo.rs`, `catalogo.rs`, `plano.rs`, `excel.rs`), diseño del rack (`energia.rs`, `plan_red.rs`, `optimizar.rs`, `armado.rs`, `informe.rs`), consola (`consola.rs`, `config_switch.rs`) y la ventana (`ui/`) |
| `rust/tests`, `rust/pruebas` | Las pruebas, con capturas sintéticas y una base ficticia |
| `rust/LEEME.md` | Cómo funciona por dentro y qué verifica cada prueba |
| `rust/DESIGN.md` | El diseño de la ventana («plano técnico») |
| `oui.csv` | La lista pública de fabricantes de la IEEE (OUI); va dentro del programa |

## Datos

Este repositorio no trae datos de ninguna red real. Las capturas de `rust/pruebas` son sintéticas, con IPs de ejemplo
y nombres inventados. Las pruebas que comparan contra la versión anterior en Python se saltean, porque esa versión no
está publicada.

## Licencia

MIT: ver [LICENSE](LICENSE).
