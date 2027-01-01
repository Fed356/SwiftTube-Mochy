// SwiftTube: el overlay de letras. Una tarjeta flotante sobre el escritorio, hermana de la ventanita de avisos: carátula,
// título, botones, la línea que se está cantando, la que sigue y la barra de tiempo. Se arrastra para moverla y con clic
// derecho se bloquea. La app solo le manda la canción, su letra y el reloj; él avanza solo entre aviso y aviso.
use crate::gfx::LYRIC_FONTS;
use crate::media_keys::{push, MediaKey};
use crate::neon::{blend, palette, CYAN};
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::Instant;

// la letra en el escritorio, que comparte con la tarjeta la canción, el reloj y el dibujo de las letras
pub(crate) mod desk;

// cómo se ve y cómo se comporta, según los ajustes
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Config {
    pub locked: bool,
    // lo opacos que son el fondo y las letras, de 0 a 1
    pub back: f32,
    pub ink: f32,
    // la tipografía de Ajustes → Lyrics: 0 la normal, del 1 al 5 las otras
    pub face: u8,
    // 0 sin neón, 1 cian, 2 un color de la canción, 3 varios
    pub neon: u8,
    // solo se ve en el escritorio: las ventanas lo tapan, como la mascota en ese modo
    pub desktop_only: bool,
    // el tamaño de la letra que se canta, de 0.7 a 1.6 veces el normal
    pub text_size: f32,
    // el ajuste "Efecto de ola", para la barra de la canción
    pub wave: bool,
}

// la carátula ya preparada
#[derive(Clone)]
struct Cover {
    url: String,
    picture: Arc<image::DynamicImage>,
    tones: [[f32; 3]; 3],
}

// la carátula ya ajustada al tamaño de la tarjeta: la miniatura y el fondo
struct Scaled {
    url: String,
    width: i32,
    thumb: Vec<u8>,
    back: Vec<u8>,
}

// lo que suena y su letra
pub(crate) struct Song {
    pub title: String,
    pub artist: String,
    pub cover: String,
    // cuándo empieza y termina cada línea, en segundos
    pub lines: Vec<(f64, f64, String)>,
    // lo que se lee cuando no hay líneas que seguir
    pub note: &'static str,
}

#[derive(Clone, Copy)]
struct Clock {
    position: f64,
    offset: f64,
    duration: f64,
    playing: bool,
    at: Instant,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
static SONG: Mutex<Option<Arc<Song>>> = Mutex::new(None);
static SONG_KEY: AtomicU64 = AtomicU64::new(u64::MAX);
static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);
// un sitio pedido desde Ajustes: 1 arriba, 2 centro, 3 abajo
static PLACE: AtomicU8 = AtomicU8::new(0);

// se llama en cada vuelta de la app: None lo cierra
pub(crate) fn apply(config: Option<Config>) {
    if let Ok(mut current) = CONFIG.lock() {
        *current = config;
    }
    if config.is_some() && !RUNNING.swap(true, Ordering::SeqCst) {
        let started = std::thread::Builder::new().name("swifttube-overlay".into()).spawn(|| {
            run();
            RUNNING.store(false, Ordering::SeqCst);
        });
        if started.is_err() {
            RUNNING.store(false, Ordering::SeqCst);
        }
    }
}

// la canción solo se vuelve a armar cuando cambia su clave
pub(crate) fn song_is(key: u64) -> bool {
    SONG_KEY.load(Ordering::SeqCst) == key
}

pub(crate) fn set_song(key: u64, song: Song) {
    if let Ok(mut current) = SONG.lock() {
        *current = Some(Arc::new(song));
        SONG_KEY.store(key, Ordering::SeqCst);
    }
}

pub(crate) fn set_clock(position: f64, offset: f64, duration: f64, playing: bool) {
    if let Ok(mut clock) = CLOCK.lock() {
        *clock = Some(Clock { position, offset, duration, playing, at: Instant::now() });
    }
}

pub(crate) fn place(which: u8) {
    PLACE.store(which + 1, Ordering::SeqCst);
}

// ---------- el dibujo ----------

// medidas a 100% de escala
const WIDTH: f32 = 460.0;
const HEIGHT: f32 = 190.0;
const RADIUS: f32 = 18.0;
const TICK_MS: u32 = 33;
// cuánto se puede encoger y agrandar la tarjeta arrastrando su esquina, respecto al tamaño normal
const MIN_ZOOM: f32 = 0.7;
const MAX_ZOOM: f32 = 1.8;
// la esquina de abajo a la derecha que se agarra para cambiar el tamaño
const GRIP: f32 = 20.0;

#[derive(Clone, Copy)]
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    fn has(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Clone, Copy)]
struct Layout {
    width: i32,
    height: i32,
    thumb: Rect,
    title: Rect,
    artist: Rect,
    // anterior, pausa o seguir, siguiente
    buttons: [Rect; 3],
    line: Rect,
    next: Rect,
    bar: Rect,
    grip: Rect,
}

// todo lo que depende del tamaño: las medidas, la escala y los iconos ya al tamaño de los botones
struct View {
    layout: Layout,
    scale: f32,
    icons: Rc<[Option<Vec<u8>>; 3]>,
}

fn view(dpi: f32, zoom: f32) -> View {
    let scale = dpi * zoom;
    let size = (14.0 * scale).round() as u32;
    let icon = |bytes: &[u8]| crate::notify::load_icon(bytes, size);
    let icons = [icon(include_bytes!("icono-anterior.png")), icon(include_bytes!("icono-pausa.png")), icon(include_bytes!("icono-siguiente.png"))];
    View { layout: layout(scale), scale, icons: Rc::new(icons) }
}

fn layout(scale: f32) -> Layout {
    let px = |v: f32| (v * scale).round() as i32;
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect { left: px(x), top: px(y), right: px(x + w), bottom: px(y + h) };
    let button = |i: f32| rect(WIDTH - 16.0 - 102.0 + i * 36.0, 23.0, 30.0, 30.0);
    Layout {
        width: px(WIDTH),
        height: px(HEIGHT),
        thumb: rect(16.0, 14.0, 48.0, 48.0),
        title: rect(76.0, 17.0, 246.0, 22.0),
        artist: rect(76.0, 39.0, 246.0, 19.0),
        buttons: [button(0.0), button(1.0), button(2.0)],
        line: rect(16.0, 72.0, WIDTH - 32.0, 68.0),
        next: rect(16.0, 144.0, WIDTH - 32.0, 22.0),
        bar: rect(16.0, 174.0, WIDTH - 32.0, 4.0),
        grip: rect(WIDTH - GRIP, HEIGHT - GRIP, GRIP, GRIP),
    }
}

type Rgb = [f32; 3];
const WHITE: Rgb = [255.0, 255.0, 255.0];

// pone un color encima, con la transparencia ya multiplicada como la pide windows
fn over(pixel: &mut u32, color: Rgb, alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return;
    }
    let under = *pixel;
    let mix = |shift: u32, top: f32| {
        let below = ((under >> shift) & 255) as f32;
        (top * alpha + below * (1.0 - alpha)).round().clamp(0.0, 255.0) as u32
    };
    *pixel = (mix(24, 255.0) << 24) | (mix(16, color[0]) << 16) | (mix(8, color[1]) << 8) | mix(0, color[2]);
}

// cuánto de un píxel cae dentro de un rectángulo de esquinas redondas
fn coverage(x: i32, y: i32, rect: Rect, radius: f32) -> f32 {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let dx = (rect.left as f32 + radius - px).max(px - (rect.right as f32 - radius)).max(0.0);
    let dy = (rect.top as f32 + radius - py).max(py - (rect.bottom as f32 - radius)).max(0.0);
    if dx > 0.0 && dy > 0.0 {
        (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn fill(canvas: &mut [u32], width: i32, rect: Rect, radius: f32, color: Rgb, alpha: f32) {
    for y in rect.top.max(0)..rect.bottom {
        for x in rect.left.max(0)..rect.right.min(width) {
            if let Some(p) = canvas.get_mut((y * width + x) as usize) {
                over(p, color, alpha * coverage(x, y, rect, radius));
            }
        }
    }
}

fn paste(canvas: &mut [u32], width: i32, at: Rect, rgba: &[u8], radius: f32, opacity: f32) {
    let (w, h) = (at.right - at.left, at.bottom - at.top);
    if w <= 0 || h <= 0 || rgba.len() < (w * h * 4) as usize {
        return;
    }
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if let Some(p) = canvas.get_mut(((at.top + y) * width + at.left + x) as usize) {
                let alpha = rgba[i + 3] as f32 / 255.0 * opacity * coverage(at.left + x, at.top + y, at, radius);
                over(p, [rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32], alpha);
            }
        }
    }
}

// un triángulo de "reproducir", suavizado mirando 4x4 puntos por píxel
fn play_icon(canvas: &mut [u32], width: i32, at: Rect, opacity: f32) {
    let (w, h) = ((at.right - at.left) as f32, (at.bottom - at.top) as f32);
    let (left, top, side) = (at.left as f32 + w * 0.36, at.top as f32 + h * 0.28, h * 0.44);
    for y in at.top..at.bottom {
        for x in at.left..at.right {
            let mut hits = 0;
            for k in 0..16 {
                let px = x as f32 + (k % 4) as f32 / 4.0 + 0.125 - left;
                let py = y as f32 + (k / 4) as f32 / 4.0 + 0.125 - top;
                if px >= 0.0 && py >= 0.0 && py <= side && px <= side * 0.9 * (1.0 - (py / side * 2.0 - 1.0).abs()) {
                    hits += 1;
                }
            }
            if let Some(p) = canvas.get_mut((y * width + x) as usize) {
                over(p, WHITE, opacity * hits as f32 / 16.0);
            }
        }
    }
}

// desenfoque de caja en las dos direcciones, para el resplandor y la sombra de las letras
fn soften(mask: &[u8], width: usize, height: usize, radius: usize) -> Vec<u8> {
    let n = (2 * radius + 1) as u32;
    let mut source = mask.to_vec();
    let mut out = vec![0u8; mask.len()];
    let line = |src: &[u8], dst: &mut [u8], start: usize, step: usize, len: usize| {
        let at = |i: isize| if i < 0 || i >= len as isize { 0 } else { src[start + i as usize * step] as u32 };
        let r = radius as isize;
        let mut sum: u32 = (-r..=r).map(at).sum();
        for i in 0..len {
            dst[start + i * step] = (sum / n) as u8;
            sum = sum + at(i as isize + r + 1) - at(i as isize - r);
        }
    };
    for _ in 0..2 {
        for y in 0..height {
            line(&source, &mut out, y * width, 1, width);
        }
        for x in 0..width {
            line(&out, &mut source, x, width, height);
        }
    }
    source
}

// los colores del neón (de izquierda a derecha) según lo elegido
fn neon_tones(mode: u8, song: Option<[Rgb; 3]>) -> Option<[Rgb; 3]> {
    let song = song.unwrap_or([CYAN; 3]);
    match mode {
        0 => None,
        2 => Some([song[0]; 3]),
        3 => Some(song),
        _ => Some([CYAN; 3]),
    }
}

// pinta unas letras a partir de su silueta: sombra para leerlas sobre cualquier fondo, resplandor si es neón y la letra
fn ink(canvas: &mut [u32], width: i32, mask: &[u8], scale: f32, neon: Option<[Rgb; 3]>, color: Rgb, opacity: f32) {
    let w = width.max(1) as usize;
    let h = canvas.len() / w;
    if mask.len() < w * h {
        return;
    }
    let shadow = soften(mask, w, h, (2.0 * scale).round().max(1.0) as usize);
    let drop = w * scale.round().max(1.0) as usize;
    for i in drop..canvas.len() {
        over(&mut canvas[i], [0.0; 3], (shadow[i - drop] as f32 / 255.0 * 1.3).min(1.0) * 0.6 * opacity);
    }
    let Some(tones) = neon else {
        for (p, m) in canvas.iter_mut().zip(mask) {
            over(p, color, *m as f32 / 255.0 * opacity);
        }
        return;
    };
    // el degradado va de la primera a la última columna que tiene letra
    let columns = || mask.iter().take(w * h).enumerate().filter(|(_, m)| **m > 0).map(|(i, _)| i % w);
    let (left, right) = (columns().min().unwrap_or(0), columns().max().unwrap_or(0));
    let row: Vec<Rgb> = (0..w).map(|x| blend(tones, x.saturating_sub(left) as f32 / (right - left).max(1) as f32)).collect();
    for (radius, strength) in [(9.0, 2.6), (3.0, 1.6)] {
        let glow = soften(mask, w, h, (radius * scale / 2.0).round().max(1.0) as usize);
        for (i, (p, g)) in canvas.iter_mut().zip(&glow).enumerate() {
            over(p, row[i % w], (*g as f32 / 255.0 * strength).min(0.9) * opacity);
        }
    }
    for (i, (p, m)) in canvas.iter_mut().zip(mask).enumerate() {
        over(p, neon_core(row[i % w]), *m as f32 / 255.0 * opacity);
    }
}

// el centro de un tubo de neón: casi blanco, apenas teñido
fn neon_core(tone: Rgb) -> Rgb {
    [tone[0] + (255.0 - tone[0]) * 0.5, tone[1] + (255.0 - tone[1]) * 0.5, tone[2] + (255.0 - tone[2]) * 0.5]
}

// el fondo: la carátula muy desenfocada y oscurecida, como en la ventanita
fn background(l: &Layout, art: Option<&[u8]>, scale: f32, opacity: f32) -> Vec<u32> {
    let (w, h) = (l.width.max(1) as usize, l.height.max(1) as usize);
    let mut pixels: Vec<Rgb> = match art.filter(|a| a.len() >= w * h * 3) {
        Some(a) => a.chunks_exact(3).take(w * h).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect(),
        None => vec![[42.0, 40.0, 48.0]; w * h],
    };
    crate::popup::blur(&mut pixels, w, h, (16.0 * scale).round() as usize);
    let whole = Rect { left: 0, top: 0, right: l.width, bottom: l.height };
    let radius = RADIUS * scale;
    let mut canvas = vec![0u32; w * h];
    for (i, (p, c)) in canvas.iter_mut().zip(pixels).enumerate() {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let luma = c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
        let dim = (70.0 / luma.max(1.0)).min(0.75);
        let cover = coverage(x, y, whole, radius);
        // nunca del todo transparente dentro de la tarjeta: windows dejaría pasar el clic y no se podría arrastrar
        let alpha = if cover > 0.5 { opacity.max(1.0 / 255.0) * cover } else { opacity * cover };
        over(p, [c[0] * dim, c[1] * dim, c[2] * dim], alpha);
    }
    canvas
}

// ---------- la ventana ----------

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Size {
    width: i32,
    height: i32,
}

#[repr(C)]
struct Blend {
    op: u8,
    flags: u8,
    alpha: u8,
    format: u8,
}

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    x_per_meter: i32,
    y_per_meter: i32,
    used: u32,
    important: u32,
    colors: [u32; 1],
}

#[repr(C)]
struct WndClass {
    style: u32,
    wnd_proc: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct Msg {
    hwnd: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    x: i32,
    y: i32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn CreateWindowExW(ex_style: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: *mut c_void, menu: *mut c_void, instance: *mut c_void, param: *mut c_void) -> *mut c_void;
    fn DefWindowProcW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
    fn ShowWindow(hwnd: *mut c_void, command: i32) -> i32;
    fn DestroyWindow(hwnd: *mut c_void) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    fn SetTimer(hwnd: *mut c_void, id: usize, elapse: u32, callback: *const c_void) -> usize;
    fn SetWindowPos(hwnd: *mut c_void, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn UpdateLayeredWindow(hwnd: *mut c_void, screen: *mut c_void, position: *const Point, size: *const Size, source: *mut c_void, source_point: *const Point, key: u32, blend: *const Blend, flags: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, ini: u32) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> *mut c_void;
    fn GetClassNameW(hwnd: *mut c_void, name: *mut u16, max: i32) -> i32;
    fn SetCursor(cursor: *mut c_void) -> *mut c_void;
    fn SetCapture(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseCapture() -> i32;
    fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    fn CreatePopupMenu() -> *mut c_void;
    fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: *mut c_void, flags: u32, x: i32, y: i32, reserved: i32, hwnd: *mut c_void, rect: *const Rect) -> i32;
    fn DestroyMenu(menu: *mut c_void) -> i32;
    fn DrawTextW(hdc: *mut c_void, text: *const u16, len: i32, rect: *mut Rect, format: u32) -> i32;
    fn GetDpiForSystem() -> u32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn CreateDIBSection(hdc: *mut c_void, info: *const BitmapInfo, usage: u32, bits: *mut *mut c_void, section: *mut c_void, offset: u32) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn GdiFlush() -> i32;
    fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out_precision: u32, clip_precision: u32, quality: u32, pitch: u32, face: *const u16) -> *mut c_void;
    fn AddFontMemResourceEx(data: *const c_void, size: u32, reserved: *mut c_void, count: *mut u32) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

// las tipografías incluidas se registran una vez, solo para este programa
fn register_fonts() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for bytes in LYRIC_FONTS {
            let mut count = 0u32;
            unsafe { AddFontMemResourceEx(bytes.as_ptr().cast(), bytes.len() as u32, std::ptr::null_mut(), &mut count) };
        }
    });
}

// cómo conoce windows cada tipografía, y su grosor
fn gdi_face(face: u8) -> (&'static str, i32) {
    match face {
        1 => ("Press Start 2P", 400),
        2 => ("Kalam", 400),
        3 => ("Poppins SemiBold", 600),
        4 => ("Bebas Neue", 400),
        5 => ("Cabin Sketch", 400),
        6 => ("Turret Road", 400),
        7 => ("Bungee Shade", 400),
        8 => ("Pilowlava", 400),
        9 => ("Outward", 400),
        _ => ("Segoe UI", 600),
    }
}

// la de minecraft es muy ancha y la bebas muy angosta: se ajustan para que se lean parecido
fn size_factor(face: u8) -> f32 {
    match face {
        1 => 0.72,
        4 => 1.15,
        8 => 0.8,
        9 => 1.4,
        _ => 1.0,
    }
}

// una imagen de 32 bits en memoria donde windows escribe las letras en blanco sobre negro
struct Surface {
    dc: *mut c_void,
    bitmap: *mut c_void,
    old: *mut c_void,
    bits: *mut u32,
    len: usize,
}

impl Surface {
    unsafe fn new(width: i32, height: i32) -> Option<Surface> {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        // alto negativo: las filas van de arriba hacia abajo
        let info = BitmapInfo { size: 40, width, height: -height, planes: 1, bit_count: 32, compression: 0, image_size: 0, x_per_meter: 0, y_per_meter: 0, used: 0, important: 0, colors: [0] };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        Some(Surface { dc, bitmap, old, bits: bits.cast(), len: (width * height) as usize })
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }

    // la silueta de lo dibujado (y deja el lienzo limpio)
    fn take_mask(&mut self) -> Vec<u8> {
        unsafe { GdiFlush() };
        let pixels = self.pixels();
        let mask = pixels.iter().map(|p| (p >> 8) as u8).collect();
        pixels.fill(0);
        mask
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

const CENTER: u32 = 0x0001;
const RIGHT: u32 = 0x0002;
const MIDDLE: u32 = 0x0004;
const WRAP: u32 = 0x0010;
const ONE_LINE: u32 = 0x0020;
const MEASURE: u32 = 0x0400;
const PLAIN: u32 = 0x0800;
const ELLIPSIS: u32 = 0x8000;

unsafe fn font(face: u8, size: f32) -> *mut c_void {
    let (name, weight) = gdi_face(face);
    // calidad 4: suavizado en grises, que es lo que sirve como silueta
    CreateFontW(-(size.round() as i32), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, wide(name).as_ptr())
}

unsafe fn write(dc: *mut c_void, face: u8, size: f32, value: &str, mut rect: Rect, format: u32) {
    let handle = font(face, size);
    let old = SelectObject(dc, handle);
    SetBkMode(dc, 1);
    SetTextColor(dc, 0x00FF_FFFF);
    DrawTextW(dc, wide(value).as_ptr(), -1, &mut rect, format | PLAIN);
    SelectObject(dc, old);
    DeleteObject(handle);
}

// la línea que se canta: del tamaño elegido en Ajustes, o más chica si no cabe en dos renglones, centrada en alto
unsafe fn write_line(dc: *mut c_void, face: u8, scale: f32, text_size: f32, value: &str, area: Rect, align: u32) {
    let room = area.bottom - area.top;
    let text = wide(value);
    let mut size = 27.0 * text_size;
    loop {
        let handle = font(face, size * scale * size_factor(face));
        let old = SelectObject(dc, handle);
        let mut needed = area;
        DrawTextW(dc, text.as_ptr(), -1, &mut needed, align | WRAP | PLAIN | MEASURE);
        let height = needed.bottom - needed.top;
        let fits = height <= room;
        let smallest = size <= 12.0;
        if fits || smallest {
            SetBkMode(dc, 1);
            SetTextColor(dc, 0x00FF_FFFF);
            let top = area.top + (room - height.min(room)) / 2;
            let mut rect = Rect { top, ..area };
            DrawTextW(dc, text.as_ptr(), -1, &mut rect, align | WRAP | PLAIN);
        }
        SelectObject(dc, old);
        DeleteObject(handle);
        if fits || smallest {
            break;
        }
        size *= 0.87;
    }
}

// en pausa: cuánto está levantada cada una de las tres notas, de 0 a 1. Saltan de una en una, sin parar
fn note_hops() -> [f32; 3] {
    static BORN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    // cada salto dura 0.4 s
    let turn = (BORN.get_or_init(Instant::now).elapsed().as_secs_f32() / 0.4) % 3.0;
    std::array::from_fn(|i| {
        let local = turn - i as f32;
        if (0.0..1.0).contains(&local) { (local * std::f32::consts::PI).sin() } else { 0.0 }
    })
}

// las tres notas por separado, cada una a su altura
unsafe fn write_notes(dc: *mut c_void, face: u8, scale: f32, text_size: f32, area: Rect, hops: [f32; 3], align: u32) {
    let size = 27.0 * text_size * scale * size_factor(face);
    let room = (area.bottom - area.top) as f32;
    let jump = (size * 0.5).min((room - size * 1.2) / 2.0).max(4.0 * scale);
    let step = (size * 2.2).round() as i32;
    // las tres juntas, pegadas al lado que toque (0 izquierda, RIGHT derecha, CENTER en medio)
    let middle = match align {
        CENTER => (area.left + area.right) / 2,
        RIGHT => area.right - step * 3 / 2,
        _ => area.left + step * 3 / 2,
    };
    for (i, hop) in hops.into_iter().enumerate() {
        let x = middle + (i as i32 - 1) * step;
        let up = (hop * jump).round() as i32;
        let rect = Rect { left: x - step / 2, top: area.top - up, right: x + step / 2, bottom: area.bottom - up };
        write(dc, face, size, "\u{266A}", rect, CENTER | ONE_LINE | MIDDLE);
    }
}

// la línea que toca ahora y la siguiente
fn lines_at(song: &Song, now: f64) -> (&str, &str) {
    if song.lines.is_empty() {
        return (song.note, "");
    }
    let after = song.lines.partition_point(|l| l.0 <= now);
    let next = song.lines.get(after).map_or("", |l| l.2.as_str());
    let current = match after.checked_sub(1).map(|i| &song.lines[i]) {
        // antes de la primera línea y en los descansos largos, notas musicales
        Some((_, end, words)) if now <= end + 5.0 || next.is_empty() => words.as_str(),
        _ => "\u{266A} \u{266A} \u{266A}",
    };
    (current, next)
}

struct State {
    // las medidas del tamaño actual, la escala de la pantalla y cuánto se agrandó la tarjeta
    view: RefCell<View>,
    dpi: f32,
    zoom: Cell<f32>,
    // mientras se cambia el tamaño: lo que falta entre el borde derecho y el cursor al agarrar la esquina
    sizing: Cell<Option<i32>>,
    // la carátula de la canción, cuando termina de bajar, y ajustada al tamaño de ahora
    cover: Arc<Mutex<Option<Cover>>>,
    scaled: RefCell<Option<Scaled>>,
    // en el modo escritorio: si el escritorio es lo que está al frente, y si el modo estaba encendido
    raised: Cell<Option<bool>>,
    desktop_only: Cell<bool>,
    wanted: RefCell<String>,
    // el fondo ya armado y para qué carátula y opacidad
    back: RefCell<(String, f32, Vec<u32>)>,
    // lo último que se dibujó, para no repetirlo: todo menos la barra, y la barra
    drawn: RefCell<String>,
    base: RefCell<Vec<u32>>,
    bar_drawn: RefCell<String>,
    // la ola de la barra: cuándo nació y su altura actual, de 0 a 1
    born: Instant,
    amp: Cell<f32>,
    changed: Cell<Instant>,
    shown_line: RefCell<String>,
    // mientras se arrastra: dónde se agarró, respecto a la esquina de la ventana
    grab: Cell<Option<(i32, i32)>>,
    ticks: Cell<u32>,
    menu_open: Cell<bool>,
}

thread_local! {
    static STATE: OnceCell<State> = const { OnceCell::new() };
}

fn config() -> Option<Config> {
    CONFIG.lock().ok().and_then(|c| *c)
}

fn now_playing() -> (f64, f64, f64, bool) {
    let Some(c) = CLOCK.lock().ok().and_then(|c| *c) else { return (0.0, 0.0, 0.0, false) };
    // entre un aviso de la app y el siguiente el reloj avanza solo, pero no más de unos segundos
    let ahead = if c.playing { c.at.elapsed().as_secs_f64().min(2.5) } else { 0.0 };
    let position = c.position + ahead;
    (position, position + c.offset, c.duration, c.playing)
}

// baja la carátula aparte; ajustarla al tamaño de la tarjeta se hace al dibujar
fn fetch_cover(url: String, slot: Arc<Mutex<Option<Cover>>>) {
    let _ = std::thread::Builder::new().name("swifttube-overlay-art".into()).spawn(move || {
        let Some(picture) = crate::notify::cover_bytes(&url).and_then(|b| image::load_from_memory(&b).ok()) else { return };
        let filter = image::imageops::FilterType::Triangle;
        let cells: Vec<Rgb> = picture.resize_to_fill(4, 4, filter).to_rgb8().into_raw().chunks_exact(3).map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]).collect();
        if let Ok(mut slot) = slot.lock() {
            *slot = Some(Cover { url, picture: Arc::new(picture), tones: palette(&cells) });
        }
    });
}

// la carátula al tamaño que tiene ahora la tarjeta; solo se rehace si cambió la carátula o el tamaño
fn fit_cover(state: &State, l: &Layout, cover: &Cover) {
    let mut scaled = state.scaled.borrow_mut();
    if scaled.as_ref().is_some_and(|s| s.url == cover.url && s.width == l.width) {
        return;
    }
    let filter = image::imageops::FilterType::Triangle;
    let side = ((l.thumb.right - l.thumb.left) as u32).max(1);
    let thumb = cover.picture.resize_to_fill(side, side, filter).to_rgba8().into_raw();
    let back = cover.picture.resize_to_fill((l.width as u32).max(1), (l.height as u32).max(1), filter).to_rgb8().into_raw();
    *scaled = Some(Scaled { url: cover.url.clone(), width: l.width, thumb, back });
}

// la ola sobre lo ya reproducido, con el borde suavizado: cada columna se mide en cuatro puntos
fn wave(canvas: &mut [u32], width: i32, bar: Rect, filled: i32, time: f32, rise: f32, color: Rgb, opacity: f32) {
    if filled < 4 || rise < 0.5 {
        return;
    }
    let base = (bar.top + bar.bottom) / 2;
    // al principio de la canción la ola es pequeña, porque casi no hay línea
    let rise = rise * (filled as f32 / (rise * 5.0)).min(1.0);
    for (phase, alpha) in [(2.4, 0.38), (0.0, 0.9)] {
        for i in 0..filled {
            let h: f32 = (0..4).map(|k| crate::wave::height((i as f32 + (k as f32 + 0.5) / 4.0) / filled as f32, time, phase)).sum::<f32>() / 4.0 * rise;
            let top = base as f32 - h;
            for y in (top.floor() as i32).max(0)..base {
                let cover = (y as f32 + 1.0 - top).clamp(0.0, 1.0);
                if let Some(p) = canvas.get_mut((y * width + bar.left + i) as usize) {
                    over(p, color, alpha * opacity * cover);
                }
            }
        }
    }
}

// arma la tarjeta y se la entrega a windows, solo si algo cambió
unsafe fn draw(hwnd: *mut c_void, state: &State, config: Config) {
    let Some(song) = SONG.lock().ok().and_then(|s| s.clone()) else { return };
    let view = state.view.borrow();
    let l = &view.layout;
    let (position, sung, duration, playing) = now_playing();
    let (line, next) = lines_at(&song, sung);
    // con la canción en pausa, las tres notas saltando ocupan el lugar de la línea
    let hops = (!playing && duration > 0.0).then(note_hops);
    let line = if hops.is_some() { "\u{266A} \u{266A} \u{266A}" } else { line };

    if *state.wanted.borrow() != song.cover {
        *state.wanted.borrow_mut() = song.cover.clone();
        if !song.cover.is_empty() {
            fetch_cover(song.cover.clone(), state.cover.clone());
        }
    }
    // la línea nueva entra con un fundido corto
    if *state.shown_line.borrow() != line {
        *state.shown_line.borrow_mut() = line.to_string();
        state.changed.set(Instant::now());
    }
    let fade = (state.changed.get().elapsed().as_secs_f32() / 0.22).min(1.0);

    let cover = state.cover.lock().ok().and_then(|c| c.clone()).filter(|c| c.url == song.cover);
    if let Some(c) = &cover {
        fit_cover(state, l, c);
    }
    let scaled = state.scaled.borrow();
    let art = scaled.as_ref().filter(|s| cover.as_ref().is_some_and(|c| c.url == s.url) && s.width == l.width);
    let ready = art.map_or(String::new(), |s| s.url.clone());
    let neon = neon_tones(config.neon, cover.as_ref().map(|c| c.tones));
    let part = if duration > 0.0 { (position / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let filled = ((l.bar.right - l.bar.left) as f32 * part).round() as i32;
    let look = format!(
        "{hops:.2?}|{}|{}|{line}|{next}|{ready}|{playing}|{fade:.2}|{}|{}|{:?}|{:?}|{}|{}",
        song.title, song.artist, config.back, config.ink, config.face, config.neon, l.width, config.text_size
    );
    // la ola sube mientras la canción avanza y se aplana en pausa
    let target = if config.wave && playing { 1.0 } else { 0.0 };
    let mut amp = state.amp.get() + (target - state.amp.get()) * 0.1;
    if (amp - target).abs() < 0.01 {
        amp = target;
    }
    state.amp.set(amp);
    let time = state.born.elapsed().as_secs_f32();
    let bar_look = format!("{filled}|{amp:.2}|{}", if amp > 0.0 { time } else { 0.0 });
    let fresh = *state.drawn.borrow() != look;
    if !fresh && *state.bar_drawn.borrow() == bar_look {
        return;
    }
    *state.bar_drawn.borrow_mut() = bar_look;
    let width = l.width;
    let scale = view.scale;

    // todo lo que no es la barra solo se vuelve a armar cuando cambia
    if fresh {
    {
        let mut back = state.back.borrow_mut();
        if back.0 != ready || back.1 != config.back || back.2.is_empty() {
            *back = (ready.clone(), config.back, background(l, art.map(|s| s.back.as_slice()), view.scale, config.back));
        }
    }
    let mut canvas = state.back.borrow().2.clone();

    let Some(mut pen) = Surface::new(l.width, l.height) else { return };
    // el título, el artista y la línea que viene, con la letra del sistema salvo la que viene
    write(pen.dc, 0, 16.0 * scale, &song.title, l.title, ONE_LINE | MIDDLE | ELLIPSIS);
    let header = pen.take_mask();
    ink(&mut canvas, width, &header, scale, None, WHITE, config.ink);
    write(pen.dc, 0, 13.0 * scale, &song.artist, l.artist, ONE_LINE | MIDDLE | ELLIPSIS);
    // la que sigue crece un poco con el tamaño elegido, pero la caja es de un solo renglón
    let next_size = (16.0 * config.text_size).clamp(12.0, 19.0);
    write(pen.dc, config.face, next_size * scale * size_factor(config.face), next, l.next, CENTER | ONE_LINE | MIDDLE | ELLIPSIS);
    let soft = pen.take_mask();
    ink(&mut canvas, width, &soft, scale, None, WHITE, config.ink * 0.62);

    match hops {
        Some(hops) => write_notes(pen.dc, config.face, scale, config.text_size, l.line, hops, CENTER),
        None => write_line(pen.dc, config.face, scale, config.text_size, line, l.line, CENTER),
    }
    let words = pen.take_mask();
    ink(&mut canvas, width, &words, scale, neon, WHITE, config.ink * (0.25 + 0.75 * fade));

    let round = 10.0 * scale;
    match art {
        Some(c) => paste(&mut canvas, width, l.thumb, &c.thumb, round, config.ink),
        None => fill(&mut canvas, width, l.thumb, round, WHITE, 0.12 * config.ink),
    }
    for (i, b) in l.buttons.into_iter().enumerate() {
        fill(&mut canvas, width, b, (b.right - b.left) as f32 / 2.0, WHITE, 0.14 * config.ink);
        if i == 1 && !playing {
            play_icon(&mut canvas, width, b, config.ink);
        } else if let Some(icon) = &view.icons[i] {
            let size = (14.0 * scale).round() as i32;
            let (left, top) = ((b.left + b.right - size) / 2, (b.top + b.bottom - size) / 2);
            paste(&mut canvas, width, Rect { left, top, right: left + size, bottom: top + size }, icon, 0.0, config.ink);
        }
    }
    *state.base.borrow_mut() = canvas;
    *state.drawn.borrow_mut() = look;
    }

    let mut canvas = state.base.borrow().clone();
    if canvas.len() != (l.width * l.height) as usize {
        return;
    }
    let lit = neon.map_or(WHITE, |tones| tones[0]);
    wave(&mut canvas, width, l.bar, filled, time, 11.0 * scale * amp, lit, config.ink);
    let thick = (l.bar.bottom - l.bar.top) as f32 / 2.0;
    fill(&mut canvas, width, l.bar, thick, WHITE, 0.24 * config.ink);
    if filled > 0 {
        fill(&mut canvas, width, Rect { right: l.bar.left + filled, ..l.bar }, thick, lit, 0.95 * config.ink);
    }
    // la esquina para cambiar el tamaño, seis puntitos en triángulo
    let dot = (2.0 * scale).round().max(2.0) as i32;
    let step = (4.0 * scale).round().max(3.0) as i32;
    let inset = (9.0 * scale).round() as i32;
    for (i, j) in [(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)] {
        let (right, bottom) = (l.width - inset - i * step, l.height - inset - j * step);
        fill(&mut canvas, width, Rect { left: right - dot, top: bottom - dot, right, bottom }, dot as f32 / 2.0, WHITE, 0.4 * config.ink);
    }

    let Some(mut pen) = Surface::new(l.width, l.height) else { return };
    pen.pixels().copy_from_slice(&canvas);
    // se guarda lo último dibujado, para deshacerlo en polvo al quitar la tarjeta
    LAST.with(|last| *last.borrow_mut() = (canvas.clone(), width));
    let size = Size { width: l.width, height: l.height };
    let origin = Point { x: 0, y: 0 };
    // mezcla con la transparencia de cada píxel
    let blend = Blend { op: 0, flags: 0, alpha: 255, format: 1 };
    UpdateLayeredWindow(hwnd, std::ptr::null_mut(), std::ptr::null(), &size, pen.dc, &origin, 0, &blend, 2);
}

fn position_file() -> std::path::PathBuf {
    mochy_core::profiles::base_dir().join("overlay.txt")
}

// dónde se dejó la tarjeta y qué tan grande; los archivos viejos no traen el tamaño
fn saved() -> Option<(i32, i32, f32)> {
    let text = std::fs::read_to_string(position_file()).ok()?;
    let mut parts = text.split_whitespace();
    let (x, y) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let zoom = parts.next().and_then(|z| z.parse().ok()).unwrap_or(1.0);
    Some((x, y, zoom))
}

unsafe fn save(hwnd: *mut c_void, zoom: f32) {
    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(hwnd, &mut rect) != 0 {
        let _ = std::fs::write(position_file(), format!("{} {} {zoom:.2}", rect.left, rect.top));
    }
}

// lo más grande que puede ser la tarjeta: el tope, o el ancho del escritorio si es menor
unsafe fn max_zoom(dpi: f32) -> f32 {
    let area = work_area();
    let room = (area.right - area.left) as f32 / (WIDTH * dpi);
    MAX_ZOOM.min(room).max(MIN_ZOOM)
}

// cambia el tamaño de la tarjeta dejando fija su esquina de arriba a la izquierda
unsafe fn set_zoom(hwnd: *mut c_void, state: &State, zoom: f32) {
    let zoom = ((zoom.clamp(MIN_ZOOM, max_zoom(state.dpi)) * 100.0).round()) / 100.0;
    if (zoom - state.zoom.get()).abs() < 0.005 {
        return;
    }
    state.zoom.set(zoom);
    let fresh = view(state.dpi, zoom);
    SetWindowPos(hwnd, 0, 0, 0, fresh.layout.width, fresh.layout.height, 0x0002 | 0x0004 | 0x0010);
    *state.view.borrow_mut() = fresh;
    // el fondo y lo dibujado eran de otro tamaño
    state.back.borrow_mut().2.clear();
    state.drawn.borrow_mut().clear();
}

// arrastrando la esquina: el ancho sigue al cursor, con los límites
unsafe fn resize_to_cursor(hwnd: *mut c_void, state: &State, offset: i32) {
    let mut point = Point { x: 0, y: 0 };
    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if GetCursorPos(&mut point) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
        return;
    }
    let wanted = (point.x + offset - rect.left) as f32;
    set_zoom(hwnd, state, wanted / (WIDTH * state.dpi));
}

unsafe fn end_sizing(hwnd: *mut c_void, state: &State) {
    if state.sizing.take().is_some() {
        ReleaseCapture();
        save(hwnd, state.zoom.get());
    }
}

// el escritorio sin la barra de tareas
unsafe fn work_area() -> Rect {
    let mut area = Rect { left: 0, top: 0, right: 1280, bottom: 720 };
    SystemParametersInfoW(0x0030, 0, (&mut area as *mut Rect).cast(), 0);
    area
}

// 1 arriba, 2 centro, 3 abajo, siempre centrado a lo ancho
unsafe fn spot(which: u8, width: i32, height: i32) -> (i32, i32) {
    let area = work_area();
    let margin = height / 8;
    let x = (area.left + area.right - width) / 2;
    let y = match which {
        1 => area.top + margin,
        2 => (area.top + area.bottom - height) / 2,
        _ => area.bottom - height - margin,
    };
    (x, y)
}

// siempre encima, pero debajo de la ventanita de avisos si está en pantalla
unsafe fn keep_on_top(hwnd: *mut c_void) {
    let popup = crate::popup::window();
    let after = if popup.is_null() { -1 } else { popup as isize };
    SetWindowPos(hwnd, after, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
}

// en el modo escritorio las ventanas lo tapan, pero al mostrar el escritorio tiene que seguir viéndose
unsafe fn arrange(hwnd: *mut c_void, raised: &Cell<Option<bool>>) {
    let front = GetForegroundWindow();
    if front == hwnd {
        return;
    }
    let mut name = [0u16; 64];
    let length = GetClassNameW(front, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&name[..length.min(name.len())]);
    // la barra de tareas y el menú de las propias letras no cambian nada
    if (class == "Shell_TrayWnd" || class.starts_with("SwiftTubeLetras")) && raised.get().is_some() {
        return;
    }
    // con otro monitor, el escritorio puede tener el foco mientras un programa sigue encima
    let desktop = (class == "Progman" || class == "WorkerW") && !crate::desktop::covered(hwnd, front);
    if raised.get() == Some(desktop) {
        return;
    }
    raised.set(Some(desktop));
    if desktop {
        keep_on_top(hwnd);
    } else {
        SetWindowPos(hwnd, -2, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
        SetWindowPos(hwnd, 1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
    }
}

unsafe fn button_down() -> bool {
    // 23: los botones del ratón están intercambiados
    let key = if GetSystemMetrics(23) != 0 { 0x02 } else { 0x01 };
    GetAsyncKeyState(key) < 0
}

unsafe fn follow(hwnd: *mut c_void, grab: (i32, i32)) {
    let mut point = Point { x: 0, y: 0 };
    if GetCursorPos(&mut point) != 0 {
        SetWindowPos(hwnd, 0, point.x - grab.0, point.y - grab.1, 0, 0, 0x0001 | 0x0004 | 0x0010);
    }
}

unsafe fn drop_card(hwnd: *mut c_void, state: &State) {
    if state.grab.take().is_some() {
        ReleaseCapture();
        save(hwnd, state.zoom.get());
    }
}

// el menú del clic derecho
unsafe fn menu(hwnd: *mut c_void, state: &State) {
    let Some(config) = config() else { return };
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let lock = wide(if config.locked { "Desbloquear" } else { "Bloquear" });
    AppendMenuW(menu, 0, 1, lock.as_ptr());
    let hide = wide("Ocultar overlay");
    AppendMenuW(menu, 0, 2, hide.as_ptr());
    let original = wide("Tamaño original");
    AppendMenuW(menu, 0, 3, original.as_ptr());
    let mut point = Point { x: 0, y: 0 };
    GetCursorPos(&mut point);
    // sin esto el menú no se cierra al pulsar fuera
    SetForegroundWindow(hwnd);
    state.menu_open.set(true);
    // devuelve la opción elegida en vez de mandarla como mensaje
    let chosen = TrackPopupMenu(menu, 0x0100 | 0x0002, point.x, point.y, 0, hwnd, std::ptr::null());
    state.menu_open.set(false);
    PostMessageW(hwnd, 0, 0, 0);
    DestroyMenu(menu);
    // el cambio se aplica ya, y la app lo guarda en los ajustes
    match chosen {
        1 => {
            if let Ok(mut current) = CONFIG.lock() {
                if let Some(c) = current.as_mut() {
                    c.locked = !config.locked;
                }
            }
            push(MediaKey::OverlayLock(!config.locked));
        }
        2 => push(MediaKey::OverlayClose),
        3 => {
            set_zoom(hwnd, state, 1.0);
            save(hwnd, state.zoom.get());
        }
        _ => {}
    }
}

// lo que hace un clic en un botón o en la barra
unsafe fn click(state: &State, x: i32, y: i32) {
    let l = state.view.borrow().layout;
    let l = &l;
    for (key, rect) in [MediaKey::Previous, MediaKey::PlayPause, MediaKey::Next].into_iter().zip(l.buttons) {
        if rect.has(x, y) {
            push(key);
            return;
        }
    }
    if on_bar(l, x, y) && now_playing().2 > 0.0 {
        push(MediaKey::NoticeSeek(((x - l.bar.left) as f64 / (l.bar.right - l.bar.left).max(1) as f64).clamp(0.0, 1.0)));
    }
}

// la zona para pulsar la barra es más alta que la barra
fn on_bar(l: &Layout, x: i32, y: i32) -> bool {
    let extra = (l.bar.bottom - l.bar.top) * 2;
    Rect { top: l.bar.top - extra, bottom: l.bar.bottom + extra, ..l.bar }.has(x, y)
}

unsafe extern "system" fn wnd_proc(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize {
    const WM_DESTROY: u32 = 0x0002;
    const WM_SETCURSOR: u32 = 0x0020;
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const WM_TIMER: u32 = 0x0113;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONUP: u32 = 0x0205;
    match message {
        // pulsar no le quita el foco a lo que estés haciendo
        WM_MOUSEACTIVATE => return 3,
        // sobre la esquina del tamaño, y mientras se arrastra, el cursor es el de cambiar tamaño en diagonal
        WM_SETCURSOR => {
            let mut over_grip = false;
            if (lparam & 0xFFFF) == 1 {
                let mut point = Point { x: 0, y: 0 };
                let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                if GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                    over_grip = STATE.with(|s| s.get().is_some_and(|state| state.sizing.get().is_some() || state.view.borrow().layout.grip.has(point.x - rect.left, point.y - rect.top)));
                }
            }
            if over_grip {
                // 32642 es la flecha doble en diagonal
                SetCursor(LoadCursorW(std::ptr::null_mut(), 32642 as *const u16));
                return 1;
            }
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_TIMER | WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {}
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    let x = (lparam & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    STATE.with(|s| {
        let Some(state) = s.get() else { return };
        match message {
            WM_TIMER => {
                let Some(config) = config() else {
                    dust(hwnd, false);
                    DestroyWindow(hwnd);
                    return;
                };
                if let Some(grab) = state.grab.get() {
                    if button_down() {
                        follow(hwnd, grab);
                    } else {
                        drop_card(hwnd, state);
                    }
                }
                if let Some(offset) = state.sizing.get() {
                    if button_down() {
                        resize_to_cursor(hwnd, state, offset);
                    } else {
                        end_sizing(hwnd, state);
                    }
                }
                let which = PLACE.swap(0, Ordering::SeqCst);
                if which != 0 && !config.locked {
                    let (width, height) = {
                        let v = state.view.borrow();
                        (v.layout.width, v.layout.height)
                    };
                    let (x, y) = spot(which, width, height);
                    SetWindowPos(hwnd, 0, x, y, 0, 0, 0x0001 | 0x0004 | 0x0010);
                    save(hwnd, state.zoom.get());
                }
                draw(hwnd, state, config);
                let ticks = state.ticks.get().wrapping_add(1);
                state.ticks.set(ticks);
                let changed = state.desktop_only.replace(config.desktop_only) != config.desktop_only;
                if config.desktop_only {
                    if changed {
                        state.raised.set(None);
                    }
                    if (changed || ticks % 6 == 0) && !state.menu_open.get() {
                        arrange(hwnd, &state.raised);
                    }
                } else if (changed || ticks % 20 == 0) && !state.menu_open.get() {
                    state.raised.set(None);
                    keep_on_top(hwnd);
                }
            }
            WM_LBUTTONDOWN => {
                let l = state.view.borrow().layout;
                let l = &l;
                let locked = config().is_some_and(|c| c.locked);
                // la esquina de abajo a la derecha cambia el tamaño, aunque la posición esté bloqueada
                if l.grip.has(x, y) {
                    let mut point = Point { x: 0, y: 0 };
                    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                    if GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                        state.sizing.set(Some(rect.right - point.x));
                        SetCapture(hwnd);
                    }
                    return;
                }
                // desde cualquier sitio que no sea un botón ni la barra se arrastra
                if !locked && !l.buttons.iter().any(|b| b.has(x, y)) && !on_bar(l, x, y) {
                    let mut point = Point { x: 0, y: 0 };
                    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                    if GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                        state.grab.set(Some((point.x - rect.left, point.y - rect.top)));
                        SetCapture(hwnd);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if let Some(offset) = state.sizing.get() {
                    resize_to_cursor(hwnd, state, offset);
                } else if let Some(grab) = state.grab.get() {
                    follow(hwnd, grab);
                }
            }
            WM_LBUTTONUP => {
                if state.sizing.get().is_some() {
                    end_sizing(hwnd, state);
                } else if state.grab.get().is_some() {
                    drop_card(hwnd, state);
                } else {
                    click(state, x, y);
                }
            }
            WM_RBUTTONUP => menu(hwnd, state),
            _ => {}
        }
    });
    0
}

fn run() {
    register_fonts();
    let dpi = (unsafe { GetDpiForSystem() } as f32 / 96.0).clamp(1.0, 4.0);
    // el tamaño de la última vez, dentro de los límites de ahora
    let (spot_saved, zoom) = match saved() {
        Some((x, y, zoom)) => (Some((x, y)), ((zoom.clamp(MIN_ZOOM, unsafe { max_zoom(dpi) }) * 100.0).round()) / 100.0),
        None => (None, 1.0),
    };
    let first = view(dpi, zoom);
    let (width, height) = (first.layout.width, first.layout.height);
    STATE.with(|s| {
        let _ = s.set(State {
            view: RefCell::new(first),
            dpi,
            zoom: Cell::new(zoom),
            sizing: Cell::new(None),
            cover: Arc::new(Mutex::new(None)),
            scaled: RefCell::new(None),
            raised: Cell::new(None),
            desktop_only: Cell::new(false),
            wanted: RefCell::new(String::new()),
            back: RefCell::new((String::new(), 0.0, Vec::new())),
            drawn: RefCell::new(String::new()),
            base: RefCell::new(Vec::new()),
            bar_drawn: RefCell::new(String::new()),
            born: Instant::now(),
            amp: Cell::new(0.0),
            changed: Cell::new(Instant::now()),
            shown_line: RefCell::new(String::new()),
            grab: Cell::new(None),
            ticks: Cell::new(0),
            menu_open: Cell::new(false),
        });
    });

    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("SwiftTubeLetras");
        let class = WndClass {
            style: 0,
            wnd_proc,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            // 32512 es la flecha normal
            cursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        // la segunda vez la clase ya está registrada y esto no hace nada
        RegisterClassW(&class);

        // donde se dejó la última vez; si no, abajo en el centro. Que no quede fuera de las pantallas
        let (mut x, mut y) = spot_saved.unwrap_or_else(|| spot(3, width, height));
        let (left, top) = (GetSystemMetrics(76), GetSystemMetrics(77));
        x = x.min(left + GetSystemMetrics(78) - width).max(left);
        y = y.min(top + GetSystemMetrics(79) - height).max(top);

        // por capas, siempre encima, fuera de la barra de tareas y sin tomar el foco
        let hwnd = CreateWindowExW(
            0x0008_0000 | 0x0000_0008 | 0x0000_0080 | 0x0800_0000,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0x8000_0000,
            x,
            y,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }
        STATE.with(|s| {
            if let (Some(state), Some(config)) = (s.get(), config()) {
                draw(hwnd, state, config);
            }
        });
        ShowWindow(hwnd, 4);
        keep_on_top(hwnd);
        dust(hwnd, true);
        SetTimer(hwnd, 1, TICK_MS, std::ptr::null());
        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

thread_local! {
    // los píxeles de la tarjeta; vacío cuando lo que se ve es solo la letra en el escritorio
    static LAST: std::cell::RefCell<(Vec<u32>, i32)> = const { std::cell::RefCell::new((Vec::new(), 0)) };
}

unsafe fn dust(hwnd: *mut c_void, entering: bool) {
    let (pixels, width) = LAST.with(|last| last.borrow().clone());
    crate::popup::crumble(hwnd, &pixels, width, 1.0, entering);
}
