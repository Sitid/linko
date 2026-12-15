# Diseño de Linko: «plano técnico»

La ventana se lee como el rótulo de un plano o la hoja de datos de un equipo: hoja blanca, líneas negras finas,
esquinas rectas, nada de sombras y un solo color propio, el rojo, para lo que está pasando ahora. Lo importante va
en celdas con su rubro chico arriba, de corrido, sin cajas flotando. Reemplaza a la «calcomanía de taller» (15/12),
que el usuario sintió con cara de IA por lo redondeado y por el orden de siempre (franja, formulario, tarjeta
grande, más tarjetas, pestañas como píldoras). Salió de buscar el estilo suizo (grilla, letra de palo seco, un acento
rojo), Dieter Rams y las interfaces densas de herramientas técnicas.

## Colores (`src\ui\comun.rs`)

| Constante | Color | Para qué |
|---|---|---|
| `PAPEL` | #fafaf6 | fondo de la ventana (la hoja) |
| `PAPEL_OSCURO` | #eeede7 | el pie (barra de abajo), la mesa del rack, fondo del código |
| `RAYA` | #f1f0eb | filas alternadas |
| `LINEA` | #dcdad2 | la cuadrícula de la mesa del rack |
| `GRIS` | #e4e3dc | un control con el mouse encima |
| `BLANCO` | #ffffff | controles, recuadros, diálogos |
| `TINTA` | #111111 | texto, todas las líneas, el botón «Escuchar», un control apretado, la terminal |
| `TENUE` | #5c5c58 | los rubros de las celdas, instrucciones, pasos ya hechos |
| `ROJO` / `ROJO_SUAVE` | #d6001c / #fde0e3 | lo que pasa ahora: el paso actual, la pestaña elegida, «Terminar y guardar», la luz esperando el cable, la ficha marcada / selección |
| `AZUL_OSCURO` | #1435c8 | texto azul (uplink, foco, enlaces) |
| `LED` | #3dff7a | la luz de link |
| `VERDE` | #0b7a3a | texto de «identificado» |
| `AVISO` / `ERROR` | #9a4a00 / #c1121f | avisos y errores (texto) |

Significado que no cambia: tinta = esperando, azul = uplink, verde = identificado. Los colores de los grupos (los
elige el usuario en «Colores…» y van al Excel), el de cada VLAN, el logo y el dibujo del switch, la patchera y el
rack (son el equipo real) no son de este diseño.

## Logo (`logo.svg`, `logo.png`)

La ficha RJ45 de frente, dibujada como en un plano: líneas negras rectas sobre la hoja, la traba, los ocho contactos,
la bota escalonada y el cable derecho hasta el marco; a la izquierda, la cota del alto con sus flechas. La luz de enlace
es un cuadrado lleno en el rojo de la ventana. Marco cuadrado, sin esquinas redondas. `logo.png` (256 px) se saca del
SVG con Edge sin ventana (`msedge --headless --screenshot --window-size=256,256`); en el rótulo se muestra a 34 px. La
cota se pierde en el ícono de 16 px y queda como una línea gris: está bien, la ficha y el rojo se siguen leyendo.

## Letra

Bahnschrift, la DIN que trae Windows, en tres pesos de la misma fuente variable: normal (400) para el texto,
`media()` (600) para botones, pestañas y rubros, `negrita()` (700) para el nombre, los valores de las celdas y los
rótulos del dibujo. Los rubros y la regla de pasos van en mayúsculas espaciadas (`rubro()`, `mayusculas()`). Segoe UI
queda de respaldo; Cascadia Mono o Consolas para la consola. No se mete ninguna fuente en el `.exe`.

## Forma

- **Esquinas rectas** en todo: controles, recuadros, diálogos, menús, marcas sobre el switch.
- **Línea de tinta de 1 px**; 2 px solo el borde de los diálogos. Sin sombras (`Shadow::NONE`).
- **Mouse encima**: gris; **apretado**: negro con letra blanca. Los controles no crecen con el mouse.
- **Luces cuadradas** (`led()`), como las de un puerto. Las fichas «en vivo» llevan ■, no ●.

## Piezas

- **Rótulo** (`rotulo()` en `ui\mod.rs`, arriba, de borde a borde), tres filas armadas con `fila()`:
  1. el logo y «Linko» · la placa de red (con ↻ y la casilla de guardar al desconectar) · «Colores…» y «Ayuda» ·
     el botón `boton()`, que llena su celda: «Escuchar» en negro, «Terminar y guardar» en rojo;
  2. la lectura: LECTURA (la línea, en el color de su significado) · GRUPO (muestra de su color) · PUERTO · VLAN ·
     LINK (la luz y la velocidad; el reloj va en el rubro);
  3. la **regla de pasos**: seis celdas iguales, la del paso actual en rojo (`paso_actual()`: sin placa → 1, sin
     escuchar → 2, sin link → 3, esperando que hable → 4, ya habló → 5); con el mouse encima explica el paso.
- **Pestañas** (`solapa()`): solo texto; la elegida en negrita y subrayada en rojo.
- **Recuadro** (`tarjeta()`): blanco con línea de tinta. El puerto que anunció el switch, la configuración leída y la
  terminal (negra con letra papel).
- **Mesa del rack**: papel cuadriculado que acompaña al zoom (una línea cada 22 px como mínimo).

## Contraste

`comun::pruebas::los_colores_se_leen` revisa 4,5:1 (WCAG) para cada texto sobre su fondo, y que `tinta()` elija bien
el color del texto sobre los botones llenos (rojo, negro, blanco, también con el mouse encima).

## Ver la ventana sin abrirla

`src\ui\captura.rs` saca fotos de la ventana entera (sin pantalla: egui arma los triángulos y se pintan en la CPU):

```
set IDENTIFICAR_EQUIPO_CARPETA=<una copia de muestras\campo puesta como capturas\ adentro>
set CAPTURAS=<carpeta para las fotos>
cargo test --lib captura -- --ignored
```

Deja seis `.bmp`: esperando, identificado, rack, consola, ayuda y el diálogo de un puerto. Usá siempre una copia de
los datos: la ventana guarda su configuración en esa carpeta. Píxeles sueltos en la primera fila de la foto, sobre
algo lleno que toca el borde de arriba, son del pintado en la CPU, no de la ventana.
