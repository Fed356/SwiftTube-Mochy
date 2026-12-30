// SwiftTube: la mascota. El personaje del tema en una ventanita transparente que se puede arrastrar; con clic derecho
// se bloquea en su sitio. Puede vivir solo en el escritorio (las ventanas la tapan) o quedarse encima de todo.
use crate::frames::Frames;
use crate::theme::Skin;
use std::cell::{Cell, OnceCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Off,
    Desktop,
    Always,
}

impl Mode {
    pub(crate) fn from_key(key: &str) -> Mode {
        match key {
            "desktop" => Mode::Desktop,
            "always" => Mode::Always,
            _ => Mode::Off,
        }
    }
}

// alto de la mascota a 100% de escala
const HEIGHT: f32 = 170.0;
const TICK_MS: u32 = 15;

static CURRENT: AtomicU64 = AtomicU64::new(0);
static SHOWN: Mutex<Option<(Mode, Skin)>> = Mutex::new(None);

// se llama en cada cuadro de la app; solo hace algo cuando cambia el ajuste o el tema
pub(crate) fn apply(mode: Mode, skin: Skin) {
    let Ok(mut shown) = SHOWN.lock() else { return };
    if *shown == Some((mode, skin)) {
        return;
    }
    *shown = Some((mode, skin));
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    if mode != Mode::Off {
        let _ = std::thread::Builder::new().name("swifttube-mascota".into()).spawn(move || run(id, mode, skin));
    }
}

// el GIF propio cambió: en el próximo cuadro se vuelve a cargar
pub(crate) fn reload() {
    if let Ok(mut shown) = SHOWN.lock() {
        *shown = None;
    }
}

// ---------- la imagen ----------

// de rgba a lo que pide windows: bgra premultiplicado en un u32. `circle` recorta el fondo en redondo
fn prepare(rgba: &[u8], width: u32, height: u32, circle: bool) -> Vec<u32> {
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = cx.min(cy);
    rgba.chunks_exact(4)
        .take((width * height) as usize)
        .enumerate()
        .map(|(i, p)| {
            let mut alpha = p[3] as f32 / 255.0;
            if circle {
                let (x, y) = ((i as u32 % width.max(1)) as f32 + 0.5, (i as u32 / width.max(1)) as f32 + 0.5);
                alpha *= (radius - (x - cx).hypot(y - cy) + 0.5).clamp(0.0, 1.0);
            }
            let v = |c: u8| (c as f32 * alpha).round() as u32;
            (((alpha * 255.0).round() as u32) << 24) | (v(p[0]) << 16) | (v(p[1]) << 8) | v(p[2])
        })
        .collect()
}

struct Art {
    width: i32,
    height: i32,
    frames: Vec<Vec<u32>>,
    secs: f32,
    // con un solo cuadro la mascota da saltitos para no quedarse quieta
    bounce: bool,
}

fn load(skin: Skin, height: u32) -> Option<Art> {
    let mut circle = false;
    let mut frames: Option<Frames> = None;
    if skin == Skin::Custom {
        if let Some(data) = super::skin::load_custom_file("custom_dancer").or_else(|| super::skin::load_custom_file("custom_chibi")) {
            frames = crate::frames::animated(&data, height, 150);
        }
    }
    if frames.is_none() {
        let (bytes, cols, rows, count, secs, round) = super::skin::pet_art(skin);
        circle = round;
        frames = crate::frames::sheet(bytes, cols, rows, count, height, secs);
    }
    let frames = frames?;
    let images: Vec<Vec<u32>> = frames.images.iter().map(|f| prepare(f, frames.width, frames.height, circle)).collect();
    let bounce = images.len() == 1;
    Some(Art { width: frames.width as i32, height: frames.height as i32, frames: images, secs: frames.secs, bounce })
}

// ---------- la ventana ----------

#[repr(C)]
#[derive(Clone, Copy)]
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
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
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
    fn SetCapture(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseCapture() -> i32;
    fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    fn GetForegroundWindow() -> *mut c_void;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    fn GetClassNameW(hwnd: *mut c_void, name: *mut u16, max: i32) -> i32;
    fn CreatePopupMenu() -> *mut c_void;
    fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: *mut c_void, flags: u32, x: i32, y: i32, reserved: i32, hwnd: *mut c_void, rect: *const Rect) -> i32;
    fn DestroyMenu(menu: *mut c_void) -> i32;
    fn GetDpiForSystem() -> u32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn CreateDIBSection(hdc: *mut c_void, info: *const BitmapInfo, usage: u32, bits: *mut *mut c_void, section: *mut c_void, offset: u32) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn DeleteDC(hdc: *mut c_void) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

struct State {
    id: u64,
    mode: Mode,
    art: Art,
    // el lienzo que windows copia a la pantalla: un poco más alto que la imagen, para los saltitos
    dc: *mut c_void,
    bits: *mut u32,
    canvas_height: i32,
    born: Instant,
    // en pausa (otra ventana tiene el foco): desde cuándo, y cuánto tiempo lleva parada en total para seguir donde se quedó
    frozen: Cell<Option<Instant>>,
    idle: Cell<Duration>,
    drawn: Cell<(usize, i32)>,
    ticks: Cell<u32>,
    locked: Cell<bool>,
    // mientras se arrastra: dónde se agarró, respecto a la esquina de la ventana
    grab: Cell<Option<(i32, i32)>>,
    // en el modo escritorio: si ahora mismo está por encima porque se está viendo el escritorio
    raised: Cell<Option<bool>>,
    // con el menú abierto no se reordena, o la mascota lo taparía
    menu_open: Cell<bool>,
}

thread_local! {
    static STATE: OnceCell<State> = const { OnceCell::new() };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn position_file() -> std::path::PathBuf {
    mochy_core::profiles::base_dir().join("mascota.txt")
}

fn saved() -> Option<(i32, i32, bool)> {
    let text = std::fs::read_to_string(position_file()).ok()?;
    let mut parts = text.split_whitespace();
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()? == "1"))
}

unsafe fn save(hwnd: *mut c_void, locked: bool) {
    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(hwnd, &mut rect) != 0 {
        let _ = std::fs::write(position_file(), format!("{} {} {}", rect.left, rect.top, locked as u8));
    }
}

// pinta el cuadro que toca, si cambió
unsafe fn draw(hwnd: *mut c_void, state: &State) {
    let art = &state.art;
    let time = state.born.elapsed().saturating_sub(state.idle.get()).as_secs_f32();
    let frame = (time / art.secs) as usize % art.frames.len().max(1);
    let room = state.canvas_height - art.height;
    let top = if art.bounce { room - ((time * std::f32::consts::TAU).sin().abs() * room as f32) as i32 } else { room };
    if state.drawn.get() == (frame, top) {
        return;
    }
    state.drawn.set((frame, top));
    let Some(pixels) = art.frames.get(frame) else { return };
    let canvas = std::slice::from_raw_parts_mut(state.bits, (art.width * state.canvas_height) as usize);
    canvas.fill(0);
    let start = (top.clamp(0, room) * art.width) as usize;
    if let Some(target) = canvas.get_mut(start..start + pixels.len()) {
        target.copy_from_slice(pixels);
    }
    let size = Size { width: art.width, height: state.canvas_height };
    let origin = Point { x: 0, y: 0 };
    // mezcla con la transparencia de cada píxel
    let blend = Blend { op: 0, flags: 0, alpha: 255, format: 1 };
    UpdateLayeredWindow(hwnd, std::ptr::null_mut(), std::ptr::null(), &size, state.dc, &origin, 0, &blend, 2);
}

const KEEP_PLACE: u32 = 0x0001 | 0x0002 | 0x0010; // sin cambiar tamaño, posición ni foco

// donde colocar la mascota cuando va "encima de todo": justo debajo de la ventanita si está en pantalla
fn above() -> isize {
    let popup = crate::popup::window();
    if popup.is_null() {
        -1
    } else {
        popup as isize
    }
}

// en el modo escritorio las ventanas la tapan, pero al mostrar el escritorio tiene que seguir viéndose
unsafe fn arrange(hwnd: *mut c_void, state: &State) {
    if state.mode == Mode::Always {
        SetWindowPos(hwnd, above(), 0, 0, 0, 0, KEEP_PLACE);
        return;
    }
    let front = GetForegroundWindow();
    if front == hwnd {
        return;
    }
    let mut name = [0u16; 64];
    let length = GetClassNameW(front, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&name[..length.min(name.len())]);
    // la barra de tareas no cambia nada
    if class == "Shell_TrayWnd" && state.raised.get().is_some() {
        return;
    }
    // con otro monitor, el escritorio puede tener el foco mientras un programa sigue encima de la mascota
    let desktop = (class == "Progman" || class == "WorkerW") && !crate::desktop::covered(hwnd, front);
    if state.raised.get() == Some(desktop) {
        return;
    }
    state.raised.set(Some(desktop));
    if desktop {
        SetWindowPos(hwnd, above(), 0, 0, 0, 0, KEEP_PLACE);
    } else {
        SetWindowPos(hwnd, -2, 0, 0, 0, 0, KEEP_PLACE);
        SetWindowPos(hwnd, 1, 0, 0, 0, 0, KEEP_PLACE);
    }
}

// solo en el modo escritorio: si hay otra ventana al frente la mascota se queda quieta; "siempre visible" nunca se pausa
fn unfocused(state: &State) -> bool {
    state.mode == Mode::Desktop && state.raised.get() == Some(false)
}

// congela o reanuda la animación según el foco; devuelve si está en pausa
fn pause_when_unfocused(state: &State) -> bool {
    if unfocused(state) && state.grab.get().is_none() {
        if state.frozen.get().is_none() {
            state.frozen.set(Some(Instant::now()));
        }
        true
    } else {
        if let Some(since) = state.frozen.take() {
            state.idle.set(state.idle.get() + since.elapsed());
        }
        false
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

unsafe fn drop_pet(hwnd: *mut c_void, state: &State) {
    if state.grab.take().is_some() {
        ReleaseCapture();
        save(hwnd, state.locked.get());
    }
}

// el menú del clic derecho
unsafe fn menu(hwnd: *mut c_void, state: &State) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let label = wide(if state.locked.get() { "Desbloquear" } else { "Bloquear" });
    AppendMenuW(menu, 0, 1, label.as_ptr());
    let mut point = Point { x: 0, y: 0 };
    GetCursorPos(&mut point);
    // sin esto el menú no se cierra al pulsar fuera
    SetForegroundWindow(hwnd);
    state.menu_open.set(true);
    // devuelve la opción elegida en vez de mandarla como mensaje
    let chosen = TrackPopupMenu(menu, 0x0100 | 0x0002, point.x, point.y, 0, hwnd, std::ptr::null());
    state.menu_open.set(false);
    // abrir el menú la trae al frente: que no se quede encima de la ventanita
    let popup = crate::popup::window();
    if !popup.is_null() {
        SetWindowPos(hwnd, popup as isize, 0, 0, 0, 0, KEEP_PLACE);
    }
    PostMessageW(hwnd, 0, 0, 0);
    DestroyMenu(menu);
    if chosen == 1 {
        state.locked.set(!state.locked.get());
        save(hwnd, state.locked.get());
    }
}

unsafe extern "system" fn wnd_proc(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize {
    const WM_DESTROY: u32 = 0x0002;
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const WM_TIMER: u32 = 0x0113;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONUP: u32 = 0x0205;
    match message {
        WM_MOUSEACTIVATE => return 3,
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_TIMER | WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {}
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    STATE.with(|s| {
        let Some(state) = s.get() else { return };
        match message {
            WM_TIMER => {
                if CURRENT.load(Ordering::SeqCst) != state.id {
                    dust(hwnd, state, false);
                    DestroyWindow(hwnd);
                    return;
                }
                if let Some(grab) = state.grab.get() {
                    if button_down() {
                        follow(hwnd, grab);
                    } else {
                        drop_pet(hwnd, state);
                    }
                }
                if !pause_when_unfocused(state) {
                    draw(hwnd, state);
                }
                let ticks = state.ticks.get().wrapping_add(1);
                state.ticks.set(ticks);
                if ticks % 20 == 0 && state.grab.get().is_none() && !state.menu_open.get() {
                    arrange(hwnd, state);
                }
            }
            // bloqueada, el clic izquierdo no hace nada
            WM_LBUTTONDOWN if !state.locked.get() => {
                let mut point = Point { x: 0, y: 0 };
                let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                if GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                    state.grab.set(Some((point.x - rect.left, point.y - rect.top)));
                    SetCapture(hwnd);
                }
            }
            WM_MOUSEMOVE => {
                if let Some(grab) = state.grab.get() {
                    follow(hwnd, grab);
                }
            }
            WM_LBUTTONUP => drop_pet(hwnd, state),
            WM_RBUTTONUP => menu(hwnd, state),
            _ => {}
        }
    });
    0
}

fn run(id: u64, mode: Mode, skin: Skin) {
    let scale = (unsafe { GetDpiForSystem() } as f32 / 96.0).clamp(1.0, 4.0);
    let Some(art) = load(skin, (HEIGHT * scale).round() as u32) else { return };
    // mientras se cargaba pudo cambiar el tema o el ajuste
    if CURRENT.load(Ordering::SeqCst) != id {
        return;
    }
    let width = art.width;
    let canvas_height = art.height + if art.bounce { art.height / 10 } else { 0 };

    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        // alto negativo: las filas van de arriba hacia abajo
        let info = BitmapInfo { size: 40, width, height: -canvas_height, planes: 1, bit_count: 32, compression: 0, image_size: 0, x_per_meter: 0, y_per_meter: 0, used: 0, important: 0, colors: [0] };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(dc);
            return;
        }
        let old = SelectObject(dc, bitmap);

        // donde se dejó la última vez; si no, abajo a la izquierda (a la derecha salen las notificaciones)
        let mut area = Rect { left: 0, top: 0, right: 1280, bottom: 720 };
        SystemParametersInfoW(0x0030, 0, (&mut area as *mut Rect).cast(), 0);
        let (mut x, mut y, locked) = saved().unwrap_or((area.left + 40, area.bottom - canvas_height, false));
        // que no quede fuera de las pantallas (76 a 79: el rectángulo que las abarca a todas)
        let (left, top) = (GetSystemMetrics(76), GetSystemMetrics(77));
        x = x.min(left + GetSystemMetrics(78) - width).max(left);
        y = y.min(top + GetSystemMetrics(79) - canvas_height).max(top);

        STATE.with(|s| {
            let _ = s.set(State {
                id,
                mode,
                art,
                dc,
                bits: bits.cast(),
                canvas_height,
                born: Instant::now(),
                frozen: Cell::new(None),
                idle: Cell::new(Duration::ZERO),
                drawn: Cell::new((usize::MAX, 0)),
                ticks: Cell::new(0),
                locked: Cell::new(locked),
                grab: Cell::new(None),
                raised: Cell::new(None),
                menu_open: Cell::new(false),
            });
        });

        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("SwiftTubeMascota");
        let class = WndClass {
            style: 0,
            wnd_proc,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            // 32646: la flecha de mover
            cursor: LoadCursorW(std::ptr::null_mut(), 32646 as *const u16),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        RegisterClassW(&class);
        // transparente por píxel, fuera de la barra de tareas y sin tomar el foco
        let topmost = if mode == Mode::Always { 0x0000_0008 } else { 0 };
        let hwnd = CreateWindowExW(
            0x0008_0000 | 0x0000_0080 | 0x0800_0000 | topmost,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0x8000_0000,
            x,
            y,
            width,
            canvas_height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        if !hwnd.is_null() {
            STATE.with(|s| {
                if let Some(state) = s.get() {
                    draw(hwnd, state);
                    ShowWindow(hwnd, 4);
                    arrange(hwnd, state);
                    dust(hwnd, state, true);
                }
            });
            SetTimer(hwnd, 1, TICK_MS, std::ptr::null());
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
}

// la mascota llega y se va con temblor y polvo
unsafe fn dust(hwnd: *mut c_void, state: &State, entering: bool) {
    let width = state.art.width;
    let pixels = std::slice::from_raw_parts(state.bits, (width * state.canvas_height) as usize);
    crate::popup::crumble(hwnd, pixels, width, 1.0, entering);
}
