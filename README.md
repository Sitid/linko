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

**[Descargar Linko 2.0 para Windows](https://github.com/Sitid/linko/releases/download/v2.0/Linko-2.0-windows-x64.exe)**
(`Linko-2.0-windows-x64.exe`, 36 MB) · [la última versión y las anteriores](https://github.com/Sitid/linko/releases)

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
- **Rack:** los switches y patcheras en el gabinete, con los cables entre bocas, zoom y desplazamiento.
- **Consola:** lee la configuración del switch por el cable de consola (COM) y la carga por puerto (VLAN, modo, voz,
  descripción). Aruba CX, Cisco, HPE Comware, 1920S, Ruckus y ProCurve. No guarda el usuario ni la clave.
- **El puerto por LLDP/CDP:** con la notebook en cualquier boca, muestra qué puerto es y su VLAN, velocidad y PoE,
  según lo que anuncia el switch.
- **Excel:** uno por switch y uno por rack, listos para imprimir.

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
| `rust/src` | El programa: captura (`escucha.rs`, `npcap.rs`, `pcapng.rs`), análisis (`analizador.rs`, `reglas.rs`), base de nombres (`base.rs`), switches y racks (`modelo.rs`, `excel.rs`), consola (`consola.rs`, `config_switch.rs`) y la ventana (`ui/`) |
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
