//! El rack en 3D, sin GPU propia: cada equipo es una caja en milímetros (`plano`) y su frente es el mismo dibujo que en
//! 2D (`dibujo`), hecho en una lámina plana y proyectado vértice por vértice. Como todo son cajas que no se pisan, se
//! pinta de atrás hacia adelante (`en_orden`) y no hace falta un buffer de profundidad.
//!
//! La cámara mira siempre al centro desde la misma distancia, afuera de la escena: acercar agranda la imagen, no mueve
//! la cámara. Así nada queda detrás de ella y no hay que recortar.

use super::comun::*;
use super::dibujo;
use super::rack::Escena;
use crate::modelo::*;
use crate::plano::{self, ADELANTE, ANCHO_CUERPO, ANCHO_FRENTE, CHAPA, P3, U};
use egui::epaint::{Mesh, Primitive};
use egui::{Align2, Color32, Id, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use std::collections::HashMap;

/// El gabinete por fuera, en mm: medio ancho, la base y el techo.
const MEDIO: f32 = 300.0;
const BASE: f32 = 60.0;
const TECHO: f32 = 40.0;
/// De centro a centro de dos racks, uno al lado del otro.
const PASO_RACKS: f32 = 720.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camara {
    /// alrededor del rack, en radianes: 0 de frente, positivo hacia la derecha
    pub giro: f32,
    /// hacia arriba, en radianes: 0 a la altura del centro
    pub altura: f32,
    /// píxeles por mm en el centro
    pub zoom: f32,
    pub corrido: Vec2,
}

/// Las vistas de los botones: (nombre, giro, altura).
pub const VISTAS: [(&str, f32, f32); 5] = [("Iso", 0.62, 0.36), ("Frente", 0.0, 0.0), ("Atrás", std::f32::consts::PI, 0.0),
                                           ("Costado", std::f32::consts::FRAC_PI_2, 0.0), ("Arriba", 0.0, 1.45)];

impl Camara {
    /// La cámara en ese ángulo, con toda la escena a la vista.
    pub fn que_entre(giro: f32, altura: f32, area: Rect, racks: &[(&Rack, f32)]) -> Camara {
        let c = Camara { giro, altura, zoom: 1.0, corrido: Vec2::ZERO };
        let ojo = Ojo::new(c, area, racks);
        let (min, max) = limites(racks);
        // con lugar para las cotas: a la izquierda y abajo
        let (min, max) = ([min[0] - 95.0, min[1] - 40.0, min[2]], [max[0] + 60.0, max[1], max[2] + 60.0]);
        let r = Rect::from_points(&esquinas(min, max).map(|p| ojo.ver(p)));
        let zoom = (area.width() * 0.96 / r.width()).min(area.height() * 0.95 / r.height()).max(0.01);
        Camara { zoom, corrido: (area.center() - r.center()) * zoom, ..c }
    }

    pub fn acercar(&mut self, factor: f32, punto: Pos2, area: Rect) {
        let zoom = (self.zoom * factor).clamp(0.02, 12.0);
        let desde = punto - area.center();
        self.corrido = desde - (desde - self.corrido) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    pub fn hacia(self, meta: Camara, t: f32) -> Camara {
        let mezcla = |a: f32, b: f32| a + (b - a) * t;
        let c = Camara { giro: mezcla(self.giro, meta.giro), altura: mezcla(self.altura, meta.altura), zoom: mezcla(self.zoom, meta.zoom),
                         corrido: self.corrido + (meta.corrido - self.corrido) * t };
        let cerca = (c.giro - meta.giro).abs() < 1e-3 && (c.altura - meta.altura).abs() < 1e-3
            && (c.zoom / meta.zoom - 1.0).abs() < 1e-3 && (c.corrido - meta.corrido).length() < 0.3;
        if cerca { meta } else { c }
    }
}

fn punto(a: P3, b: P3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Las ocho esquinas de una caja.
fn esquinas(min: P3, max: P3) -> [P3; 8] {
    std::array::from_fn(|i| std::array::from_fn(|k| if i >> k & 1 == 1 { max[k] } else { min[k] }))
}

fn alto_de(r: &Rack) -> f32 {
    r.unidades as f32 * U
}

/// La caja que ocupan todos los racks.
fn limites(racks: &[(&Rack, f32)]) -> (P3, P3) {
    let (mut min, mut max) = ([-MEDIO, -BASE, 0.0], [MEDIO, 0.0, ADELANTE]);
    for (r, dx) in racks {
        min = [min[0].min(dx - MEDIO), -BASE, min[2].min(ADELANTE - r.fondo as f32)];
        max = [max[0].max(dx + MEDIO), max[1].max(alto_de(r) + TECHO), ADELANTE];
    }
    (min, max)
}

struct Ojo {
    pos: P3,
    derecha: P3,
    arriba: P3,
    adelante: P3,
    distancia: f32,
    zoom: f32,
    centro: Pos2,
}

impl Ojo {
    fn new(c: Camara, area: Rect, racks: &[(&Rack, f32)]) -> Ojo {
        let (min, max) = limites(racks);
        let medio: P3 = std::array::from_fn(|k| (min[k] + max[k]) / 2.0);
        let radio = (0..3).map(|k| (max[k] - min[k]).powi(2)).sum::<f32>().sqrt() / 2.0;
        let distancia = radio * 4.5;
        let ((sg, cg), (sa, ca)) = (c.giro.sin_cos(), c.altura.sin_cos());
        let hacia: P3 = [sg * ca, sa, cg * ca];
        Ojo { pos: std::array::from_fn(|k| medio[k] + hacia[k] * distancia), derecha: [cg, 0.0, -sg], arriba: [-sg * sa, ca, -cg * sa],
              adelante: hacia.map(|x| -x), distancia, zoom: c.zoom, centro: area.center() + c.corrido }
    }

    /// Mirando casi derecho para abajo el techo se saca, así se ve lo que hay adentro.
    fn de_arriba(&self) -> bool {
        self.adelante[1] < -0.85
    }

    fn ver(&self, p: P3) -> Pos2 {
        let r = std::array::from_fn(|k| p[k] - self.pos[k]);
        let e = self.zoom * self.distancia / punto(r, self.adelante);
        self.centro + Vec2::new(punto(r, self.derecha) * e, -punto(r, self.arriba) * e)
    }
}

/// Si la caja `a` puede tapar a la `b`: no, cuando un plano las separa y el ojo está del lado de `b`.
fn puede_tapar(a: &(P3, P3), b: &(P3, P3), ojo: P3) -> bool {
    const PEGADAS: f32 = 0.5;
    !(0..3).any(|k| (a.1[k] <= b.0[k] + PEGADAS && ojo[k] >= a.1[k]) || (b.1[k] <= a.0[k] + PEGADAS && ojo[k] <= a.0[k]))
}

/// En qué orden pintar las cajas para que cada una tape a las que tiene detrás.
fn en_orden(cajas: &[(P3, P3)], ojo: P3) -> Vec<usize> {
    let n = cajas.len();
    let mut detras = vec![0usize; n]; // cuántas tienen que ir antes
    let mut delante: Vec<Vec<usize>> = vec![vec![]; n];
    for i in 0..n {
        for j in i + 1..n {
            let (ij, ji) = (puede_tapar(&cajas[i], &cajas[j], ojo), puede_tapar(&cajas[j], &cajas[i], ojo));
            if ij != ji {
                let (antes, despues) = if ij { (j, i) } else { (i, j) };
                delante[antes].push(despues);
                detras[despues] += 1;
            }
        }
    }
    let mut falta: Vec<usize> = (0..n).collect();
    let mut orden = Vec::with_capacity(n);
    // si hubiera un ciclo, sale la que menos tiene atrás: se ve algo mal pintado, pero no se cuelga
    while let Some(k) = (0..falta.len()).min_by_key(|k| detras[falta[*k]]) {
        let i = falta.remove(k);
        for j in &delante[i] {
            detras[*j] = detras[*j].saturating_sub(1);
        }
        orden.push(i);
    }
    orden
}

/// Un dibujo plano pasado a triángulos, con las letras incluidas, listo para proyectar.
fn lamina(ctx: &egui::Context, dibujar: impl FnOnce(&Painter)) -> Vec<Mesh> {
    let capa = LayerId::new(Order::Background, Id::unique("rack3d-lamina"));
    dibujar(&Painter::new(ctx.clone(), capa, Rect::EVERYTHING));
    let formas = ctx.graphics_mut(|g| std::mem::take(g.entry(capa)));
    ctx.tessellate(formas.all_entries().cloned().collect(), ctx.pixels_per_point()).into_iter()
        .filter_map(|c| match c.primitive { Primitive::Mesh(m) => Some(m), _ => None }).collect()
}

/// Dónde cae una lámina en el espacio: su esquina de arriba a la izquierda y cuánto avanza en mm por punto de lámina.
#[derive(Clone, Copy)]
struct Hoja {
    origen: P3,
    dx: f32,
    dy: f32,
}

impl Hoja {
    /// Sobre el frente (5) o la cara de atrás (4) de una caja, vista desde afuera; `paso`: mm por punto.
    fn en_cara(k: usize, min: P3, max: P3, paso: f32) -> Hoja {
        if k == 5 { Hoja { origen: [min[0], max[1], max[2]], dx: paso, dy: paso } } else { Hoja { origen: [max[0], max[1], min[2]], dx: -paso, dy: paso } }
    }

    fn lugar(&self, p: Pos2) -> P3 {
        [self.origen[0] + p.x * self.dx, self.origen[1] - p.y * self.dy, self.origen[2]]
    }

    fn cuadro(&self, r: Rect) -> [P3; 4] {
        [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|p| self.lugar(p))
    }

    fn pegar(&self, p: &Painter, ojo: &Ojo, mallas: Vec<Mesh>) {
        for mut m in mallas {
            for v in &mut m.vertices {
                v.pos = ojo.ver(self.lugar(v.pos));
            }
            p.add(Shape::mesh(m));
        }
    }
}

enum Que<'a> {
    Chapa(Color32),
    /// un parante de adelante, con los números de las unidades
    Numeros(Color32),
    Equipo(&'a str, Option<&'a Switch>),
    /// una PDU parada al costado
    Vertical(&'a str, &'a Switch),
    /// un tramo de `tendidos`
    Cable(usize, Vec<P3>),
}

/// Un cable puesto en el rack: de datos o de corriente, su número en la lista, su color y su recorrido.
struct Tendido {
    corriente: bool,
    n: usize,
    color: Color32,
    puntos: Vec<P3>,
}

pub struct Resaltado<'a> {
    pub equipo: Option<&'a str>,
    pub cable: Option<usize>,
    pub corriente: Option<usize>,
    pub sin_datos: bool,
    pub sin_corriente: bool,
    pub origen: Option<&'a (String, i32)>,
    pub foco: Option<&'a (String, Option<i32>)>,
    pub unidad: Option<u32>,
}

/// Una cara de una caja: la proyecta, la pinta con la luz de su lado y la devuelve.
fn cara(p: &Painter, ojo: &Ojo, puntos: [P3; 4], color: Color32, luz: f32, borde: Color32) -> Vec<Pos2> {
    let v: Vec<Pos2> = puntos.iter().map(|q| ojo.ver(*q)).collect();
    // vista de canto es una línea, y el suavizado de egui le saca puntas a los costados
    let doble = (0..4).map(|i| v[i].x * v[(i + 1) % 4].y - v[i].y * v[(i + 1) % 4].x).sum::<f32>().abs();
    if doble / 2.0 < Rect::from_points(&v).size().max_elem() * 0.75 {
        return v;
    }
    p.add(Shape::convex_polygon(v.clone(), mezclar(Color32::BLACK, color, luz), Stroke::new(1.0, borde)));
    v
}

/// Las caras de una caja que ve el ojo: (cuál, sus cuatro esquinas, cuánta luz le da). 0 y 1: costados; 2 y 3: abajo y
/// arriba; 4: atrás; 5: el frente.
fn caras(min: P3, max: P3, ojo: P3) -> impl Iterator<Item = (usize, [P3; 4], f32)> {
    const LUZ: [f32; 6] = [0.62, 0.74, 0.35, 1.0, 0.55, 0.88];
    (0..6).filter(move |i| { let k = i / 2; if i % 2 == 0 { ojo[k] < min[k] } else { ojo[k] > max[k] } }).map(move |i| {
        let (k, lado) = (i / 2, if i % 2 == 0 { min } else { max });
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        let mut q = [[0.0; 3]; 4];
        for (n, (x, y)) in [(min, min), (max, min), (max, max), (min, max)].into_iter().enumerate() {
            q[n][k] = lado[k];
            q[n][a] = x[a];
            q[n][b] = y[b];
        }
        (i, q, LUZ[i])
    })
}

/// Redondea las esquinas de un recorrido (Chaikin): los cables no doblan en ángulo recto.
fn redondear(puntos: Vec<P3>) -> Vec<P3> {
    if puntos.len() > 10 {
        return puntos; // ya es una curva
    }
    (0..3).fold(puntos, |v, _| {
        let mut n = vec![v[0]];
        for t in v.windows(2) {
            let en = |f: f32| std::array::from_fn(|k| t[0][k] + (t[1][k] - t[0][k]) * f);
            n.extend([en(0.25), en(0.75)]);
        }
        n.push(v[v.len() - 1]);
        n
    })
}

/// Una cota de plano: la línea con sus topes y la medida en el medio.
fn cota(p: &Painter, a: Pos2, b: Pos2, texto: &str) {
    let largo = a.distance(b);
    if largo < 60.0 {
        return;
    }
    let normal = (b - a).normalized().rot90() * 5.0;
    p.line_segment([a, b], Stroke::new(1.0, TINTA));
    for x in [a, b] {
        p.line_segment([x - normal, x + normal], Stroke::new(1.0, TINTA));
    }
    etiqueta(p, a + (b - a) * 0.5, texto, 12.0, TINTA);
}

/// Un texto sobre el papel, para que se lea arriba de cualquier cosa.
fn etiqueta(p: &Painter, centro: Pos2, texto: &str, tamano: f32, color: Color32) {
    let galera = p.layout_no_wrap(texto.to_string(), media(tamano), color);
    let caja = Align2::CENTER_CENTER.anchor_size(centro, galera.size());
    p.rect_filled(caja.expand2(Vec2::new(4.0, 1.0)), 0.0, PAPEL_OSCURO);
    p.galley(caja.min, galera, color);
}

/// Los racks a mostrar con su lugar en la fila: solo el elegido, o todos (la sala), con el elegido marcado.
pub fn en_fila<'a>(racks: &'a [Rack], elegido: &'a Rack, sala: bool) -> Vec<(&'a Rack, f32)> {
    if !sala {
        return vec![(elegido, 0.0)];
    }
    let medio = (racks.len() as f32 - 1.0) / 2.0;
    racks.iter().enumerate().map(|(i, r)| (r, (i as f32 - medio) * PASO_RACKS)).collect()
}

/// Dibuja los racks y devuelve qué hay en cada lugar de la pantalla, para el mouse (solo del elegido; los demás, enteros).
#[allow(clippy::too_many_arguments)]
pub fn dibujar(p: &Painter, area: Rect, camara: Camara, racks: &[(&Rack, f32)], elegido: &str, por_id: &HashMap<String, &Switch>,
               marca: &Resaltado, ahora: f64) -> Escena {
    let ojo = Ojo::new(camara, area, racks);
    let mut escena = Escena::default();
    p.rect_filled(area, 0.0, PAPEL_OSCURO);

    // ---------- el piso: la cuadrícula de la mesa, de 200 mm ----------
    let (min, max) = limites(racks);
    let (x0, x1, z0, z1) = (min[0] - 400.0, max[0] + 400.0, min[2] - 400.0, max[2] + 400.0);
    let lineas = |desde: f32, hasta: f32| (0..=((hasta - desde) / 200.0) as i32).map(move |i| desde + i as f32 * 200.0);
    for x in lineas(x0, x1) {
        p.line_segment([ojo.ver([x, -BASE, z0]), ojo.ver([x, -BASE, z1])], Stroke::new(1.0, LINEA));
    }
    for z in lineas(z0, z1) {
        p.line_segment([ojo.ver([x0, -BASE, z]), ojo.ver([x1, -BASE, z])], Stroke::new(1.0, LINEA));
    }

    // los racks de la fila, del más lejano al más cercano
    let mut fila: Vec<&(&Rack, f32)> = racks.iter().collect();
    fila.sort_by(|a, b| (b.1 - ojo.pos[0]).abs().total_cmp(&(a.1 - ojo.pos[0]).abs()));
    let mut nombres = vec![]; // al final: un rack de adelante no los tapa
    for (rack, dx) in fila {
        let es_el_elegido = rack.nombre == elegido;
        un_rack(p, area, &ojo, rack, *dx, por_id, marca, ahora, es_el_elegido.then_some(&mut escena));
        let alto = alto_de(rack);
        if !es_el_elegido {
            let frente = [[-MEDIO, alto, ADELANTE], [MEDIO, alto, ADELANTE], [MEDIO, 0.0, ADELANTE], [-MEDIO, 0.0, ADELANTE]];
            escena.otros.push((rack.nombre.clone(), frente.map(|q| ojo.ver([q[0] + dx, q[1], q[2]])).to_vec()));
        }
        if racks.len() > 1 {
            // en la sala, cada rack con su nombre arriba
            let lugar = ojo.ver([*dx, alto + TECHO, ADELANTE - rack.fondo as f32 / 2.0]);
            let nombre = recortar(p, &rack.nombre, &media(14.0), (PASO_RACKS * camara.zoom).max(40.0));
            nombres.push((lugar, nombre, if es_el_elegido { ROJO } else { TINTA }));
        } else {
            let fondo = rack.fondo as f32;
            let lado = if ojo.pos[0] >= 0.0 { MEDIO + 45.0 } else { -MEDIO - 45.0 };
            let (izquierda, z) = (if ojo.pos[2] >= 0.0 { -MEDIO - 60.0 } else { MEDIO + 60.0 }, if ojo.pos[2] >= 0.0 { ADELANTE } else { ADELANTE - fondo });
            if !ojo.de_arriba() {
                cota(p, ojo.ver([izquierda, 0.0, z]), ojo.ver([izquierda, alto, z]), &format!("{} U", rack.unidades));
            }
            cota(p, ojo.ver([lado, -BASE, ADELANTE]), ojo.ver([lado, -BASE, ADELANTE - fondo]), &format!("{fondo} mm"));
        }
    }
    for (lugar, nombre, color) in nombres {
        etiqueta(p, lugar, &nombre, 14.0, color);
    }
    escena
}

#[allow(clippy::too_many_arguments)]
fn un_rack(p: &Painter, area: Rect, ojo: &Ojo, rack: &Rack, dx: f32, por_id: &HashMap<String, &Switch>, marca: &Resaltado, ahora: f64,
           mut escena: Option<&mut Escena>) {
    let ctx = p.ctx().clone();
    let alto = alto_de(rack);
    let (z_atras, riel_atras, desde_atras) = (ADELANTE - rack.fondo as f32, plano::riel_atras(rack), ojo.pos[2] < 0.0);
    let correr = |q: P3| [q[0] + dx, q[1], q[2]];
    let gris = Color32::from_rgb(0x3a, 0x40, 0x49);
    let riel = Color32::from_rgb(0x9a, 0xa0, 0xa8);

    // ---------- las piezas, como cajas ----------
    let mut cajas: Vec<(P3, P3)> = vec![];
    let mut que: Vec<Que> = vec![];
    let sumar = |cajas: &mut Vec<(P3, P3)>, min: P3, max: P3| cajas.push((correr(min), correr(max)));
    sumar(&mut cajas, [-MEDIO, -BASE, z_atras], [MEDIO, 0.0, ADELANTE]);
    que.push(Que::Chapa(gris));
    if !ojo.de_arriba() {
        sumar(&mut cajas, [-MEDIO, alto, z_atras], [MEDIO, alto + TECHO, ADELANTE]);
        que.push(Que::Chapa(gris));
    }
    for lado in [-1.0f32, 1.0] {
        let x = |a: f32, b: f32| if lado < 0.0 { (-b, -a) } else { (a, b) };
        let (a, b) = x(266.0, MEDIO);
        sumar(&mut cajas, [a, 0.0, ADELANTE - 40.0], [b, alto, ADELANTE]);
        que.push(Que::Numeros(gris));
        let (a, b) = x(293.0, MEDIO);
        sumar(&mut cajas, [a, 0.0, z_atras], [b, alto, z_atras + 40.0]);
        que.push(Que::Chapa(gris));
        let (a, b) = x(224.0, 249.0);
        for z in [-25.0, riel_atras] {
            sumar(&mut cajas, [a, 0.0, z], [b, alto, z + 25.0]);
            que.push(Que::Chapa(riel));
        }
    }
    for (id, u) in &rack.equipos {
        let sw = por_id.get(id).copied();
        let techo = plano::techo(rack, *u);
        let piso = techo - rack.alto(id) as f32 * U;
        let fondo = sw.map_or(100.0, plano::fondo);
        // la chapa del frente, con las orejas, y el cuerpo; el de atrás está dado vuelta
        let (chapa, cuerpo) = if rack.atras.contains(id) { ((riel_atras - CHAPA, riel_atras), (riel_atras, riel_atras + fondo)) } else { ((0.0, CHAPA), (-fondo, 0.0)) };
        for (ancho, (z0, z1)) in [(ANCHO_FRENTE, chapa), (ANCHO_CUERPO, cuerpo)] {
            sumar(&mut cajas, [-ancho / 2.0, piso + 0.6, z0], [ancho / 2.0, techo - 0.6, z1]);
            que.push(Que::Equipo(id, sw));
        }
    }
    for id in rack.verticales.keys() {
        let Some((sw, (min, max))) = por_id.get(id).copied().and_then(|s| Some((s, plano::caja_vertical(rack, s)?))) else { continue };
        sumar(&mut cajas, min, max);
        que.push(Que::Vertical(id, sw));
    }
    let grosor = (6.0 * ojo.zoom).clamp(1.2, 14.0);
    let mut tendidos: Vec<Tendido> = vec![];
    let en = |id: &str| por_id.get(id).copied();
    for (n, c) in rack.cables.iter().enumerate().filter(|_| !marca.sin_datos) {
        let Some((a, b)) = en(&c.0).and_then(|s| plano::boca(rack, s, c.1)).zip(en(&c.2).and_then(|s| plano::boca(rack, s, c.3))) else { continue };
        tendidos.push(Tendido { corriente: false, n, color: super::rack::color_cable(c, por_id), puntos: redondear(plano::ruta(a, b)) });
    }
    let letras = crate::energia::alimentaciones(rack, por_id);
    for (n, e) in rack.energia.iter().enumerate().filter(|_| !marca.sin_corriente) {
        let Some((a, b)) = en(&e.0).and_then(|s| plano::entrada(rack, s, e.1)).zip(en(&e.2).and_then(|s| plano::toma(rack, s, e.3))) else { continue };
        tendidos.push(Tendido { corriente: true, n, color: super::rack::color_corriente(crate::energia::letra(&letras, rack, &e.2)), puntos: redondear(plano::ruta(a, b)) });
    }
    for (k, t) in tendidos.iter().enumerate() {
        let puntos = &t.puntos;
        // un tramo por zona (adelante, el costado, adentro) y que sea chato: así cada caja no se cruza con los equipos
        let zona = |q: &P3| if q[2] >= CHAPA { 0 } else if q[0].abs() > 250.0 { 1 } else { 2 };
        let del_tramo = |i: usize| match (zona(&puntos[i]), zona(&puntos[i + 1])) { (0, 0) => 0, (2, _) | (_, 2) => 2, _ => 1 };
        let caja = |v: &[P3]| v.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), q| {
            (std::array::from_fn(|k| a[k].min(q[k])), std::array::from_fn(|k| b[k].max(q[k])))
        });
        let chato = |v: &[P3]| { let (a, b): (P3, P3) = caja(v); (0..3).any(|k| b[k] - a[k] <= 45.0) };
        let mut i = 0;
        while i + 1 < puntos.len() {
            let z = del_tramo(i);
            let mut j = i + 1;
            while j + 1 < puntos.len() && del_tramo(j) == z && (z == 0 || chato(&puntos[i..=j + 1])) {
                j += 1;
            }
            let (min, max) = caja(&puntos[i..=j]);
            sumar(&mut cajas, min, max);
            que.push(Que::Cable(k, puntos[i..=j].iter().copied().map(correr).collect()));
            i = j;
        }
        if let Some(e) = escena.as_deref_mut() {
            let linea = (t.n, puntos.iter().map(|q| ojo.ver(correr(*q))).collect());
            if t.corriente { e.corrientes.push(linea) } else { e.curvas.push(linea) }
        }
    }

    // ---------- las unidades vacías, para elegir dónde va el próximo ----------
    if let Some(e) = escena.as_deref_mut() {
        e.atras = desde_atras;
        for u in (1..=rack.unidades).filter(|u| rack.en_cara(*u, desde_atras).is_none()) {
            let y = plano::techo(rack, u);
            let (m, z) = (ANCHO_FRENTE / 2.0, if desde_atras { riel_atras } else { 0.0 });
            let hueco = [[-m, y, z], [m, y, z], [m, y - U, z], [-m, y - U, z]].map(|q| ojo.ver(correr(q)));
            e.huecos.push((u, hueco.to_vec()));
        }
    }

    // ---------- de atrás hacia adelante ----------
    // las láminas se hacen de un tamaño parecido al que se ven, en saltos: al girar no cambian de detalle a cada cuadro
    let unidad = 1.2f32.powf(((ojo.zoom * U).clamp(4.0, 220.0)).log(1.2).round());
    let borde = Color32::from_black_alpha(150);
    let pulso = ((ahora * 4.0).sin() * 0.5 + 0.5) as f32;
    let amarillo = mezclar(Color32::from_rgb(0xfd, 0xe0, 0x47), Color32::from_rgb(0xf9, 0x73, 0x16), pulso);
    let mut encima: Vec<(Vec<Pos2>, f32, Color32)> = vec![]; // las marcas van arriba de todo
    if ojo.de_arriba() {
        let borde_techo = [[-MEDIO, alto, z_atras], [MEDIO, alto, z_atras], [MEDIO, alto, ADELANTE], [-MEDIO, alto, ADELANTE]];
        encima.push((borde_techo.map(|q| ojo.ver(correr(q))).to_vec(), 2.0, gris));
    }
    for i in en_orden(&cajas, ojo.pos) {
        let (min, max) = cajas[i];
        match &que[i] {
            Que::Chapa(color) => {
                for (_, q, luz) in caras(min, max, ojo.pos) {
                    cara(p, ojo, q, *color, luz, borde);
                }
            }
            Que::Numeros(color) => {
                for (k, q, luz) in caras(min, max, ojo.pos) {
                    cara(p, ojo, q, *color, luz, borde);
                    if k == 5 && unidad > 12.0 {
                        let hoja = Hoja::en_cara(k, min, max, U / unidad);
                        let mallas = lamina(&ctx, |l| {
                            let rotulo = Rotulo::new((unidad * 0.36).min(22.0), true, 5.0);
                            for u in 1..=rack.unidades {
                                let centro = Pos2::new((max[0] - min[0]) / 2.0, (u as f32 - 0.5) * U) * (unidad / U);
                                rotulo.dibujar(l, centro, Align2::CENTER_CENTER, &u.to_string(), Color32::from_rgb(0xe4, 0xe7, 0xea), false);
                            }
                        });
                        hoja.pegar(p, ojo, mallas);
                    }
                }
            }
            Que::Equipo(id, sw) => {
                let color = sw.map_or(Color32::from_rgb(0x6b, 0x72, 0x80), dibujo::color_cuerpo);
                let frente = if rack.atras.contains(*id) { 4 } else { 5 }; // para dónde mira
                let es_chapa = max[2] > min[2] && max[2] - min[2] <= CHAPA + 0.1;
                let ocupado = |q: i32| -> Option<(Color32, String)> {
                    let (texto, color) = lo_que_hay(rack, por_id, (*sw)?, q);
                    color.map(|c| (c32(c), texto))
                };
                for (k, q, luz) in caras(min, max, ojo.pos) {
                    let v = cara(p, ojo, q, color, luz, borde);
                    let se_ve = Rect::from_points(&v).intersects(area);
                    if let Some(e) = escena.as_deref_mut() {
                        e.cuerpos.push((id.to_string(), v.clone()));
                        if marca.equipo == Some(*id) {
                            encima.push((v.clone(), 2.5, Color32::from_rgb(0x25, 0x63, 0xeb)));
                        } else if marca.foco.is_some_and(|(f, _)| f == *id) && k == frente && es_chapa {
                            encima.push((v, 2.0, amarillo));
                        }
                    }
                    let Some(sw) = sw.filter(|_| se_ve) else { continue };
                    // el frente va en la chapa; la cara de atrás, en el cuerpo
                    if k != if es_chapa { frente } else { 9 - frente } {
                        continue;
                    }
                    let hoja = Hoja::en_cara(k, min, max, U / unidad);
                    let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(max[0] - min[0], max[1] - min[1]) * (unidad / U));
                    let mut bocas = HashMap::new();
                    let mallas = lamina(&ctx, |l| bocas = if es_chapa { dibujo::equipo(l, r, sw, &ocupado, ahora) } else { dibujo::trasera(l, r, sw, &ocupado, ahora) });
                    hoja.pegar(p, ojo, mallas);
                    let Some(e) = escena.as_deref_mut() else { continue };
                    for (n, boca) in bocas {
                        let v = hoja.cuadro(boca).map(|q| ojo.ver(q)).to_vec();
                        let marcada = marca.origen.is_some_and(|(o, q)| o == *id && *q == n) || marca.foco.is_some_and(|(o, q)| o == *id && *q == Some(n));
                        if marcada {
                            encima.push((v.clone(), 2.5, amarillo));
                        }
                        e.puertos.push((id.to_string(), n, v));
                    }
                }
            }
            Que::Vertical(id, sw) => {
                for (k, q, luz) in caras(min, max, ojo.pos) {
                    let v = cara(p, ojo, q, dibujo::color_cuerpo(sw), luz, borde);
                    if k == 4 && Rect::from_points(&v).intersects(area) {
                        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(max[0] - min[0], max[1] - min[1]) * (unidad / U));
                        Hoja::en_cara(k, min, max, U / unidad).pegar(p, ojo, lamina(&ctx, |l| dibujo::pdu_vertical(l, r, sw)));
                    }
                    if let Some(e) = escena.as_deref_mut() {
                        if marca.equipo == Some(*id) {
                            encima.push((v.clone(), 2.5, Color32::from_rgb(0x25, 0x63, 0xeb)));
                        }
                        e.cuerpos.push((id.to_string(), v));
                    }
                }
            }
            Que::Cable(k, tramo) => {
                let t = &tendidos[*k];
                let v: Vec<Pos2> = tramo.iter().map(|q| ojo.ver(*q)).collect();
                if escena.is_some() && Some(t.n) == if t.corriente { marca.corriente } else { marca.cable } {
                    p.add(Shape::line(v.clone(), Stroke::new(grosor + 5.0, Color32::WHITE)));
                }
                p.add(Shape::line(v.clone(), Stroke::new(grosor + 1.0, mezclar(t.color, Color32::BLACK, 0.45))));
                p.add(Shape::line(v, Stroke::new(grosor * 0.7, mezclar(t.color, Color32::WHITE, 0.12))));
            }
        }
    }
    let Some(e) = escena else { return };
    if let Some((_, v)) = marca.unidad.and_then(|u| e.huecos.iter().find(|(x, _)| *x == u)) {
        p.add(Shape::convex_polygon(v.clone(), Color32::from_rgba_unmultiplied(0x25, 0x63, 0xeb, 60), Stroke::new(2.0, Color32::from_rgb(0x25, 0x63, 0xeb))));
    }
    for (v, ancho, color) in encima {
        p.add(Shape::closed_line(v, Stroke::new(ancho, color)));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_pinta_de_atras_hacia_adelante() {
        // tres equipos apilados, un parante adelante y un cable por delante
        let cajas = [([-220.0, 0.0, -300.0], [220.0, 44.0, 0.0]), ([-220.0, 44.0, -300.0], [220.0, 88.0, 0.0]),
                     ([-220.0, 88.0, -300.0], [220.0, 132.0, 0.0]), ([266.0, 0.0, 20.0], [300.0, 132.0, 60.0]), ([-100.0, 10.0, 4.0], [100.0, 120.0, 60.0])];
        let lugar = |ojo: P3| { let o = en_orden(&cajas, ojo); move |i: usize| o.iter().position(|x| *x == i).unwrap() };
        let arriba = lugar([0.0, 900.0, 2000.0]);
        assert!(arriba(0) < arriba(1) && arriba(1) < arriba(2), "desde arriba, el de abajo primero");
        assert!((0..3).all(|i| arriba(i) < arriba(4)), "el cable de adelante, después de los equipos");
        let abajo = lugar([0.0, -900.0, 2000.0]);
        assert!(abajo(2) < abajo(1) && abajo(1) < abajo(0));
        let atras = lugar([0.0, 60.0, -2000.0]);
        assert!((0..3).all(|i| atras(4) < atras(i)), "desde atrás, los equipos tapan el cable");
        let izquierda = lugar([-2000.0, 60.0, -150.0]);
        assert!((0..3).all(|i| izquierda(3) < izquierda(i)), "el parante derecho queda detrás");
    }

    #[test]
    fn la_camara_encuadra_y_acerca_hacia_el_mouse() {
        let r = Rack { unidades: 42, ..Rack::nuevo("R") };
        let area = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0));
        let racks = [(&r, 0.0)];
        for (nombre, giro, altura) in VISTAS {
            let c = Camara::que_entre(giro, altura, area, &racks);
            let ojo = Ojo::new(c, area, &racks);
            let (min, max) = limites(&racks);
            for q in esquinas(min, max) {
                assert!(area.contains(ojo.ver(q)), "{nombre}: {q:?} queda afuera en {:?}", ojo.ver(q));
            }
        }
        let mut c = Camara::que_entre(0.6, 0.3, area, &racks);
        let q = [120.0, 900.0, 4.0];
        let antes = Ojo::new(c, area, &racks).ver(q);
        c.acercar(2.0, antes, area);
        assert!(Ojo::new(c, area, &racks).ver(q).distance(antes) < 0.01, "lo que está bajo el mouse no se mueve");
        // de frente, la derecha es la derecha y arriba es arriba; de atrás se da vuelta
        let frente = Ojo::new(Camara { giro: 0.0, altura: 0.0, zoom: 1.0, corrido: Vec2::ZERO }, area, &racks);
        assert!(frente.ver([100.0, 0.0, 0.0]).x > frente.ver([-100.0, 0.0, 0.0]).x && frente.ver([0.0, 100.0, 0.0]).y < frente.ver([0.0, 0.0, 0.0]).y);
        let atras = Ojo::new(Camara { giro: std::f32::consts::PI, altura: 0.0, zoom: 1.0, corrido: Vec2::ZERO }, area, &racks);
        assert!(atras.ver([100.0, 0.0, 0.0]).x < atras.ver([-100.0, 0.0, 0.0]).x);
    }
}
