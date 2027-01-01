// SwiftTube: lo que cambia con cada tema, la figura que baila sobre la letra, las caritas de las partes
// instrumentales y la perilla de la barrita de progreso
//
// Mochy y Original bailan con la Miku original (hoja 16x11, 165 cuadros a 46 ms), Hatsune Miku con la teal
// (hoja 14x13, 182 cuadros a 60 fps) y Miku Nakano es su chibi con audífonos, animada al ritmo con muelles.
// La hoja grande se descomprime en otro hilo al iniciar y queda subida mientras no cambies de tema.

use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, Scene};
use crate::theme::Skin;
use std::cell::Cell;
use std::f32::consts::TAU;

const ORIGINAL_SHEET: &[u8] = include_bytes!("../../assets/skins/miku_original_sheet.webp");
const TEAL_SHEET: &[u8] = include_bytes!("../../assets/skins/miku_teal_60.webp");
const NAKANO_DANCER: &[u8] = include_bytes!("../../assets/skins/dancer_nakano.webp");
const CHIBI_MIKU: &[u8] = include_bytes!("../../assets/skins/chibi_miku.webp");
const CHIBI_ORIGINAL: &[u8] = include_bytes!("../../assets/skins/chibi_original.webp");
const CHIBI_NAKANO: &[u8] = include_bytes!("../../assets/skins/chibi_nakano.webp");
const KNOB_MOCHY: &[u8] = include_bytes!("../../assets/skins/knob_mochy.webp");
const KNOB_MIKU: &[u8] = include_bytes!("../../assets/skins/knob_miku.webp");
const KNOB_NAKANO: &[u8] = include_bytes!("../../assets/skins/knob_nakano.webp");
const APP_LOGO: &[u8] = include_bytes!("../../assets/skins/app_logo.webp");
const CHIBI_MAI: &[u8] = include_bytes!("../../assets/skins/chibi_mai.webp");
const CHIBI_MARIN: &[u8] = include_bytes!("../../assets/skins/chibi_marin.webp");
const CHIBI_ADO: &[u8] = include_bytes!("../../assets/skins/chibi_ado.webp");
const DANCER_MARIN: &[u8] = include_bytes!("../../assets/skins/dancer_marin.webp");
const DANCER_ADO: &[u8] = include_bytes!("../../assets/skins/dancer_ado.webp");
const DANCER_MAI: &[u8] = include_bytes!("../../assets/skins/dancer_mai.webp");

#[derive(Clone, Copy)]
struct Sheet {
    cols: u32,
    rows: u32,
    frames: u32,
    // segundos por cuadro
    frame_secs: f32,
    // ancho / alto de un cuadro
    aspect: f32,
    // la hoja entera en píxeles, para dejar medio texel en cada borde y que no se cuele el cuadro vecino
    px: (f32, f32),
}

const ORIGINAL: Sheet = Sheet { cols: 16, rows: 11, frames: 165, frame_secs: 0.046, aspect: 220.0 / 170.0, px: (3520.0, 1870.0) };
const TEAL: Sheet = Sheet { cols: 14, rows: 13, frames: 182, frame_secs: 3.04 / 182.0, aspect: 190.0 / 262.0, px: (2660.0, 3406.0) };
// sprite sheet de Ado (GIF del usuario): 5 cols × 2 rows, 10 poses únicas de 200×200, 130 ms; bucle normal.
// el orden empieza en la pose que deja la unión del bucle en la transición más parecida, para que no se note el reinicio
const ADO_SHEET: Sheet = Sheet { cols: 5, rows: 2, frames: 10, frame_secs: 0.13, aspect: 1.0, px: (1000.0, 400.0) };
// sprite sheet de Marin: 3 cols × 2 rows, 6 cuadros de 300×420, delay 12 (0.12 s)
const MARIN_SHEET: Sheet = Sheet { cols: 3, rows: 2, frames: 6, frame_secs: 0.12, aspect: 300.0 / 420.0, px: (900.0, 840.0) };
// sprite sheet de Mai: 6 cols × 6 rows, 36 cuadros de 200×200 (cuadrado centrado en ella); bucle normal
const MAI_SHEET: Sheet = Sheet { cols: 6, rows: 6, frames: 36, frame_secs: 0.055, aspect: 1.0, px: (1200.0, 1200.0) };
// la chibi de Nakano: una sola imagen de 197x172
const NAKANO_ASPECT: f32 = 197.0 / 172.0;
// pulsos por segundo de su balanceo, cerca de 120 bpm
const NAKANO_BEAT: f32 = 2.0;

thread_local! {
    // la carita del tema actual, que leen los puntitos de la letra
    static CHIBI: Cell<Option<ImageId>> = const { Cell::new(None) };
    // la perilla de la barrita del tema actual
    static KNOB: Cell<Option<ImageId>> = const { Cell::new(None) };
    // el logo de SwiftTube para la esquina de la barra lateral
    static LOGO: Cell<Option<ImageId>> = const { Cell::new(None) };
    // el muñeco del tema, para la miniatura que salta por la letra
    static MINI: Cell<Option<Dancer>> = const { Cell::new(None) };
}

// la carita que la letra dibuja en vez de los tres puntos: la misma de la barrita, o la chibi si el tema no tiene perilla
pub(crate) fn chibi() -> Option<ImageId> {
    KNOB.with(Cell::get).or_else(|| CHIBI.with(Cell::get))
}

// el logo de la app, en cuanto esté subido
pub(crate) fn logo() -> Option<ImageId> {
    LOGO.with(Cell::get)
}

// una imagen ya decodificada y premultiplicada fuera del hilo de la interfaz
type Decoded = Option<(u32, u32, Vec<u8>)>;

// la perilla de la barrita, si el tema tiene una
pub(crate) fn knob() -> Option<ImageId> {
    KNOB.with(Cell::get)
}

#[derive(Clone, Copy)]
enum Dancer {
    Sheet(ImageId, Sheet),
    // igual que Sheet pero recortado en círculo, para personajes con fondo real
    Circle(ImageId, Sheet),
    Bouncy(ImageId, f32),
}

struct Small {
    skin: Skin,
    chibi: ImageId,
    knob: Option<ImageId>,
}

struct Big {
    skin: Skin,
    dancer: Dancer,
}

#[derive(Default)]
pub(crate) struct SkinArt {
    small: Option<Small>,
    big: Option<Big>,
    // la hoja grande del tema, descomprimiéndose en otro hilo para que abrir el visualizador no dé tirones
    pending: Option<(Skin, std::sync::mpsc::Receiver<(Decoded, Option<Sheet>)>)>,
    logo_done: bool,
    // el reloj del baile, que solo corre mientras suena la música, así una pausa la congela a mitad de paso
    dance_t: f32,
}

impl SkinArt {
    // sube lo del tema actual: la perilla y la carita siempre, la figura grande solo mientras se ve la letra
    pub(crate) fn sync(&mut self, gpu: &Gpu, renderer: &mut Renderer, skin: Skin, dancer_on: bool) {
        // Original no lleva chica bailando (es el único tema sin dancer)
        let dancer_on = dancer_on && skin != Skin::Original;
        if self.small.as_ref().is_some_and(|s| s.skin != skin) {
            if let Some(old) = self.small.take() {
                renderer.remove_image(old.chibi);
                if let Some(k) = old.knob {
                    renderer.remove_image(k);
                }
            }
            CHIBI.with(|c| c.set(None));
            KNOB.with(|c| c.set(None));
        }
        if self.small.is_none() {
            if skin == Skin::Custom {
                // barrita/chibi = foto del usuario (custom_chibi); si no hay, usa la default
                let chibi_data = load_custom_file("custom_chibi").unwrap_or_else(|| CHIBI_ORIGINAL.to_vec());
                if let Some(chibi) = upload(gpu, renderer, &chibi_data) {
                    // la perilla de la barrita usa la MISMA foto
                    CHIBI.with(|c| c.set(Some(chibi)));
                    KNOB.with(|c| c.set(Some(chibi)));
                    self.small = Some(Small { skin, chibi, knob: Some(chibi) });
                }
            } else {
                let chibi_bytes = match skin {
                    Skin::Miku => CHIBI_MIKU,
                    Skin::Nakano => CHIBI_NAKANO,
                    Skin::Mai => CHIBI_MAI,
                    Skin::Marin => CHIBI_MARIN,
                    Skin::Ado => CHIBI_ADO,
                    Skin::Mochy | Skin::Original | Skin::Custom => CHIBI_ORIGINAL,
                };
                let knob_bytes = match skin {
                    Skin::Mochy => Some(KNOB_MOCHY),
                    Skin::Miku => Some(KNOB_MIKU),
                    Skin::Nakano => Some(KNOB_NAKANO),
                    Skin::Mai => Some(CHIBI_MAI),
                    Skin::Marin => Some(CHIBI_MARIN),
                    Skin::Ado => Some(CHIBI_ADO),
                    Skin::Original | Skin::Custom => None,
                };
                if let Some(chibi) = upload(gpu, renderer, chibi_bytes) {
                    let knob = knob_bytes.and_then(|b| upload(gpu, renderer, b));
                    CHIBI.with(|c| c.set(Some(chibi)));
                    KNOB.with(|c| c.set(knob));
                    self.small = Some(Small { skin, chibi, knob });
                }
            }
        }

        if !self.logo_done {
            self.logo_done = true;
            if let Some(id) = upload(gpu, renderer, APP_LOGO) {
                LOGO.with(|c| c.set(Some(id)));
            }
        }

        // la figura grande se prepara desde que arranca la app y se queda subida mientras el tema no cambie,
        // así abrir la letra o el visualizador no tiene que descomprimir nada
        if !dancer_on || self.big.as_ref().is_some_and(|b| b.skin != skin) {
            if let Some(old) = self.big.take() {
                match old.dancer {
                    Dancer::Sheet(id, _) | Dancer::Circle(id, _) | Dancer::Bouncy(id, _) => renderer.remove_image(id),
                }
            }
        }
        if !dancer_on || self.pending.as_ref().is_some_and(|(s, _)| *s != skin) {
            self.pending = None;
        }
        MINI.with(|m| m.set(self.big.as_ref().map(|b| b.dancer)));
        if !dancer_on {
            return;
        }
        if self.big.is_some() {
            return;
        }
        if self.pending.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let spawned = if skin == Skin::Custom {
                let data = load_custom_file("custom_dancer").unwrap_or_default();
                std::thread::Builder::new().name("swifttube-skin".into()).spawn(move || {
                    let _ = tx.send(if data.is_empty() { (None, None) } else { custom_art(&data) });
                })
            } else {
                let bytes: &'static [u8] = match skin {
                    Skin::Miku => TEAL_SHEET,
                    Skin::Nakano => NAKANO_DANCER,
                    Skin::Marin => DANCER_MARIN,
                    Skin::Ado => DANCER_ADO,
                    Skin::Mai => DANCER_MAI,
                    Skin::Mochy | Skin::Original | Skin::Custom => ORIGINAL_SHEET,
                };
                std::thread::Builder::new().name("swifttube-skin".into()).spawn(move || {
                    let _ = tx.send((decode(bytes), None));
                })
            };
            if spawned.is_ok() {
                self.pending = Some((skin, rx));
            }
        }
        let ready = match self.pending.as_ref() {
            Some((_, rx)) => match rx.try_recv() {
                Ok(done) => Some(done),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some((None, None)),
            },
            None => None,
        };
        if let Some((done, custom)) = ready {
            self.pending = None;
            if let Some((w, h, rgba)) = done {
                let id = renderer.upload_image_premul(gpu, w, h, &rgba);
                let dancer = match skin {
                    Skin::Miku => Dancer::Sheet(id, TEAL),
                    Skin::Nakano => Dancer::Bouncy(id, NAKANO_ASPECT),
                    Skin::Marin => Dancer::Sheet(id, MARIN_SHEET),
                    Skin::Ado => Dancer::Sheet(id, ADO_SHEET),
                    Skin::Custom => custom.map_or(Dancer::Bouncy(id, w as f32 / h.max(1) as f32), |sheet| Dancer::Sheet(id, sheet)),
                    Skin::Mai => Dancer::Circle(id, MAI_SHEET),
                    Skin::Mochy | Skin::Original => Dancer::Sheet(id, ORIGINAL),
                };
                self.big = Some(Big { skin, dancer });
            }
        }
    }

    // avanza el baile, solo mientras suena
    pub(crate) fn tick(&mut self, dt: f32, playing: bool) {
        if playing {
            // da la vuelta muy lejos de ambos ciclos, para que el número nunca pierda precisión
            self.dance_t = (self.dance_t + dt.clamp(0.0, 0.1)) % 6000.0;
        }
    }

    // la dibuja de pie sobre el borde de abajo de `area`, centrada y tan alta como quepa
    pub(crate) fn draw_dancer(&self, scene: &mut Scene, area: Rect, opacity: f32) {
        let Some(big) = self.big.as_ref() else { return };
        draw_figure(scene, big.dancer, self.dance_t, area, opacity);
    }
}

// la miniatura para la letra: el muñeco del tema o, si no tiene (Original o baile apagado), su carita.
// `t` es la posición de la canción, así baila al sonar y se queda quieto en pausa
pub(crate) fn draw_mini(scene: &mut Scene, area: Rect, t: f32, opacity: f32) {
    if let Some(dancer) = MINI.with(Cell::get) {
        draw_figure(scene, dancer, t, area, opacity);
    } else if let Some(face) = chibi() {
        let side = area.h * 0.7;
        scene.image(face, Rect::new(area.x + (area.w - side) * 0.5, area.y + area.h - side, side, side), side * 0.5, opacity);
    }
}

fn draw_figure(scene: &mut Scene, dancer: Dancer, dance_t: f32, area: Rect, opacity: f32) {
    if opacity <= 0.01 || area.w < 20.0 || area.h < 20.0 {
        return;
    }
    let aspect = match dancer {
        Dancer::Sheet(_, sheet) | Dancer::Circle(_, sheet) => sheet.aspect,
        Dancer::Bouncy(_, asp) => asp,
    };
    // la chibi bouncy es más ancha que alta a veces: se dibuja un poco más baja para no tapar la letra
    let max_h = if matches!(dancer, Dancer::Bouncy(..)) { area.h * 0.86 } else { area.h };
    let mut h = max_h;
    let mut w = h * aspect;
    if w > area.w {
        w = area.w;
        h = w / aspect;
    }
    let x = area.x + (area.w - w) * 0.5;
    let y = area.y + area.h - h;

    // una luz de escenario bajo sus pies, del color del tema
    let glow = crate::theme::accent();
    let gw = w * 0.75;
    scene.soft(Rect::new(x + (w - gw) * 0.5, y + h - h * 0.07, gw, h * 0.09), h * 0.045, h * 0.05, glow.with_alpha(0.24 * opacity));

    match dancer {
        Dancer::Sheet(id, sheet) => {
            let frame = ((dance_t / sheet.frame_secs) as u32) % sheet.frames;
            let (c, r) = (frame % sheet.cols, frame / sheet.cols);
            let (cw, ch) = (1.0 / sheet.cols as f32, 1.0 / sheet.rows as f32);
            let (iu, iv) = (0.5 / sheet.px.0, 0.5 / sheet.px.1);
            let uv = [c as f32 * cw + iu, r as f32 * ch + iv, (c + 1) as f32 * cw - iu, (r + 1) as f32 * ch - iv];
            scene.image_uv(id, Rect::new(x, y, w, h), uv, 0.0, opacity);
        }
        Dancer::Circle(id, sheet) => {
            // bucle normal: avanza 0..n y vuelve a 0, como el resto de los temas
            let frame = ((dance_t / sheet.frame_secs) as u32) % sheet.frames;
            let (c, r) = (frame % sheet.cols, frame / sheet.cols);
            let (cw, ch) = (1.0 / sheet.cols as f32, 1.0 / sheet.rows as f32);
            let (iu, iv) = (0.5 / sheet.px.0, 0.5 / sheet.px.1);
            let uv = [c as f32 * cw + iu, r as f32 * ch + iv, (c + 1) as f32 * cw - iu, (r + 1) as f32 * ch - iv];
            // recorte circular: radio = mitad del lado más corto, con aro del color del tema
            let r_circ = w.min(h) * 0.5;
            let ring = crate::theme::accent();
            scene.soft(Rect::new(x - r_circ * 0.1, y - r_circ * 0.1, w + r_circ * 0.2, h + r_circ * 0.2), r_circ * 1.1, r_circ * 0.25, ring.with_alpha(0.30 * opacity));
            scene.fill(Rect::new(x - 3.0, y - 3.0, w + 6.0, h + 6.0), r_circ + 3.0, ring.with_alpha(0.80 * opacity));
            scene.image_uv(id, Rect::new(x, y, w, h), uv, r_circ, opacity);
        }
        Dancer::Bouncy(id, _) => {
            // un rebote al ritmo, que se aplasta un poco al caer, y un balanceo de lado a lado cada dos tiempos
            let beat = dance_t * NAKANO_BEAT;
            let hop = (beat * TAU * 0.5).sin().abs();
            let lift = hop * h * 0.07;
            let squash = 1.0 + 0.035 * (1.0 - hop);
            let sway = (beat * TAU * 0.25).sin() * w * 0.04;
            scene.push_transform(squash, (x + w * 0.5, y + h), (sway, -lift));
            scene.image(id, Rect::new(x, y, w, h), 0.0, opacity);
            scene.pop_transform();
            // notitas que suben en rosa y azul, como en su dibujo
            for k in 0..3 {
                let t = (dance_t * 0.55 + k as f32 / 3.0).fract();
                let nx = x + w * (0.16 + 0.34 * k as f32) + (t * TAU).sin() * w * 0.03;
                let ny = y + h * 0.35 - t * h * 0.45;
                let a = opacity * (1.0 - t) * (t * 6.0).min(1.0) * 0.85;
                let color = if k % 2 == 0 { crate::theme::accent2() } else { crate::theme::accent() };
                note(scene, nx, ny, h * 0.07, color.with_alpha(a));
            }
        }
    }
}

// una corchea sencilla hecha con formas: cabeza, plica y banderita
fn note(scene: &mut Scene, x: f32, y: f32, size: f32, color: Color) {
    if color.a <= 0.01 {
        return;
    }
    let head = size * 0.62;
    scene.fill(Rect::new(x, y + size - head * 0.5, head, head * 0.78), head * 0.4, color);
    let stem_x = x + head - size * 0.1;
    scene.fill(Rect::new(stem_x, y - size * 0.25, size * 0.12, size * 1.25), size * 0.06, color);
    scene.fill(Rect::new(stem_x, y - size * 0.25, size * 0.45, size * 0.14), size * 0.07, color);
}

// lo que necesita la mascota de cada tema: la imagen, columnas, filas, cuadros, segundos por cuadro y si va en redondo.
// Original no baila en la app, así que usa la Miku original
#[cfg(windows)]
pub(crate) fn pet_art(skin: Skin) -> (&'static [u8], u32, u32, u32, f32, bool) {
    let sheet = |bytes: &'static [u8], s: Sheet, round: bool| (bytes, s.cols, s.rows, s.frames, s.frame_secs, round);
    match skin {
        Skin::Miku => sheet(TEAL_SHEET, TEAL, false),
        Skin::Nakano => (NAKANO_DANCER, 1, 1, 1, 0.1, false),
        Skin::Marin => sheet(DANCER_MARIN, MARIN_SHEET, false),
        Skin::Ado => sheet(DANCER_ADO, ADO_SHEET, false),
        Skin::Mai => sheet(DANCER_MAI, MAI_SHEET, true),
        Skin::Mochy | Skin::Original | Skin::Custom => sheet(ORIGINAL_SHEET, ORIGINAL, false),
    }
}

// el personaje propio: si es un GIF, sus cuadros se juntan en una hoja como las de los temas
fn custom_art(bytes: &[u8]) -> (Decoded, Option<Sheet>) {
    let Some(frames) = crate::frames::animated(bytes, 256, 120) else { return (None, None) };
    let count = frames.images.len() as u32;
    let cols = (count as f32).sqrt().ceil().max(1.0) as u32;
    let rows = count.div_ceil(cols).max(1);
    let (width, height) = (frames.width * cols, frames.height * rows);
    let mut all = vec![0u8; (width * height * 4) as usize];
    let line = (frames.width * 4) as usize;
    for (i, image) in frames.images.iter().enumerate() {
        let (left, top) = (i as u32 % cols * frames.width, i as u32 / cols * frames.height);
        for y in 0..frames.height {
            let from = y as usize * line;
            let to = (((top + y) * width + left) * 4) as usize;
            all[to..to + line].copy_from_slice(&image[from..from + line]);
        }
    }
    premultiply(&mut all);
    let sheet = (count > 1).then(|| Sheet { cols, rows, frames: count, frame_secs: frames.secs, aspect: frames.width as f32 / frames.height as f32, px: (width as f32, height as f32) });
    (Some((width, height, all)), sheet)
}

fn premultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u16;
        for ch in &mut px[..3] {
            *ch = ((*ch as u16 * a + 127) / 255) as u8;
        }
    }
}

// carga la imagen personalizada desde AppData/Mochy/custom_<name>.(jpg|png|gif|webp)
pub(crate) fn load_custom_file(name: &str) -> Option<Vec<u8>> {
    let base = mochy_core::profiles::base_dir();
    for ext in &["jpg", "jpeg", "png", "gif", "webp"] {
        if let Ok(data) = std::fs::read(base.join(format!("{name}.{ext}"))) {
            return Some(data);
        }
    }
    None
}

// la foto de la esfera del panel de volumen: la misma que la perilla del reproductor. La de Personalización solo
// vale en el tema personalizado, y el tema Original no lleva ninguna
#[cfg(windows)]
pub(crate) fn osd_photo(skin: Skin) -> Option<Vec<u8>> {
    let theme = match skin {
        Skin::Mochy => KNOB_MOCHY,
        Skin::Miku => KNOB_MIKU,
        Skin::Nakano => KNOB_NAKANO,
        Skin::Mai => CHIBI_MAI,
        Skin::Marin => CHIBI_MARIN,
        Skin::Ado => CHIBI_ADO,
        Skin::Custom => return Some(load_custom_file("custom_chibi").unwrap_or_else(|| CHIBI_ORIGINAL.to_vec())),
        Skin::Original => return None,
    };
    Some(theme.to_vec())
}

// el color del aro de esa esfera, de 0 a 255, el mismo que pinta seekbar::bar
#[cfg(windows)]
pub(crate) fn osd_ring(skin: Skin) -> [f32; 3] {
    let hex: u32 = match skin {
        Skin::Miku => 0x39c5bb,
        Skin::Nakano => 0xf2a0b4,
        Skin::Mai => 0x8a8f99,
        Skin::Marin => 0xf2b038,
        Skin::Ado => 0x1f7a90,
        Skin::Custom => {
            let c = crate::theme::custom_accent();
            return [c.r * 255.0, c.g * 255.0, c.b * 255.0];
        }
        Skin::Original => 0xffffff,
        Skin::Mochy => 0xd2b48c,
    };
    [(hex >> 16) as f32, ((hex >> 8) & 255) as f32, (hex & 255) as f32]
}

// descomprime y premultiplica; se puede llamar desde cualquier hilo
fn decode(bytes: &[u8]) -> Decoded {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut rgba = img.into_raw();
    premultiply(&mut rgba);
    Some((w, h, rgba))
}

fn upload(gpu: &Gpu, renderer: &mut Renderer, bytes: &[u8]) -> Option<ImageId> {
    let (w, h, rgba) = decode(bytes)?;
    Some(renderer.upload_image_premul(gpu, w, h, &rgba))
}
