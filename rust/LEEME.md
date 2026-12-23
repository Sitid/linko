# Linko (antes «Identificar equipo 2»)

El logo es `logo.svg` (la ficha RJ45 dibujada como plano, con su cota, y la luz de enlace como un cuadrado rojo); `logo.png` (256 px, sacado del SVG) es el ícono de la ventana.

La versión en Rust de **Identificar equipo**: la captura en la punta del cable, las pestañas **Switch** y **Rack** y sus
Excel. Lee y guarda los mismos archivos que la versión Python (`muestras\campo\switches`, `racks`, `sin_asignar.json`,
`lecturas.csv`, `identificar_equipo.json`), así que se puede usar una u otra sobre los mismos datos (de a una por vez).

El mapa de puertos (`mapa_red.py`) y Probar SNMP siguen en Python.

El aspecto de la ventana sigue `DESIGN.md` («plano técnico»: hoja blanca, líneas negras finas, esquinas rectas, sin
sombras y un solo rojo; arriba un rótulo con celdas y la regla de pasos); dice dónde está cada color y cada pieza
(`src\ui\comun.rs`: `estilo()`, `fila()`, `boton()`, `solapa()`, `tarjeta()`), qué no se toca (los colores de los grupos
y de las VLAN) y cómo sacar fotos de la ventana sin abrirla.

## Armar y probar

`construir.bat` arma, corre todas las pruebas y copia `Linko.exe` al proyecto (junto a `muestras`).

A mano:

```
set CARGO_TARGET_DIR=%LOCALAPPDATA%\identificar-equipo-target
cargo build
cargo test
```

**Antivirus:** en esta PC el antivirus borra los scripts de armado recién compilados (`build_script_build`) de algunas
librerías, y el perfil `release` los vuelve a generar: por eso se usa el perfil de prueba, con el código del programa
optimizado (`[profile.dev.package.identificar-equipo]`). Para un `.exe` release más chico hace falta una exclusión del
antivirus para `%LOCALAPPDATA%\identificar-equipo-target`. También por eso `calamine` y `rust_xlsxwriter` van en
versiones que usan `zip 2.2` (la `zip` 9 trae un script de armado que el antivirus borraba siempre).

## Pruebas

| Prueba | Qué verifica |
|---|---|
| `cargo test --lib` | Reglas, CSV como Python, base, analizador, pcapng, carpetas, modelo (una prueba por cada mejora) y los cortes de link |
| `tests/diferencial.rs` | Rust contra Python: 25 capturas sintéticas y una base ficticia dan **exactamente** el mismo resultado, campo por campo. Con variables de entorno, también una captura real y la base real de `muestras` |
| `tests/excel.rs` | Los Excel de switch, patchera y rack contra los de Python, celda por celda (texto, color, negrita, combinadas, impresión); y los racks de las plantillas, que Python no conoce: se guardan, se releen iguales y se exportan |
| `tests/ventana.rs` | Las pestañas Switch y Rack sin pantalla: clics, cable, Supr, arrastre, cuadro del puerto; el rack en 3D, el catálogo y deshacer; enchufar, plan de red, optimizar, armado y dar vuelta un equipo |
| `tests/captura_real.rs` | Con `CAPTURA_REAL=1`: 35 s escuchando una placa real con Npcap, sin transmitir |

Los casos de `pruebas/` los genera `python rust/pruebas/generar_casos.py` con el motor Python como referencia: si se
cambia algo del motor Python, se regeneran y Rust tiene que seguir dando lo mismo.

## Las mejoras de la revisión

| # | Mejora | Dónde |
|---|---|---|
| 1 | Un archivo de switch ilegible no le borra al rack el equipo ni sus cables; se muestra «no se pudo leer» | `modelo.rs` (`Rack::podar`, `Taller::cargar`), `ui/rack.rs` |
| 2 | Un guardado que falla avisa con un cartel y queda en rojo hasta que sale bien | `modelo.rs` (`registrar`), `ui/mod.rs` |
| 3 | Corregir un puerto cambia solo lo tocado; solo nombre, grupo o IP lo marcan «a mano» | `modelo.rs` (`Taller::poner`), `ui/mod.rs` |
| 4 | El respaldo de un rack eliminado conserva sus cables | `modelo.rs` (`eliminar_rack`) |
| 5 | Las lecturas van a «Sin asignar» si existe algún switch, aunque no se haya abierto la pestaña | `modelo.rs` (`mostrar`, `terminada`) |
| 6 | Renombrar un rack borra el archivo viejo solo si el nuevo se guardó | `modelo.rs` (`renombrar_rack`) |
| 7 | Los uplinks automáticos se rehacen desde los cables y no van a «Sin asignar» | `modelo.rs` (`sincronizar_uplinks`, `a_la_bandeja`) |
| 8 | Una sola copia abierta | `main.rs`, `red.rs` (`primera_copia`) |
| 9 | Los nombres que empiezan con «=» no se vuelven fórmula (Excel y `lecturas.csv`) | `excel.rs` (todo como texto), `carpetas.rs` (`sin_formula`) |
| 10 | Las pruebas viven en el proyecto | `tests/`, `pruebas/` |
| 11 | Las fichas de «Sin asignar» se corren con la rueda | `ui/switch.rs` |
| 12 | Cada respaldo `.borrado` lleva fecha y hora | `modelo.rs` (`respaldar`) |
| 13 | La ventana entra en el área libre de la pantalla | `ui/mod.rs` (`ejecutar`) |
| 14 | El rack conserva el desplazamiento al volver a la pestaña | `ui/rack.rs` |

Además: si la captura se corta (la placa deja de responder), la ventana lo avisa.

## Colores, consola y el puerto del switch (2.2)

- **Colores…** (arriba a la derecha): cambiar el color de cualquier grupo, sumar grupos propios, renombrarlos (los puertos que
  lo usan se actualizan) y volver a los colores de fábrica. Se guarda en `colores.json`, al lado de `switches`.
- **Pestaña «Consola»** (`consola.rs`, `ui/consola.rs`): terminal por el cable de consola (puerto COM, 9600 8N1 por defecto).
  El usuario entra con su usuario y clave (no se guardan); «Leer configuración» manda `show running-config` (o
  `display current-configuration` si el switch no lo entiende), pasa solo los «--More--», guarda el texto en
  `configuraciones\<switch>_<fecha>.txt` y lo carga en el switch que se elija. También abre una configuración guardada.
- **Configuración por puerto** (`config_switch.rs`): Aruba CX, Cisco/Hikvision, HPE Comware y 1920S (por interfaz) y
  Ruckus y ProCurve (por VLAN). En el switch: la VLAN sobre cada boca (número = acceso, T = troncal, off = apagado), el
  detalle al pasar el mouse, columnas en la lista y en el Excel (solo si hay configuración: sin ella el Excel queda igual).
- **Notebook en una boca cualquiera:** con «Escuchar», si el switch anuncia LLDP o CDP aparece un recuadro con el puerto,
  su descripción, VLAN sin etiqueta, VLANs, voz, velocidad negociada, PoE y la IP del switch. Si el switch está cargado con
  el mismo nombre: «Ver la boca» y «Guardar la VLAN en esa boca». No transmite nada: solo escucha lo que el switch anuncia.
- **Antes de guardar una configuración** se ve cuántos puertos y VLANs carga y se avisa (botón «Guardar igual») si: no
  entran interfaces (el switch real es más grande, otro switch del stack, dos interfaces en la misma boca), la
  configuración nombra otra cantidad de bocas que las cargadas, es de un switch con otro nombre, o la lectura terminó sin
  volver al prompt. Sin ningún puerto no deja guardar. Al corregir «Puertos» y «SFP» la configuración se reubica por el
  nombre de cada interfaz. Por LLDP se avisa si la boca cae en un SFP o no entra. La misma MAC en dos bocas se avisa.

## La ventana (2.1)

- Abre maximizada; F11 alterna pantalla completa. Recuerda la última pestaña.
- **Switch** y **patchera** con frente realista (`ui/dibujo.rs`): orejas con tornillos, placa con nombre y LEDs, bocas
  RJ45 con traba, contactos y LEDs de link y actividad, jaulas SFP, y la bota del cable con el color del grupo. Debajo, la
  lista de puertos ocupados (clic: marca el puerto; doble clic: lo abre).
- **Rack** en un lienzo con zoom: se ve entero al abrir y se reajusta con la ventana mientras no se toque el zoom.
  Ctrl + rueda acerca hacia el mouse, la rueda desplaza, arrastrar el fondo (o con el botón del medio) mueve; F ajusta,
  + y − acercan y alejan. Al arrastrar un equipo se marca la unidad donde va a quedar; los cables cuelgan, con sombra.
- **Varias ventanas:** «⧉ Switch en otra ventana» y «⧉ Rack en otra ventana», o la pestaña «Switch y Rack» lado a lado.
  Lo que se señala en una (equipo o puerto) se resalta en la otra; un clic en el rack lleva la vista del switch a ese equipo.

## El rack en 3D y el catálogo

- **Un solo modelo, dos vistas.** `plano.rs` pone todo en milímetros (dónde está cada boca, por dónde va cada cable y
  cuánto mide). La vista 3D (`ui/rack3d.rs`), los paneles (`ui/rack_paneles.rs`) y el Excel leen de ahí.
- **Sin motor 3D ni bibliotecas nuevas:** el rack son cajas, se ordenan de atrás hacia adelante (`en_orden`) y las pinta
  egui. El frente de cada equipo es el mismo dibujo del 2D (`ui/dibujo.rs`), puesto en perspectiva.
- **Catálogo** (`catalogo.rs`, `modelos.txt`): 1.021 modelos con marca, unidades, bocas, fondo, peso, consumo, fuentes y
  potencia que entregan. Los números son **aproximados**, escritos a mano y sin controlar contra las hojas de datos. Para
  sumar uno, una línea en `modelos.txt`, o «Modelo propio…» en la ventana (queda en los datos, no en el programa).
- **Cables:** las bocas de servidores, NAS, grabadores y UPS van atrás. El largo a pedir es el recorrido más 10 % y 5 cm,
  redondeado al largo que se consigue. La etiqueta (C001…) es el lugar en la lista: al sacar un cable se corren las demás.
- **Cablear solo…** (`plano::proponer`) propone y pregunta antes. No usa puertos con algo cargado.
- **Deshacer** (Ctrl+Z, Ctrl+Y) guarda los últimos 60 cambios del rack elegido, mientras el programa está abierto. No
  devuelve lo que se cambió en la pestaña «Switch».
- **Archivos:** el rack suma `altos` y `fondo`, y el equipo `modelo`, solo si hacen falta: un rack de antes se guarda
  igual que antes. La versión Python no conoce los equipos de varias unidades: esos racks, solo con la de Rust.
- **Excel:** tres hojas más al final (Largos, Materiales y Controles) y, si hay datos, Atrás, Corriente, VLANs, IP y Costos.
  Las primeras siguen iguales a las de Python.

## Diseñar el rack: corriente, red, orden y armado

| Módulo | Qué hace | Hasta dónde llega |
|---|---|---|
| `energia.rs` | Qué fuente va a qué toma, carga de cada PDU y UPS, calor a sacar | La carga supone los equipos al máximo; «si queda sola» es con la otra alimentación caída |
| `plan_red.rs` | VLAN, IP de gestión, nombres por patrón y el texto de configuración | Aruba CX, ProCurve, Cisco, Comware, Huawei, Ruckus, Junos, RouterOS y FortiOS; para lo demás, una planilla |
| `optimizar.rs` | Otro orden de los equipos que gaste menos cable, con cinco criterios | Prueba cambios de a uno: encuentra un buen orden, no necesariamente el mejor |
| `armado.rs` | Los pasos para instalar, en orden, con lo que ya se hizo | |
| `informe.rs` | El PDF: el rack de frente y de atrás, equipos, controles, cables, materiales y pasos | Escrito a mano, sin bibliotecas: una más podía traer un script de armado que el antivirus borra |

- **Atrás:** un equipo puede ir en los parantes de atrás, y dos cortos en la misma unidad, uno de cada lado; si se tocan
  en el medio, los controles lo avisan. Las PDU verticales van paradas a los costados y no ocupan unidades.
- **La configuración generada es un punto de partida.** No lleva claves ni políticas de firewall, los nombres de las
  interfaces salen de una regla por modelo y **nunca se probó en un equipo**. Linko no la manda a ningún lado. La prueba
  `lo_generado_se_lee_igual` revisa que el lector de configuraciones de Linko entienda lo mismo que se quiso escribir.
- **Precios:** no viene ninguno; los pone quien lo usa, en la moneda que elija, y el total dice cuántos faltan.
- **Archivos:** `precios.json`, `plan_red.json` y `modelos.json` (los propios) quedan al lado de `switches` y `racks`.

## Diferencias con la versión Python

- La marca de «una sola copia» la respeta solo la versión Rust: no abrir al mismo tiempo la Python sobre los mismos datos.
- El modo terminal es `Linko.exe --analizar <captura.pcapng> [--base <carpeta>] [--json]`.
- Las animaciones son de egui (a 60 cuadros por segundo), con el mismo diseño.
