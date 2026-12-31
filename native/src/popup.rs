// SwiftTube: la ventanita del escritorio, dibujada por la app. Las notificaciones de windows no dejan cambiar su fondo,
// así que esta copia su forma y pone detrás de la información la carátula muy desenfocada y teñida con su color.
// El aviso del panel de notificaciones sigue siendo el de windows (ver notify.rs).
use crate::popup_anim::{self, Kind};
use std::cell::{Cell, OnceCell};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicU8, Ordering};
use std::time::Instant;

// segundos en pantalla; con el ratón encima no se cierra
const SECS: f64 = 7.0;
// medidas a 100% de escala; con otra escala de windows se multiplican
const WIDTH: f32 = 364.0;
const HERO: f32 = 180.0;
// radio de las esquinas
const RADIUS: f32 = 16.0;
const TICK_MS: u32 = 33;

// cada ventanita nueva (o el cierre de la app) sube el número y la anterior se cierra sola
static CURRENT: AtomicU64 = AtomicU64::new(0);

// la ventanita (o su polvo) que está en pantalla, para que la mascota se quede siempre por debajo
static ON_SCREEN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

pub(crate) fn window() -> *mut c_void {
    ON_SCREEN.load(Ordering::SeqCst)
}

// lo que dura la explosión de partículas
const DUST_SECS: f32 = 1.5;

// el ajuste "Efecto de ola", que la app manda antes de cada canción
static WAVE: AtomicBool = AtomicBool::new(true);

pub(crate) fn set_wave(on: bool) {
    WAVE.store(on, Ordering::SeqCst);
}

// el ajuste "Bordes redondeados", que llega igual
static ROUNDED: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_rounded(on: bool) {
    ROUNDED.store(on, Ordering::SeqCst);
}

// el ajuste "Mostrar notificaciones en apps en pantalla completa"
static FULLSCREEN: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_fullscreen(on: bool) {
    FULLSCREEN.store(on, Ordering::SeqCst);
}

// el ajuste "Animación de la notificación": 0 la de siempre; 1 libro, 2 deslizar, 3 espiral, 4 temblor
static ANIMATION: AtomicU8 = AtomicU8::new(0);

pub(crate) fn set_animation(code: u8) {
    ANIMATION.store(code, Ordering::SeqCst);
}

// el estado de "No molestar" o "Asistente de concentración" lo guarda windows en un dato interno (WNF) sin documentar:
// 0 apagado, 1 solo prioridad, 2 solo alarmas
#[repr(C)]
struct WnfStateName {
    data: [u32; 2],
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryWnfStateData(state: *const WnfStateName, type_id: *const c_void, scope: *const c_void, stamp: *mut u32, buffer: *mut c_void, size: *mut u32) -> i32;
}

// SwiftTube: true si windows tiene activado "No molestar" o el "Asistente de concentración". Si no se puede saber, false
pub(crate) fn dnd_active() -> bool {
    // WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED
    let state = WnfStateName { data: [0xA3BF_1C75, 0x0D83_063E] };
    let (mut stamp, mut level, mut size) = (0u32, 0u32, 4u32);
    let read = unsafe { NtQueryWnfStateData(&state, std::ptr::null(), std::ptr::null(), &mut stamp, (&mut level as *mut u32).cast(), &mut size) };
    if read >= 0 && level != 0 {
        return true;
    }
    // la "hora de silencio" de windows (6), por si el dato anterior no está. Ojo: 5 es el estado normal, el de
    // "se aceptan notificaciones"
    let mut busy = 0;
    unsafe { SHQueryUserNotificationState(&mut busy) == 0 && busy == 6 }
}

// windows avisa de que hay algo a pantalla completa (2), un juego (3) o una presentación (4)
fn busy_screen() -> bool {
    let mut busy = 0;
    unsafe { SHQueryUserNotificationState(&mut busy) == 0 && (2..=4).contains(&busy) }
}

// otra app, no la nuestra, está al frente ocupando la pantalla entera
pub(crate) fn other_app_fullscreen() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() {
            return false;
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(front, &mut owner);
        if owner == GetCurrentProcessId() {
            return false;
        }
        // el escritorio también mide toda la pantalla y no cuenta
        let mut name = [0u16; 64];
        let length = GetClassNameW(front, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&name[..length.min(name.len())]);
        if class == "Progman" || class == "WorkerW" {
            return false;
        }
        if busy_screen() {
            return true;
        }
        // por si windows no lo avisa (videos o juegos sin bordes): la ventana cubre todo su monitor
        let mut window = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        let none = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        let mut monitor = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, monitor: none, work: none, flags: 0 };
        GetWindowRect(front, &mut window) != 0
            && GetMonitorInfoW(MonitorFromWindow(front, 2), &mut monitor) != 0
            && window.left <= monitor.monitor.left
            && window.top <= monitor.monitor.top
            && window.right >= monitor.monitor.right
            && window.bottom >= monitor.monitor.bottom
    }
}

pub(crate) fn show(title: String, subtitle: String, cover: Option<PathBuf>, simple: bool) {
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = std::thread::Builder::new().name("mochy-popup".into()).spawn(move || run(id, title, subtitle, cover, simple));
}

pub(crate) fn close() {
    CURRENT.fetch_add(1, Ordering::SeqCst);
}

// ---------- el dibujo del fondo ----------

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

// dónde va cada cosa, ya en píxeles
struct Layout {
    width: i32,
    height: i32,
    hero: i32,
    icon: Rect,
    app: Rect,
    close: Rect,
    thumb: Rect,
    title: Rect,
    artist: Rect,
    bar: Rect,
    position: Rect,
    total: Rect,
    buttons: [Rect; 3],
}

fn layout(scale: f32, simple: bool) -> Layout {
    let px = |v: f32| (v * scale).round() as i32;
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect { left: px(x), top: px(y), right: px(x + w), bottom: px(y + h) };
    let top = if simple { 0.0 } else { HERO };
    let text_x = if simple { 84.0 } else { 16.0 };
    let text_y = top + if simple { 44.0 } else { 38.0 };
    let bar_y = top + if simple { 108.0 } else { 94.0 };
    let buttons_y = bar_y + 38.0;
    let button = |i: f32| {
        let w = (WIDTH - 32.0 - 16.0) / 3.0;
        rect(16.0 + i * (w + 8.0), buttons_y, w, 32.0)
    };
    Layout {
        width: px(WIDTH),
        height: px(buttons_y + 32.0 + 16.0),
        hero: px(top),
        icon: rect(16.0, top + 12.0, 16.0, 16.0),
        app: rect(40.0, top + 10.0, 200.0, 20.0),
        close: rect(WIDTH - 40.0, top + 6.0, 32.0, 28.0),
        thumb: rect(16.0, 40.0, 56.0, 56.0),
        title: rect(text_x, text_y, WIDTH - text_x - 16.0, 22.0),
        artist: rect(text_x, text_y + 22.0, WIDTH - text_x - 16.0, 20.0),
        bar: rect(16.0, bar_y, WIDTH - 32.0, 4.0),
        position: rect(16.0, bar_y + 10.0, 90.0, 18.0),
        total: rect(WIDTH - 106.0, bar_y + 10.0, 90.0, 18.0),
        buttons: [button(0.0), button(1.0), button(2.0)],
    }
}

pub(crate) type Rgb = [f32; 3];

fn luma(c: Rgb) -> f32 {
    c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
}

// el color de la canción: el promedio de la carátula, donde los píxeles vivos pesan mucho más que los grises y negros
fn accent(pixels: &[Rgb]) -> Rgb {
    let mut sum = [0.0f32; 3];
    let mut total = 0.0f32;
    for p in pixels {
        let max = p[0].max(p[1]).max(p[2]);
        let min = p[0].min(p[1]).min(p[2]);
        let weight = 1.0 + (max - min) * (max - min) / 400.0;
        for k in 0..3 {
            sum[k] += p[k] * weight;
        }
        total += weight;
    }
    if total <= 0.0 {
        return [48.0, 48.0, 56.0];
    }
    [sum[0] / total, sum[1] / total, sum[2] / total]
}

// desenfoque de caja en una dirección; tres pasadas en cada dirección se ven como un desenfoque gaussiano
fn blur_line(src: &[Rgb], dst: &mut [Rgb], start: usize, step: usize, len: usize, radius: usize) {
    let at = |i: isize| src[start + (i.clamp(0, len as isize - 1) as usize) * step];
    let r = radius as isize;
    let mut sum = [0.0f32; 3];
    for i in -r..=r {
        let p = at(i);
        for k in 0..3 {
            sum[k] += p[k];
        }
    }
    let n = (2 * radius + 1) as f32;
    for i in 0..len {
        dst[start + i * step] = [sum[0] / n, sum[1] / n, sum[2] / n];
        let add = at(i as isize + r + 1);
        let sub = at(i as isize - r);
        for k in 0..3 {
            sum[k] += add[k] - sub[k];
        }
    }
}

pub(crate) fn blur(pixels: &mut Vec<Rgb>, width: usize, height: usize, radius: usize) {
    if width == 0 || height == 0 {
        return;
    }
    let mut other = pixels.clone();
    for _ in 0..3 {
        for y in 0..height {
            blur_line(pixels, &mut other, y * width, 1, width, radius);
        }
        for x in 0..width {
            blur_line(&other, pixels, x, width, height, radius);
        }
    }
}

// el píxel tal como lo quiere windows: 0x00RRGGBB
fn pack(c: Rgb) -> u32 {
    let v = |x: f32| x.round().clamp(0.0, 255.0) as u32;
    (v(c[0]) << 16) | (v(c[1]) << 8) | v(c[2])
}

fn mix(under: u32, color: Rgb, alpha: f32) -> u32 {
    let base = [((under >> 16) & 255) as f32, ((under >> 8) & 255) as f32, (under & 255) as f32];
    pack([
        base[0] + (color[0] - base[0]) * alpha,
        base[1] + (color[1] - base[1]) * alpha,
        base[2] + (color[2] - base[2]) * alpha,
    ])
}

fn fill(canvas: &mut [u32], width: i32, r: Rect, color: Rgb, alpha: f32) {
    for y in r.top.max(0)..r.bottom {
        for x in r.left.max(0)..r.right.min(width) {
            if let Some(p) = canvas.get_mut((y * width + x) as usize) {
                *p = mix(*p, color, alpha);
            }
        }
    }
}

// pega una imagen rgba con su transparencia
fn paste(canvas: &mut [u32], width: i32, at: Rect, rgba: &[u8]) {
    let (w, h) = (at.right - at.left, at.bottom - at.top);
    if w <= 0 || h <= 0 || rgba.len() < (w * h * 4) as usize {
        return;
    }
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if let Some(p) = canvas.get_mut(((at.top + y) * width + at.left + x) as usize) {
                *p = mix(*p, [rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32], rgba[i + 3] as f32 / 255.0);
            }
        }
    }
}

// arma la imagen de fondo. `art` es la carátula en rgb, recortada al ancho de la ventanita por HERO de alto
fn compose(l: &Layout, art: Option<&[u8]>, scale: f32) -> Vec<u32> {
    let width = l.width.max(1) as usize;
    let height = l.height.max(1) as usize;
    let art_height = (HERO * scale).round() as usize;
    let art: Option<Vec<Rgb>> = art
        .filter(|a| a.len() >= width * art_height * 3 && art_height > 0)
        .map(|a| a.chunks_exact(3).take(width * art_height).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect());
    let color = art.as_deref().map(accent).unwrap_or([48.0, 48.0, 56.0]);
    let hero = (l.hero.max(0) as usize).min(height);

    // debajo de la carátula, la misma imagen reflejada, para que el fondo sea su continuación
    let info_height = height - hero;
    let mut info: Vec<Rgb> = Vec::with_capacity(width * info_height);
    for y in 0..info_height {
        let period = art_height.max(1) * 2;
        let m = y % period;
        let row = if m < art_height { art_height - 1 - m } else { m - art_height };
        for x in 0..width {
            info.push(art.as_ref().map_or(color, |a| a[row * width + x]));
        }
    }
    blur(&mut info, width, info_height, (14.0 * scale).round() as usize);

    let mut canvas = Vec::with_capacity(width * height);
    if let Some(a) = &art {
        canvas.extend(a.iter().take(width * hero).map(|p| pack(*p)));
    }
    canvas.resize(width * hero, pack(color));
    for p in info {
        // más saturado, teñido con el color de la canción y sin pasar de cierto brillo para que el texto blanco se lea
        let gray = luma(p);
        let mut c = [0.0f32; 3];
        for k in 0..3 {
            let vivid = (gray + (p[k] - gray) * 1.25).clamp(0.0, 255.0);
            c[k] = vivid * 0.68 + color[k] * 0.32;
        }
        let dim = (105.0 / luma(c).max(1.0)).min(0.85);
        canvas.push(pack([c[0] * dim, c[1] * dim, c[2] * dim]));
    }

    let white = [255.0, 255.0, 255.0];
    for b in l.buttons {
        fill(&mut canvas, l.width, b, white, 0.18);
    }
    canvas
}

// el color de la barra con ola: un tono claro del color de la canción
fn wave_color(art: Option<&[u8]>) -> Rgb {
    let base = art
        .map(|a| accent(&a.chunks_exact(3).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect::<Vec<_>>()))
        .unwrap_or([200.0, 170.0, 140.0]);
    [base[0] + (255.0 - base[0]) * 0.68, base[1] + (255.0 - base[1]) * 0.68, base[2] + (255.0 - base[2]) * 0.68]
}

// mezcla un píxel, sin salirse de la imagen
fn blend(frame: &mut [u32], width: i32, x: i32, y: i32, color: Rgb, alpha: f32) {
    if x >= 0 && x < width && y >= 0 && alpha > 0.0 {
        if let Some(p) = frame.get_mut((y * width + x) as usize) {
            *p = mix(*p, color, alpha.min(1.0));
        }
    }
}

// una cápsula (o un círculo, si mide lo mismo de ancho que de alto) con los bordes suavizados
fn capsule(frame: &mut [u32], width: i32, left: f32, right: f32, middle: f32, radius: f32, color: Rgb, alpha: f32) {
    let (a, b) = (left + radius, (right - radius).max(left + radius));
    for y in (middle - radius - 1.0).floor() as i32..=(middle + radius + 1.0).ceil() as i32 {
        for x in (left - 1.0).floor() as i32..=(b + radius + 1.0).ceil() as i32 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let distance = (px - px.clamp(a, b)).hypot(py - middle);
            blend(frame, width, x, y, color, alpha * (radius - distance + 0.5).clamp(0.0, 1.0));
        }
    }
}

// la barra de tiempo. Con `wave` (segundos, altura de 0 a 1) es gruesa, con bolita grande y la ola encima
fn draw_bar(frame: &mut [u32], width: i32, bar: Rect, part: f32, wave: Option<(f32, f32)>, color: Rgb, scale: f32) {
    let white = [255.0, 255.0, 255.0];
    let (thick, knob, lit, dot) = match wave {
        Some(_) => (9.0 * scale, 10.0 * scale, color, color),
        // sin ola: la barra fina y azul de windows
        None => (4.0 * scale, 6.0 * scale, [0.0, 176.0, 255.0], white),
    };
    let (left, right) = (bar.left as f32, bar.right as f32);
    let middle = (bar.top + bar.bottom) as f32 / 2.0;
    let head = left + (right - left) * part.clamp(0.0, 1.0);
    capsule(frame, width, left, right, middle, thick / 2.0, white, 0.28);
    capsule(frame, width, left, head.max(left + thick), middle, thick / 2.0, lit, 1.0);

    if let Some((time, amp)) = wave {
        let length = head - left;
        let base = middle - thick / 2.0 + 0.5;
        let rise = 12.0 * scale * amp * (length / (60.0 * scale)).min(1.0);
        for (phase, alpha) in [(2.4, 0.4), (0.0, 1.0)] {
            for x in left as i32..head as i32 {
                let u = (x as f32 + 0.5 - left) / length.max(1.0);
                let top = base - rise * crate::wave::height(u, time, phase);
                for y in top.floor() as i32..base.ceil() as i32 {
                    let cover = (y as f32 + 1.0 - top).clamp(0.0, 1.0);
                    blend(frame, width, x, y, color, alpha * cover);
                }
            }
        }
    }
    capsule(frame, width, head - knob, head + knob, middle, knob, dot, 1.0);
}

// redondea las esquinas: deja cada píxel con su transparencia (ya multiplicada, como la pide windows), con el borde suavizado
fn round_corners(pixels: &mut [u32], width: i32, radius: f32) {
    let width = width.max(1);
    let height = pixels.len() as i32 / width;
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % width) as f32 + 0.5, (i as i32 / width) as f32 + 0.5);
        // cuánto se mete el píxel en la zona de una esquina, en cada dirección
        let dx = (radius - x).max(x - (width as f32 - radius)).max(0.0);
        let dy = (radius - y).max(y - (height as f32 - radius)).max(0.0);
        let cover = if dx > 0.0 && dy > 0.0 { (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
        let v = |shift: u32| (((*pixel >> shift) & 255) as f32 * cover).round() as u32;
        *pixel = (((255.0 * cover).round() as u32) << 24) | (v(16) << 16) | (v(8) << 8) | v(0);
    }
}

// ---------- la explosión de partículas ----------

// un número de 0 a 1 que parece al azar pero siempre es el mismo para el mismo trocito
fn noise(x: i32, y: i32, salt: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841) ^ salt.wrapping_mul(0xCB1A_B31F);
    n = (n ^ (n >> 13)).wrapping_mul(0x5BD1_E995);
    ((n ^ (n >> 15)) & 0xFFFF) as f32 / 65536.0
}

// como el chasquido de thanos: la ventanita se deshace en trocitos de izquierda a derecha, que salen disparados,
// flotan hacia arriba y se desvanecen. `out` es un lienzo transparente con `margin` píxeles libres alrededor
fn scatter(out: &mut [u32], out_width: i32, shot: &[u32], width: i32, margin: i32, time: f32, scale: f32) {
    out.fill(0);
    let width = width.max(1);
    let height = shot.len() as i32 / width;
    let out_height = out.len() as i32 / out_width.max(1);
    let cell = (3.5 * scale).round().max(2.0) as i32;
    let mut put = |x: i32, y: i32, value: u32| {
        if x >= 0 && y >= 0 && x < out_width && y < out_height {
            out[(y * out_width + x) as usize] = value;
        }
    };
    for cy in (0..height).step_by(cell as usize) {
        for cx in (0..width).step_by(cell as usize) {
            let (a, b, c) = (noise(cx, cy, 1), noise(cx, cy, 2), noise(cx, cy, 3));
            let age = time - (0.45 * cx as f32 / width as f32 + 0.12 * a);
            if age <= 0.0 {
                // todavía no le toca: el trocito sigue en su sitio, tal cual
                for y in cy..(cy + cell).min(height) {
                    for x in cx..(cx + cell).min(width) {
                        put(margin + x, margin + y, shot[(y * width + x) as usize]);
                    }
                }
                continue;
            }
            let t = age / (0.5 + 0.4 * b);
            if t >= 1.0 {
                continue;
            }
            // sale desde el centro hacia afuera, cada uno un poco desviado
            let (dx, dy) = ((cx - width / 2) as f32, (cy - height / 2) as f32);
            let angle = dy.atan2(dx) + (c - 0.5) * 1.6;
            let reach = (30.0 + 150.0 * noise(cx, cy, 4).powi(2)) * scale;
            let ease = 1.0 - (1.0 - t).powi(3);
            let x = margin + cx + (angle.cos() * reach * ease + (b - 0.5) * 24.0 * scale * t).round() as i32;
            let y = margin + cy + (angle.sin() * reach * ease - 60.0 * scale * t * t).round() as i32;
            let size = (cell as f32 * (1.0 - 0.65 * t)).round().max(1.0) as i32;
            let color = shot[((cy + cell / 2).min(height - 1) * width + (cx + cell / 2).min(width - 1)) as usize];
            // fuera de las esquinas redondeadas no hay nada que soltar
            if color >> 24 == 0 {
                continue;
            }
            // un destello al soltarse, y luego se apaga
            let spark = (1.0 - t * 4.0).max(0.0) * 0.6;
            let alpha = 1.0 - t * t;
            let channel = |shift: u32| {
                let v = ((color >> shift) & 255) as f32;
                ((v + (255.0 - v) * spark) * alpha).round() as u32
            };
            // con la transparencia ya multiplicada, como lo pide windows
            let value = (((alpha * 255.0).round() as u32) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
            for py in 0..size {
                for px in 0..size {
                    put(x + px, y + py, value);
                }
            }
        }
    }
}

// ---------- la ventana ----------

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
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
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
    fn SetTimer(hwnd: *mut c_void, id: usize, elapse: u32, callback: *const c_void) -> usize;
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, ini: u32) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
    fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    fn DrawTextW(hdc: *mut c_void, text: *const u16, len: i32, rect: *mut Rect, format: u32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn SetCapture(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseCapture() -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SetWindowPos(hwnd: *mut c_void, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetForegroundWindow() -> *mut c_void;
    fn GetClassNameW(hwnd: *mut c_void, name: *mut u16, max: i32) -> i32;
    fn GetWindowThreadProcessId(hwnd: *mut c_void, process: *mut u32) -> u32;
    fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
    fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
    fn UpdateLayeredWindow(hwnd: *mut c_void, screen: *mut c_void, position: *const Point, size: *const Size, source: *mut c_void, source_point: *const Point, key: u32, blend: *const Blend, flags: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(hdc: *mut c_void, info: *const BitmapInfo, usage: u32, bits: *mut *mut c_void, section: *mut c_void, offset: u32) -> *mut c_void;
    fn GdiFlush() -> i32;
    fn SetDIBitsToDevice(hdc: *mut c_void, x: i32, y: i32, width: u32, height: u32, src_x: i32, src_y: i32, start: u32, lines: u32, bits: *const c_void, info: *const BitmapInfo, usage: u32) -> i32;
    fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out_precision: u32, clip_precision: u32, quality: u32, pitch: u32, face: *const u16) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
}

#[link(name = "shell32")]
extern "system" {
    fn SHQueryUserNotificationState(state: *mut i32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetCurrentProcessId() -> u32;
}

struct State {
    id: u64,
    layout: Layout,
    canvas: Vec<u32>,
    title: Vec<u16>,
    artist: Vec<u16>,
    // normal, grande (título) y para el nombre de la app y los tiempos
    fonts: [*mut c_void; 3],
    ticks_left: Cell<i32>,
    // mientras se arrastra la barra: la parte de la canción donde va el ratón, de 0 a 1
    drag: Cell<Option<f64>>,
    // mientras se arrastra la ventanita: dónde estaba el ratón al agarrarla y dónde estaba ella
    swipe: Cell<Option<(i32, i32, i32)>>,
    // lo opaca que se ve, de 0 a 255
    alpha: Cell<u8>,
    // radio de las esquinas; 0 si van rectas
    radius: f32,
    // la ola: si está activada, su color, cuándo nació la ventanita, su altura actual y el último avance visto
    wave: bool,
    color: Rgb,
    born: Instant,
    amp: Cell<f32>,
    // la animación elegida al nacer; None es la de siempre
    kind: Option<Kind>,
    moved: Cell<(f64, Instant)>,
    scale: f32,
}

impl State {
    fn part_at(&self, x: i32) -> f64 {
        let bar = self.layout.bar;
        ((x - bar.left) as f64 / (bar.right - bar.left).max(1) as f64).clamp(0.0, 1.0)
    }

    // la ola sube mientras la canción avanza y se aplana si se queda quieta (en pausa)
    fn step_wave(&self) {
        let position = crate::notify::latest().0;
        if (position - self.moved.get().0).abs() > 0.01 {
            self.moved.set((position, Instant::now()));
        }
        let target = if self.moved.get().1.elapsed().as_secs_f32() < 1.6 { 1.0 } else { 0.0 };
        self.amp.set(self.amp.get() + (target - self.amp.get()) * 0.08);
    }

    fn keep_open(&self) {
        self.ticks_left.set((SECS * 1000.0) as i32 / TICK_MS as i32);
    }

    // suelta la barra y le pide al reproductor que salte ahí
    fn drop_bar(&self, part: f64) {
        self.drag.set(None);
        self.keep_open();
        crate::notify::set_position(part);
        crate::media_keys::push(crate::media_keys::MediaKey::NoticeSeek(part));
    }
}

// cada ventanita vive en su propio hilo, con sus datos
thread_local! {
    static STATE: OnceCell<State> = const { OnceCell::new() };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

// windows escribe los colores al revés que el fondo: 0x00BBGGRR
const WHITE: u32 = 0x00FF_FFFF;
const SOFT: u32 = 0x00E4_E4E4;

unsafe fn text(hdc: *mut c_void, font: *mut c_void, color: u32, value: &[u16], mut rect: Rect, align: u32) {
    // una sola línea, centrada en alto, con puntos suspensivos y sin tratar & como atajo
    const BASE: u32 = 0x0004 | 0x0020 | 0x0800 | 0x8000;
    SelectObject(hdc, font);
    SetTextColor(hdc, color);
    DrawTextW(hdc, value.as_ptr(), -1, &mut rect, BASE | align);
}

// las medidas de una imagen de 32 bits con las filas de arriba hacia abajo
fn bitmap_info(width: i32, height: i32) -> BitmapInfo {
    BitmapInfo {
        size: 40,
        width,
        // negativo: las filas van de arriba hacia abajo
        height: -height,
        planes: 1,
        bit_count: 32,
        compression: 0,
        image_size: 0,
        x_per_meter: 0,
        y_per_meter: 0,
        used: 0,
        important: 0,
        colors: [0],
    }
}

// un lienzo en memoria del que se pueden leer y escribir los píxeles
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
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &bitmap_info(width, height), 0, &mut bits, std::ptr::null_mut(), 0);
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

// dibuja la ventanita con sus esquinas redondas y se la entrega a windows
unsafe fn present(hwnd: *mut c_void, state: &State) {
    let l = &state.layout;
    let Some(mut shot) = Surface::new(l.width, l.height) else { return };
    render(shot.dc, state);
    GdiFlush();
    round_corners(shot.pixels(), l.width, state.radius);
    let size = Size { width: l.width, height: l.height };
    let origin = Point { x: 0, y: 0 };
    // mezcla con la transparencia de cada píxel y la general (la del arrastre)
    let blend = Blend { op: 0, flags: 0, alpha: state.alpha.get(), format: 1 };
    UpdateLayeredWindow(hwnd, std::ptr::null_mut(), std::ptr::null(), &size, shot.dc, &origin, 0, &blend, 2);
}

// dibuja la ventanita entera
unsafe fn render(dc: *mut c_void, state: &State) {
    let l = &state.layout;
    let info = bitmap_info(l.width, l.height);
    let (mut position, duration) = crate::notify::latest();
    let mut part = if duration.is_finite() && duration > 0.0 { (position / duration).clamp(0.0, 1.0) } else { 0.0 };
    if let Some(dragged) = state.drag.get() {
        part = dragged;
        position = dragged * duration;
    }
    let mut frame = state.canvas.clone();
    let wave = state.wave.then(|| (state.born.elapsed().as_secs_f32(), state.amp.get()));
    draw_bar(&mut frame, l.width, l.bar, part as f32, wave, state.color, state.scale);
    SetDIBitsToDevice(dc, 0, 0, l.width as u32, l.height as u32, 0, 0, 0, l.height as u32, frame.as_ptr().cast(), &info, 0);

    SetBkMode(dc, 1);
    let [normal, big, small] = state.fonts;
    text(dc, small, WHITE, &wide("SwiftTube"), l.app, 0);
    text(dc, big, SOFT, &wide("\u{00D7}"), l.close, 1);
    text(dc, big, WHITE, &state.title, l.title, 0);
    text(dc, normal, SOFT, &state.artist, l.artist, 0);
    text(dc, small, SOFT, &wide(&crate::notify::clock(position)), l.position, 0);
    let total = if duration > 0.0 { crate::notify::clock(duration) } else { "--:--".to_string() };
    text(dc, small, SOFT, &wide(&total), l.total, 2);
    // en el modo simple los botones llevan icono, ya pegado en el fondo
    if l.hero > 0 {
        for (label, rect) in ["Anterior", "Pausa", "Siguiente"].into_iter().zip(l.buttons) {
            text(dc, normal, WHITE, &wide(label), rect, 1);
        }
    }
}

// SwiftTube: la ventanita en miniatura para la vista previa de las animaciones en Ajustes. Se arma igual que la de
// verdad (mismo fondo, mismas letras) pero a otra escala y con la canción que se pida
pub(crate) struct Shot {
    pub(crate) pixels: Vec<u32>,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

pub(crate) fn preview_shot(title: &str, artist: &str, cover: Option<&[u8]>, scale: f32) -> Option<Shot> {
    let l = layout(scale, false);
    let art: Option<Vec<u8>> = cover.and_then(|bytes| image::load_from_memory(bytes).ok()).map(|img| {
        img.resize_to_fill(l.width.max(1) as u32, (HERO * scale).round().max(1.0) as u32, image::imageops::FilterType::Lanczos3).to_rgb8().into_raw()
    });
    let mut canvas = compose(&l, art.as_deref(), scale);
    if let Some(rgba) = crate::notify::load_icon(include_bytes!("aviso-nota.png"), ((l.icon.right - l.icon.left) as u32).max(1)) {
        paste(&mut canvas, l.width, l.icon, &rgba);
    }
    // la barra a medias, fina y azul como la de windows
    draw_bar(&mut canvas, l.width, l.bar, 0.38, None, wave_color(art.as_deref()), scale);

    unsafe {
        let mut surface = Surface::new(l.width, l.height)?;
        SetDIBitsToDevice(surface.dc, 0, 0, l.width as u32, l.height as u32, 0, 0, 0, l.height as u32, canvas.as_ptr().cast(), &bitmap_info(l.width, l.height), 0);
        SetBkMode(surface.dc, 1);
        let face = wide("Segoe UI");
        let font = |size: f32, weight: i32| CreateFontW(-(size * scale).round().max(1.0) as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let [normal, big, small] = [font(14.0, 400), font(16.0, 600), font(12.0, 400)];
        text(surface.dc, small, WHITE, &wide("SwiftTube"), l.app, 0);
        text(surface.dc, big, SOFT, &wide("\u{00D7}"), l.close, 1);
        text(surface.dc, big, WHITE, &wide(title), l.title, 0);
        text(surface.dc, normal, SOFT, &wide(artist), l.artist, 0);
        text(surface.dc, small, SOFT, &wide("01:24"), l.position, 0);
        text(surface.dc, small, SOFT, &wide("03:36"), l.total, 2);
        for (label, rect) in ["Anterior", "Pausa", "Siguiente"].into_iter().zip(l.buttons) {
            text(surface.dc, normal, WHITE, &wide(label), rect, 1);
        }
        GdiFlush();
        for f in [normal, big, small] {
            DeleteObject(f);
        }
        let radius = if ROUNDED.load(Ordering::SeqCst) { RADIUS * scale } else { 0.0 };
        round_corners(surface.pixels(), l.width, radius);
        Some(Shot { pixels: surface.pixels().to_vec(), width: l.width, height: l.height })
    }
}

unsafe fn hovered(hwnd: *mut c_void) -> bool {
    let mut point = Point { x: 0, y: 0 };
    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 && rect.has(point.x, point.y)
}

// el ratón en coordenadas de la ventanita, aunque esté fuera de ella
unsafe fn cursor_x(hwnd: *mut c_void) -> Option<i32> {
    let mut point = Point { x: 0, y: 0 };
    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    (GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0).then(|| point.x - rect.left)
}

// el botón principal del ratón sigue apretado (23: los botones están intercambiados)
unsafe fn button_down() -> bool {
    let key = if GetSystemMetrics(23) != 0 { 0x02 } else { 0x01 };
    GetAsyncKeyState(key) < 0
}

// la mueve de lado siguiendo al ratón, cada vez más transparente
unsafe fn slide(hwnd: *mut c_void, state: &State) {
    let Some((start, left, top)) = state.swipe.get() else { return };
    let mut point = Point { x: 0, y: 0 };
    if GetCursorPos(&mut point) == 0 {
        return;
    }
    let moved = point.x - start;
    let gone = (moved.abs() as f32 / state.layout.width.max(1) as f32).min(1.0);
    // sin cambiar tamaño, orden ni foco; la altura no se toca: solo izquierda y derecha
    SetWindowPos(hwnd, 0, left + moved, top, 0, 0, 0x0001 | 0x0004 | 0x0010);
    state.alpha.set((255.0 * (1.0 - 0.8 * gone)) as u8);
    present(hwnd, state);
}

// al soltarla: si se arrastró lo suficiente termina de salirse y devuelve true; si no, vuelve a su sitio
unsafe fn let_go(hwnd: *mut c_void, state: &State) -> bool {
    let Some((start, left, top)) = state.swipe.take() else { return false };
    ReleaseCapture();
    let mut point = Point { x: start, y: 0 };
    GetCursorPos(&mut point);
    let moved = point.x - start;
    let width = state.layout.width.max(1);
    if moved.abs() < width / 5 {
        SetWindowPos(hwnd, 0, left, top, 0, 0, 0x0001 | 0x0004 | 0x0010);
        state.alpha.set(255);
        present(hwnd, state);
        state.keep_open();
        return false;
    }
    let from = 1.0 - 0.8 * (moved.abs() as f32 / width as f32).min(1.0);
    for step in 1..=8 {
        let x = left + moved + moved.signum() * width * step / 8;
        SetWindowPos(hwnd, 0, x, top, 0, 0, 0x0001 | 0x0004 | 0x0010);
        state.alpha.set((255.0 * from * (1.0 - step as f32 / 8.0)) as u8);
        present(hwnd, state);
        std::thread::sleep(std::time::Duration::from_millis(14));
    }
    true
}

// las animaciones de entrada y salida van en otra ventana más grande, transparente y que no tapa los clics.
// `kind` en None es la de siempre (se deshace en partículas); `entering` la reproduce al revés, para aparecer
// el temblor y polvo para cualquier ventana: la tarjeta flotante, las mascotas y la app al cerrarse.
// `pixels` es lo que se ve en la ventana; al entrar, el polvo se junta y deja la ventana puesta
pub(crate) unsafe fn crumble(hwnd: *mut c_void, pixels: &[u32], width: i32, scale: f32, entering: bool) {
    let mut at = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if width <= 0 || pixels.len() < width as usize || GetWindowRect(hwnd, &mut at) == 0 {
        return;
    }
    let height = pixels.len() as i32 / width;
    let margin = (220.0 * scale).round() as i32;
    let size = Size { width: width + 2 * margin, height: height + 2 * margin };
    let Some(mut air) = Surface::new(size.width, size.height) else { return };
    let class = wide("STATIC");
    let dust = CreateWindowExW(
        0x0008_0000 | 0x0000_0020 | 0x0000_0008 | 0x0000_0080 | 0x0800_0000,
        class.as_ptr(),
        class.as_ptr(),
        0x8000_0000,
        at.left - margin,
        at.top - margin,
        size.width,
        size.height,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        GetModuleHandleW(std::ptr::null()),
        std::ptr::null_mut(),
    );
    if dust.is_null() {
        return;
    }
    let origin = Point { x: 0, y: 0 };
    let blend = Blend { op: 0, flags: 0, alpha: 255, format: 1 };
    let secs = Kind::Quake.secs();
    let born = Instant::now();
    let mut shown = false;
    while born.elapsed().as_secs_f32() < secs {
        let t = if shown { born.elapsed().as_secs_f32() / secs } else { 0.0 };
        popup_anim::frame(Kind::Quake, air.pixels(), size.width, pixels, width, margin, if entering { 1.0 - t } else { t }, scale);
        UpdateLayeredWindow(dust, std::ptr::null_mut(), std::ptr::null(), &size, air.dc, &origin, 0, &blend, 2);
        if !shown {
            shown = true;
            ShowWindow(dust, 4);
            ShowWindow(hwnd, 0);
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    if entering {
        ShowWindow(hwnd, 4);
    }
    DestroyWindow(dust);
}

// la ventana de la app no guarda sus píxeles, así que se le toma una foto a la pantalla
pub(crate) unsafe fn crumble_app(hwnd: *mut c_void, scale: f32) {
    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, dc: *mut c_void) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn BitBlt(to: *mut c_void, x: i32, y: i32, w: i32, h: i32, from: *mut c_void, fx: i32, fy: i32, op: u32) -> i32;
    }
    let mut at = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || GetWindowRect(hwnd, &mut at) == 0 {
        return;
    }
    let (width, height) = (at.right - at.left, at.bottom - at.top);
    let Some(mut shot) = Surface::new(width, height) else { return };
    let screen = GetDC(std::ptr::null_mut());
    BitBlt(shot.dc, 0, 0, width, height, screen, at.left, at.top, 0x00CC_0020);
    ReleaseDC(std::ptr::null_mut(), screen);
    GdiFlush();
    for pixel in shot.pixels().iter_mut() {
        *pixel |= 0xFF00_0000;
    }
    crumble(hwnd, shot.pixels(), width, scale, false);
}

unsafe fn animate(hwnd: *mut c_void, state: &State, kind: Option<Kind>, entering: bool) {
    let l = &state.layout;
    let mut at = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(hwnd, &mut at) == 0 {
        return;
    }
    let Some(mut shot) = Surface::new(l.width, l.height) else { return };
    render(shot.dc, state);
    GdiFlush();
    round_corners(shot.pixels(), l.width, state.radius);
    let margin = (220.0 * state.scale).round() as i32;
    let size = Size { width: l.width + 2 * margin, height: l.height + 2 * margin };
    let Some(mut air) = Surface::new(size.width, size.height) else { return };
    // "STATIC" es una clase de windows que sirve tal cual; capas, atraviesa los clics, encima, sin foco
    let class = wide("STATIC");
    let dust = CreateWindowExW(
        0x0008_0000 | 0x0000_0020 | 0x0000_0008 | 0x0000_0080 | 0x0800_0000,
        class.as_ptr(),
        class.as_ptr(),
        0x8000_0000,
        at.left - margin,
        at.top - margin,
        size.width,
        size.height,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        GetModuleHandleW(std::ptr::null()),
        std::ptr::null_mut(),
    );
    if dust.is_null() {
        return;
    }
    let origin = Point { x: 0, y: 0 };
    let blend = Blend { op: 0, flags: 0, alpha: 255, format: 1 };
    let secs = kind.map_or(DUST_SECS, Kind::secs);
    let born = Instant::now();
    let mut shown = false;
    // si empieza otra canción, el polvo se quita enseguida
    while born.elapsed().as_secs_f32() < secs && CURRENT.load(Ordering::SeqCst) == state.id {
        let time = if shown { born.elapsed().as_secs_f32() } else { 0.0 };
        match kind {
            Some(kind) => {
                let t = time / secs;
                popup_anim::frame(kind, air.pixels(), size.width, shot.pixels(), l.width, margin, if entering { 1.0 - t } else { t }, state.scale);
            }
            None => scatter(air.pixels(), size.width, shot.pixels(), l.width, margin, time, state.scale),
        }
        UpdateLayeredWindow(dust, std::ptr::null_mut(), std::ptr::null(), &size, air.dc, &origin, 0, &blend, 2);
        if !shown {
            // primero aparece la copia, idéntica, y después se esconde la de verdad: así no parpadea
            shown = true;
            ShowWindow(dust, 4);
            ON_SCREEN.store(dust, Ordering::SeqCst);
            ShowWindow(hwnd, 0);
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    // al entrar, la de verdad vuelve a verse antes de quitar la copia
    if entering && CURRENT.load(Ordering::SeqCst) == state.id {
        ShowWindow(hwnd, 4);
        ON_SCREEN.store(hwnd, Ordering::SeqCst);
    }
    let _ = ON_SCREEN.compare_exchange(dust, std::ptr::null_mut(), Ordering::SeqCst, Ordering::SeqCst);
    DestroyWindow(dust);
}

unsafe extern "system" fn wnd_proc(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize {
    const WM_DESTROY: u32 = 0x0002;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const WM_TIMER: u32 = 0x0113;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    // dónde pasó el clic, dentro de la ventanita
    let x = (lparam & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    match message {
        // pulsar un botón no le quita el foco a lo que estés haciendo
        WM_MOUSEACTIVATE => 3,
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            let _ = ON_SCREEN.compare_exchange(hwnd, std::ptr::null_mut(), Ordering::SeqCst, Ordering::SeqCst);
            PostQuitMessage(0);
            0
        }
        WM_TIMER => {
            let done = STATE.with(|s| {
                let Some(state) = s.get() else { return true };
                state.step_wave();
                // algunas apps a pantalla completa se ponen encima de todo: cada medio segundo vuelve arriba
                if FULLSCREEN.load(Ordering::SeqCst) && state.ticks_left.get() % 15 == 0 {
                    // sin cambiar tamaño, posición ni foco
                    SetWindowPos(hwnd, -1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
                }
                if state.drag.get().is_some() {
                    // si se soltó fuera de la ventanita, windows no avisa: se mira aquí
                    if let Some(at) = cursor_x(hwnd).map(|x| state.part_at(x)) {
                        if button_down() {
                            state.drag.set(Some(at));
                        } else {
                            ReleaseCapture();
                            state.drop_bar(at);
                        }
                    }
                } else if state.swipe.get().is_some() {
                    if button_down() {
                        slide(hwnd, state);
                    } else if let_go(hwnd, state) {
                        return true;
                    }
                } else if !hovered(hwnd) {
                    state.ticks_left.set(state.ticks_left.get() - 1);
                }
                if CURRENT.load(Ordering::SeqCst) != state.id {
                    return true;
                }
                if state.ticks_left.get() > 0 {
                    return false;
                }
                animate(hwnd, state, state.kind, false);
                true
            });
            if done {
                DestroyWindow(hwnd);
            } else {
                STATE.with(|s| {
                    if let Some(state) = s.get() {
                        present(hwnd, state);
                    }
                });
            }
            0
        }
        WM_LBUTTONDOWN => {
            STATE.with(|s| {
                let Some(state) = s.get() else { return };
                let bar = state.layout.bar;
                // la zona para agarrarla es más alta que la barra
                let extra = (bar.bottom - bar.top) * 3;
                let grab = Rect { left: bar.left - extra, top: bar.top - extra, right: bar.right + extra, bottom: bar.bottom + extra };
                if grab.has(x, y) && crate::notify::latest().1 > 0.0 {
                    SetCapture(hwnd);
                    state.drag.set(Some(state.part_at(x)));
                    present(hwnd, state);
                    return;
                }
                // desde cualquier otro sitio que no sea un botón se arrastra la ventanita entera
                let l = &state.layout;
                if l.close.has(x, y) || l.buttons.iter().any(|b| b.has(x, y)) {
                    return;
                }
                let mut point = Point { x: 0, y: 0 };
                let mut at = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                if GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut at) != 0 {
                    SetCapture(hwnd);
                    state.swipe.set(Some((point.x, at.left, at.top)));
                }
            });
            0
        }
        WM_MOUSEMOVE => {
            STATE.with(|s| {
                let Some(state) = s.get() else { return };
                slide(hwnd, state);
                if state.drag.get().is_some() {
                    state.drag.set(Some(state.part_at(x)));
                    present(hwnd, state);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            use crate::media_keys::{push, MediaKey};
            let dragged = STATE.with(|s| {
                let Some(state) = s.get().filter(|state| state.drag.get().is_some()) else { return false };
                ReleaseCapture();
                state.drop_bar(state.part_at(x));
                present(hwnd, state);
                true
            });
            // soltar la barra encima de un botón no lo pulsa
            if dragged {
                return 0;
            }
            // soltar la ventanita arrastrada tampoco
            let swiped = STATE.with(|s| s.get().filter(|state| state.swipe.get().is_some()).map(|state| let_go(hwnd, state)));
            if let Some(gone) = swiped {
                if gone {
                    DestroyWindow(hwnd);
                }
                return 0;
            }
            let close = STATE.with(|s| {
                let Some(state) = s.get() else { return false };
                let l = &state.layout;
                for (key, rect) in [MediaKey::NoticePrevious, MediaKey::NoticePlayPause, MediaKey::NoticeNext].into_iter().zip(l.buttons) {
                    if rect.has(x, y) {
                        push(key);
                        // tras pulsar un botón se queda unos segundos más
                        state.keep_open();
                    }
                }
                l.close.has(x, y)
            });
            if close {
                // con una animación elegida, la × también la usa
                STATE.with(|s| {
                    if let Some(state) = s.get().filter(|state| state.kind.is_some()) {
                        animate(hwnd, state, state.kind, false);
                    }
                });
                DestroyWindow(hwnd);
            }
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

fn run(id: u64, title: String, subtitle: String, cover: Option<PathBuf>, simple: bool) {
    // como los avisos de windows, nada encima de la pantalla completa, salvo que se pida en Ajustes
    if !FULLSCREEN.load(Ordering::SeqCst) && busy_screen() {
        return;
    }
    let scale = (unsafe { GetDpiForSystem() } as f32 / 96.0).clamp(1.0, 4.0);
    let l = layout(scale, simple);
    let art = cover.as_deref().and_then(|path| crate::notify::load_art(path, l.width as u32, (HERO * scale).round() as u32));
    let mut canvas = compose(&l, art.as_deref(), scale);

    if let Some(rgba) = crate::notify::load_icon(include_bytes!("aviso-nota.png"), (l.icon.right - l.icon.left) as u32) {
        paste(&mut canvas, l.width, l.icon, &rgba);
    }
    if simple {
        let size = l.thumb.right - l.thumb.left;
        if let Some(rgb) = cover.as_deref().and_then(|path| crate::notify::load_art(path, size as u32, size as u32)) {
            let rgba: Vec<u8> = rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            paste(&mut canvas, l.width, l.thumb, &rgba);
        }
        let icons: [&[u8]; 3] = [include_bytes!("icono-anterior.png"), include_bytes!("icono-pausa.png"), include_bytes!("icono-siguiente.png")];
        for (bytes, b) in icons.into_iter().zip(l.buttons) {
            let size = (16.0 * scale).round() as i32;
            let (left, top) = ((b.left + b.right - size) / 2, (b.top + b.bottom - size) / 2);
            if let Some(rgba) = crate::notify::load_icon(bytes, size as u32) {
                paste(&mut canvas, l.width, Rect { left, top, right: left + size, bottom: top + size }, &rgba);
            }
        }
    }

    // mientras se preparaba pudo empezar otra canción
    if CURRENT.load(Ordering::SeqCst) != id {
        return;
    }

    let color = wave_color(art.as_deref());
    let face = wide("Segoe UI");
    let font = |size: f32, weight: i32| unsafe { CreateFontW(-(size * scale).round() as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    let fonts = [font(14.0, 400), font(16.0, 600), font(12.0, 400)];
    let (width, height) = (l.width, l.height);
    let margin = (12.0 * scale).round() as i32;
    STATE.with(|s| {
        let _ = s.set(State {
            id,
            layout: l,
            canvas,
            title: wide(&title),
            artist: wide(&subtitle),
            fonts,
            ticks_left: Cell::new((SECS * 1000.0) as i32 / TICK_MS as i32),
            drag: Cell::new(None),
            swipe: Cell::new(None),
            alpha: Cell::new(255),
            radius: if ROUNDED.load(Ordering::SeqCst) { RADIUS * scale } else { 0.0 },
            wave: WAVE.load(Ordering::SeqCst),
            color,
            born: Instant::now(),
            amp: Cell::new(0.0),
            kind: Kind::from_code(ANIMATION.load(Ordering::SeqCst)),
            moved: Cell::new((-1.0, Instant::now())),
            scale,
        });
    });

    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("SwiftTubeAviso");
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

        // abajo a la derecha, sobre la barra de tareas
        let mut area = Rect { left: 0, top: 0, right: 1280, bottom: 720 };
        SystemParametersInfoW(0x0030, 0, (&mut area as *mut Rect).cast(), 0);
        // siempre encima, fuera de la barra de tareas y sin tomar el foco
        // y por capas, para poder desvanecerla al arrastrarla
        const EX_STYLE: u32 = 0x0008_0000 | 0x0000_0008 | 0x0000_0080 | 0x0800_0000;
        let hwnd = CreateWindowExW(
            EX_STYLE,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0x8000_0000,
            area.right - width - margin,
            area.bottom - height - margin,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        if !hwnd.is_null() {
            STATE.with(|s| {
                if let Some(state) = s.get() {
                    present(hwnd, state);
                }
            });
            // cada animación elegida llega igual que se va, pero al revés
            STATE.with(|s| {
                if let Some(state) = s.get().filter(|state| state.kind.is_some()) {
                    animate(hwnd, state, state.kind, true);
                }
            });
            ShowWindow(hwnd, 4);
            ON_SCREEN.store(hwnd, Ordering::SeqCst);
            SetTimer(hwnd, 1, TICK_MS, std::ptr::null());
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
        for f in fonts {
            DeleteObject(f);
        }
    }
}
