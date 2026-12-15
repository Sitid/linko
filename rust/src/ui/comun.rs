//! Lo que usan los dos paneles para dibujar: colores, animación, texto recortado y girado.

use crate::modelo::{color_grupo, texto_sobre};
use egui::emath::TSTransform;
use egui::epaint::TextShape;
use egui::text::LayoutJob;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};

// Colores de la ventana: el plano técnico (DESIGN.md). Los de los grupos y las VLAN no: los elige el usuario y van al Excel.
pub const PAPEL: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xf6); // el fondo: la hoja
pub const PAPEL_OSCURO: Color32 = Color32::from_rgb(0xee, 0xed, 0xe7); // el pie y la mesa del rack
pub const RAYA: Color32 = Color32::from_rgb(0xf1, 0xf0, 0xeb); // filas alternadas de las listas
pub const LINEA: Color32 = Color32::from_rgb(0xdc, 0xda, 0xd2); // la cuadrícula de la mesa del rack
pub const GRIS: Color32 = Color32::from_rgb(0xe4, 0xe3, 0xdc); // un control con el mouse encima
pub const BLANCO: Color32 = Color32::WHITE;
pub const TINTA: Color32 = Color32::from_rgb(0x11, 0x11, 0x11); // texto y líneas
pub const TENUE: Color32 = Color32::from_rgb(0x5c, 0x5c, 0x58); // los rótulos de las celdas y las instrucciones
pub const ROJO: Color32 = Color32::from_rgb(0xd6, 0x00, 0x1c); // el único color de la ventana: lo que está pasando ahora
pub const ROJO_SUAVE: Color32 = Color32::from_rgb(0xfd, 0xe0, 0xe3); // lo seleccionado
pub const AZUL_OSCURO: Color32 = Color32::from_rgb(0x14, 0x35, 0xc8); // texto azul (uplink, foco, enlaces)
pub const LED: Color32 = Color32::from_rgb(0x3d, 0xff, 0x7a); // la luz de link
pub const VERDE: Color32 = Color32::from_rgb(0x0b, 0x7a, 0x3a); // texto verde: identificado (el azul ya es «uplink»)
pub const AVISO: Color32 = Color32::from_rgb(0x9a, 0x4a, 0x00);
pub const ERROR: Color32 = Color32::from_rgb(0xc1, 0x12, 0x1f);

/// Un recuadro del plano: blanco, con una línea de tinta, sin sombra ni esquinas redondas.
pub fn tarjeta() -> egui::Frame {
    egui::Frame::new().fill(BLANCO).stroke(Stroke::new(1.0, TINTA)).inner_margin(10.0)
}

/// El estilo de la ventana según DESIGN.md: hoja blanca, líneas de tinta, esquinas rectas y un solo rojo.
pub fn estilo(ctx: &egui::Context) {
    use egui::{CornerRadius, Shadow, TextStyle};
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, media(14.0)),
            (TextStyle::Heading, negrita(22.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ].into();
        s.spacing.button_padding = Vec2::new(10.0, 4.0);
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.menu_margin = egui::Margin::same(8);
        let v = &mut s.visuals;
        v.panel_fill = PAPEL;
        v.window_fill = BLANCO;
        v.window_stroke = Stroke::new(2.0, TINTA);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
        v.extreme_bg_color = BLANCO;
        v.faint_bg_color = RAYA;
        v.code_bg_color = PAPEL_OSCURO;
        v.hyperlink_color = AZUL_OSCURO;
        v.warn_fg_color = AVISO;
        v.error_fg_color = ERROR;
        v.weak_text_color = Some(TENUE);
        v.selection.bg_fill = ROJO_SUAVE;
        v.selection.stroke = Stroke::new(1.0, TINTA);
        v.text_cursor.stroke = Stroke::new(2.0, TINTA);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PAPEL;
        w.noninteractive.weak_bg_fill = PAPEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, TINTA); // separadores y borde de los paneles
        w.noninteractive.fg_stroke = Stroke::new(1.0, TINTA);
        w.noninteractive.corner_radius = CornerRadius::ZERO;
        // los controles: blancos con línea de tinta; el mouse encima los agrisa y apretados se ponen negros
        for (estado, fondo, letra) in [(&mut w.inactive, BLANCO, TINTA), (&mut w.hovered, GRIS, TINTA),
                                       (&mut w.active, TINTA, BLANCO), (&mut w.open, GRIS, TINTA)] {
            estado.bg_fill = fondo;
            estado.weak_bg_fill = fondo;
            estado.bg_stroke = Stroke::new(1.0, TINTA);
            estado.fg_stroke = Stroke::new(1.5, letra);
            estado.corner_radius = CornerRadius::ZERO;
            estado.expansion = 0.0; // no crecen con el mouse: el plano no se mueve
        }
    });
}

/// Texto en mayúsculas y espaciado, el de los rótulos del plano.
pub fn mayusculas(texto: &str, fuente: FontId, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::simple_singleline(texto.to_uppercase(), fuente, color);
    for s in &mut job.sections {
        s.format.extra_letter_spacing = 1.0;
    }
    job
}

/// El rótulo chico de una celda: en mayúsculas, espaciado y gris.
pub fn rubro(texto: &str) -> RichText {
    RichText::new(texto.to_uppercase()).font(media(11.0)).color(TENUE).extra_letter_spacing(1.0)
}

/// Una fila del rótulo: celdas separadas por líneas, de `anchos[i]` cada una (0: se reparten lo que sobra) y tan altas
/// como la más alta. Devuelve la caja de cada celda, para lo que se dibuja encima (el botón).
pub fn fila(ui: &mut egui::Ui, anchos: &[f32], mut celda: impl FnMut(&mut egui::Ui, usize)) -> Vec<Rect> {
    let (total, origen) = (ui.available_width(), ui.cursor().min);
    let libres = anchos.iter().filter(|a| **a <= 0.0).count().max(1) as f32;
    let sobra = (total - anchos.iter().filter(|a| **a > 0.0).sum::<f32>()).max(0.0) / libres;
    let (mut x, mut abajo, mut cajas) = (origen.x, origen.y, vec![]);
    for (i, a) in anchos.iter().enumerate() {
        let caja = Rect::from_min_size(Pos2::new(x, origen.y), Vec2::new(if *a > 0.0 { *a } else { sobra }, 400.0));
        let mut hijo = ui.new_child(egui::UiBuilder::new().max_rect(caja.shrink2(Vec2::new(10.0, 7.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)));
        celda(&mut hijo, i);
        abajo = abajo.max(hijo.min_rect().bottom() + 7.0);
        x = caja.right();
        cajas.push(caja);
    }
    let fila = Rect::from_min_max(origen, Pos2::new(origen.x + total, abajo));
    ui.allocate_rect(fila, Sense::hover());
    let p = ui.painter();
    for c in &mut cajas {
        c.max.y = abajo;
    }
    for c in cajas.iter().take(cajas.len().saturating_sub(1)) {
        p.vline(p.round_to_pixel_center(c.right()), fila.y_range(), Stroke::new(1.0, TINTA));
    }
    p.hline(fila.x_range(), p.round_to_pixel_center(fila.bottom()), Stroke::new(1.0, TINTA));
    cajas
}

/// Un botón lleno que ocupa toda la caja (una celda del rótulo): con el mouse encima se aclara, apretado se oscurece.
pub fn boton(ui: &egui::Ui, caja: Rect, texto: &str, fondo: Color32) -> egui::Response {
    let r = ui.interact(caja, ui.scope_id().with("boton"), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), texto));
    let fondo = if r.is_pointer_button_down_on() { mezclar(fondo, TINTA, 0.3) } else if r.hovered() { mezclar(fondo, BLANCO, 0.18) }
                else { fondo };
    let p = ui.painter();
    p.rect_filled(caja, 0.0, fondo);
    let galera = p.layout_job(mayusculas(texto, media(15.0), tinta(fondo)));
    p.galley(caja.center() - galera.size() / 2.0, galera, TINTA);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Una pestaña del plano: solo el texto; la elegida, en negrita y subrayada en rojo.
pub fn solapa(ui: &mut egui::Ui, texto: &str, elegida: bool) -> egui::Response {
    let fuente = if elegida { negrita(15.0) } else { media(15.0) };
    let galera = ui.painter().layout_no_wrap(texto.to_string(), fuente, TINTA);
    let (caja, r) = ui.allocate_exact_size(galera.size() + Vec2::new(0.0, 8.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), elegida, texto));
    let p = ui.painter();
    p.galley(caja.min, galera, TINTA);
    if elegida {
        p.hline(caja.x_range(), caja.bottom() - 1.5, Stroke::new(3.0, ROJO));
    } else if r.hovered() {
        p.hline(caja.x_range(), caja.bottom() - 0.5, Stroke::new(1.0, TINTA));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// La luz de link: cuadrada, como la de un puerto. También sirve de muestra de color.
pub fn led(p: &Painter, centro: Pos2, lado: f32, color: Color32) {
    p.rect(Rect::from_center_size(centro, Vec2::splat(lado)), 0.0, color, Stroke::new(1.0, TINTA), StrokeKind::Inside);
}

pub fn c32(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub fn mezclar(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Avance de 0 a 1 que frena al llegar.
pub fn suave(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn color_de_grupo(grupo: &str) -> Color32 {
    c32(color_grupo(grupo))
}

pub fn tinta(color: Color32) -> Color32 {
    let rgb = ((color.r() as u32) << 16) | ((color.g() as u32) << 8) | color.b() as u32;
    c32(texto_sobre(rgb))
}

// En píxeles enteros: con el zoom, cada tamaño nuevo obliga a egui a dibujar otra vez las letras y a rearmar los textos
// (en cada cuadro, y con el atlas lleno lo borra entero): así hay pocos tamaños y se reusan.
pub fn letra(tamano: f32) -> FontId {
    FontId::proportional(tamano.round().max(1.0))
}

pub fn negrita(tamano: f32) -> FontId {
    FontId::new(tamano.round().max(1.0), FontFamily::Name("negrita".into()))
}

/// Seminegrita: botones y pestañas.
pub fn media(tamano: f32) -> FontId {
    FontId::new(tamano.round().max(1.0), FontFamily::Name("media".into()))
}

/// El texto recortado con «…» para que entre en ese ancho.
pub fn recortar(painter: &Painter, texto: &str, fuente: &FontId, ancho: f32) -> String {
    let mide = |t: &str| painter.layout_no_wrap(t.to_string(), fuente.clone(), Color32::WHITE).size().x;
    if mide(texto) <= ancho {
        return texto.to_string();
    }
    let mut t: Vec<char> = texto.chars().collect();
    while !t.is_empty() && mide(&(t.iter().collect::<String>() + "…")) > ancho {
        t.pop();
    }
    if t.is_empty() { String::new() } else { t.into_iter().collect::<String>() + "…" }
}

/// Un texto que acompaña al zoom sin saltar: se arma en el tamaño entero más cercano (letras que egui ya tiene, ver
/// `letra`) y se estira lo que falta, así crece parejo con el dibujo. Cerca del tamaño mínimo aparece de a poco.
pub struct Rotulo {
    fuente: FontId,
    escala: f32,
    alfa: f32,
}

impl Rotulo {
    pub fn new(tamano: f32, gruesa: bool, minimo: f32) -> Rotulo {
        let fuente = if gruesa { negrita(tamano) } else { letra(tamano) };
        Rotulo { escala: tamano / fuente.size, alfa: (tamano - minimo + 1.0).clamp(0.0, 1.0), fuente }
    }

    /// Para que aparezca junto con otro detalle que también se va mostrando de a poco.
    pub fn por(mut self, alfa: f32) -> Rotulo {
        self.alfa *= alfa.clamp(0.0, 1.0);
        self
    }

    pub fn se_ve(&self) -> bool {
        self.alfa > 0.0
    }

    /// Recortado con «…» para que entre en ese ancho (ya estirado).
    pub fn recortar(&self, painter: &Painter, texto: &str, ancho: f32) -> String {
        recortar(painter, texto, &self.fuente, ancho / self.escala)
    }

    /// El texto ubicado con `ancla` en `pos`; si `parado`, se lee de abajo hacia arriba.
    pub fn dibujar(&self, painter: &Painter, pos: Pos2, ancla: Align2, texto: &str, color: Color32, parado: bool) {
        if !self.se_ve() || texto.is_empty() {
            return;
        }
        // armado sin color: el mismo texto se reusa aunque cambie el color o la transparencia
        let galley = painter.layout_no_wrap(texto.to_string(), self.fuente.clone(), Color32::PLACEHOLDER);
        let tam = galley.size() * self.escala;
        let caja = ancla.anchor_size(pos, if parado { Vec2::new(tam.y, tam.x) } else { tam });
        let origen = if parado { caja.left_bottom() } else { caja.min };
        let mut forma = TextShape::new(origen, galley, color).with_opacity_factor(self.alfa);
        if parado {
            forma = forma.with_angle(-std::f32::consts::FRAC_PI_2);
        }
        let mut forma = Shape::Text(forma);
        forma.transform(TSTransform::new(origen.to_vec2() * (1.0 - self.escala), self.escala)); // estirado desde el origen
        painter.add(forma);
    }
}

/// Abre una carpeta, un archivo o una página con el programa que tenga Windows para eso.
pub fn abrir(destino: &str) {
    let _ = std::process::Command::new("explorer").arg(destino).spawn();
}

/// Las fuentes de Windows si están; si no, las de egui. Bahnschrift (la DIN de Windows, la de los carteles y los rótulos
/// de los equipos) para todo el texto, en tres pesos; Segoe UI de respaldo; Cascadia Mono o Consolas para la consola.
pub fn fuentes(ctx: &egui::Context) {
    use egui::epaint::text::{FontTweak, VariationCoords};
    let mut def = egui::FontDefinitions::default();
    let carpeta = std::path::Path::new(&std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
    let cargar = |archivo: &str| std::fs::read(carpeta.join(archivo)).ok();
    let (mut negrita, mut media) = (vec![], vec![]);
    if let Some(datos) = cargar("bahnschrift.ttf") {
        // es una fuente variable: cada peso es la misma fuente con otro «wght»
        for (nombre, peso, lista) in [("din", 400.0, None), ("din-media", 600.0, Some(&mut media)), ("din-negrita", 700.0, Some(&mut negrita))] {
            let tweak = FontTweak { coords: VariationCoords::new([("wght", peso)]), ..Default::default() };
            def.font_data.insert(nombre.into(), std::sync::Arc::new(egui::FontData::from_owned(datos.clone()).tweak(tweak)));
            match lista {
                Some(l) => l.push(nombre.to_string()),
                None => def.families.entry(FontFamily::Proportional).or_default().insert(0, nombre.into()),
            }
        }
    }
    if let Some(datos) = cargar("segoeui.ttf") {
        def.font_data.insert("segoe".into(), std::sync::Arc::new(egui::FontData::from_owned(datos)));
        let detras_de_din = def.font_data.contains_key("din") as usize;
        def.families.entry(FontFamily::Proportional).or_default().insert(detras_de_din, "segoe".into());
    }
    if let Some(datos) = cargar("seguisym.ttf") {
        def.font_data.insert("simbolos".into(), std::sync::Arc::new(egui::FontData::from_owned(datos)));
        def.families.entry(FontFamily::Proportional).or_default().push("simbolos".into());
    }
    if let Some(datos) = cargar("segoeuib.ttf") {
        def.font_data.insert("segoe-negrita".into(), std::sync::Arc::new(egui::FontData::from_owned(datos)));
        negrita.push("segoe-negrita".to_string());
    }
    if let Some(datos) = cargar("CascadiaMono.ttf").or_else(|| cargar("consola.ttf")) {
        def.font_data.insert("mono".into(), std::sync::Arc::new(egui::FontData::from_owned(datos)));
        def.families.entry(FontFamily::Monospace).or_default().insert(0, "mono".into());
    }
    negrita.extend(def.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    media.extend(negrita.iter().filter(|n| *n != "din-negrita").cloned()); // sin Bahnschrift, la negrita de Segoe
    def.families.insert(FontFamily::Name("negrita".into()), negrita);
    def.families.insert(FontFamily::Name("media".into()), media);
    ctx.set_fonts(def);
}

/// 0xRRGGBB → [r, g, b] (para el selector de color).
pub fn rgb(c: u32) -> [u8; 3] {
    let [_, r, g, b] = c.to_be_bytes();
    [r, g, b]
}

/// Un color fijo para cada VLAN (la misma VLAN, el mismo color en todos los switches).
pub fn color_vlan(v: u16) -> Color32 {
    const PALETA: [u32; 12] = [0x1d4ed8, 0x047857, 0xb45309, 0x7c3aed, 0xbe185d, 0x0e7490, 0x4d7c0f, 0xc2410c, 0x4338ca, 0x0f766e,
                               0xa21caf, 0x374151];
    let c = PALETA[(v as usize * 5) % PALETA.len()]; // 1, 10, 40, 45 y 55 quedan bien distintas
    c32(c)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn luz(c: Color32) -> f32 {
        let l = |x: u8| {
            let x = x as f32 / 255.0;
            if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
    }

    fn contraste(a: Color32, b: Color32) -> f32 {
        let (x, y) = (luz(a), luz(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn los_colores_se_leen() {
        // WCAG: 4,5:1 para texto (DESIGN.md, «Contraste»)
        for (texto, fondo) in [(TINTA, PAPEL), (TENUE, PAPEL), (TENUE, PAPEL_OSCURO), (TENUE, RAYA), (TENUE, GRIS), (TENUE, BLANCO),
                               (AVISO, PAPEL), (AVISO, BLANCO), (AVISO, PAPEL_OSCURO), (ERROR, PAPEL), (ERROR, BLANCO), (VERDE, PAPEL),
                               (VERDE, BLANCO), (AZUL_OSCURO, PAPEL), (ROJO, PAPEL), (BLANCO, ROJO), (TINTA, ROJO_SUAVE),
                               (BLANCO, TINTA), (TINTA, GRIS)] {
            assert!(contraste(texto, fondo) >= 4.5, "{texto:?} sobre {fondo:?}: {}", contraste(texto, fondo));
        }
        // lo que dibuja `tinta()` sobre los botones llenos (también con el mouse encima): el texto que elige se lee
        for fondo in [ROJO, TINTA, BLANCO, mezclar(ROJO, BLANCO, 0.18), mezclar(TINTA, BLANCO, 0.18)] {
            assert!(contraste(tinta(fondo), fondo) >= 4.5, "{fondo:?}");
        }
    }

    #[test]
    fn fuentes_y_estilo_cargan() {
        let ctx = egui::Context::default();
        fuentes(&ctx);
        estilo(&ctx);
        let mut ancho = 0.0;
        let mut salida = ctx.run_ui(Default::default(), |ui| {
            ancho = ui.monospace("show running-config «»").rect.width();
            ui.label("Configuración ⚠");
        });
        salida.textures_delta.clear(); // sin pantalla no hay quien suba las texturas
        assert!(ancho > 0.0);
        assert_eq!(ctx.style_of(egui::Theme::Light).visuals.panel_fill, PAPEL);
    }
}
