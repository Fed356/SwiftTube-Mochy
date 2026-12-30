// SwiftTube: la letra en el escritorio. Solo las líneas, sin tarjeta, con la tipografía y el neón de Lyrics. Vive
// siempre en el escritorio (las ventanas la tapan) y se queda quieta mientras el escritorio no está al frente.
// Desbloqueada se arrastra y se agranda desde su esquina; bloqueada queda fija y sin fondo.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Config {
    pub locked: bool,
    pub face: u8,
    pub neon: u8,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);

// se llama en cada vuelta de la app: None la cierra
pub(crate) fn apply(config: Option<Config>) {
    if let Ok(mut current) = CONFIG.lock() {
        *current = config;
    }
    if config.is_some() && !RUNNING.swap(true, Ordering::SeqCst) {
        let started = std::thread::Builder::new().name("swifttube-letra".into()).spawn(|| {
            run();
            RUNNING.store(false, Ordering::SeqCst);
        });
        if started.is_err() {
            RUNNING.store(false, Ordering::SeqCst);
        }
    }
}

fn config() -> Option<Config> {
    CONFIG.lock().ok().and_then(|c| *c)
}

// medidas a 100% de escala
const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 150.0;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;

#[derive(Clone, Copy)]
struct Layout {
    width: i32,
    height: i32,
    line: Rect,
    next: Rect,
    grip: Rect,
}

fn layout(scale: f32) -> Layout {
    let px = |v: f32| (v * scale).round() as i32;
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect { left: px(x), top: px(y), right: px(x + w), bottom: px(y + h) };
    Layout {
        width: px(WIDTH),
        height: px(HEIGHT),
        line: rect(16.0, 6.0, WIDTH - 32.0, 104.0),
        next: rect(16.0, 112.0, WIDTH - 32.0, 30.0),
        grip: rect(WIDTH - GRIP, HEIGHT - GRIP, GRIP, GRIP),
    }
}

struct State {
    dpi: f32,
    zoom: Cell<f32>,
    cover: Arc<Mutex<Option<Cover>>>,
    wanted: RefCell<String>,
    drawn: RefCell<String>,
    shown_line: RefCell<String>,
    changed: Cell<Instant>,
    // si el escritorio es lo que está al frente
    raised: Cell<Option<bool>>,
    grab: Cell<Option<(i32, i32)>>,
    sizing: Cell<Option<i32>>,
    ticks: Cell<u32>,
    menu_open: Cell<bool>,
}

impl State {
    fn layout(&self) -> Layout {
        layout(self.dpi * self.zoom.get())
    }
}

thread_local! {
    static STATE: OnceCell<State> = const { OnceCell::new() };
}

unsafe fn draw(hwnd: *mut c_void, state: &State, config: Config) {
    let Some(song) = SONG.lock().ok().and_then(|s| s.clone()) else { return };
    let scale = state.dpi * state.zoom.get();
    let l = state.layout();
    let (_, sung, _, _) = now_playing();
    let (line, next) = lines_at(&song, sung);

    if *state.wanted.borrow() != song.cover {
        *state.wanted.borrow_mut() = song.cover.clone();
        if !song.cover.is_empty() {
            fetch_cover(song.cover.clone(), state.cover.clone());
        }
    }
    if *state.shown_line.borrow() != line {
        *state.shown_line.borrow_mut() = line.to_string();
        state.changed.set(Instant::now());
    }
    let fade = (state.changed.get().elapsed().as_secs_f32() / 0.22).min(1.0);
    let tones = state.cover.lock().ok().and_then(|c| c.as_ref().filter(|c| c.url == song.cover).map(|c| c.tones));
    let look = format!("{line}|{next}|{fade:.2}|{}|{}|{}|{}|{tones:?}", config.locked, config.face, config.neon, l.width);
    if *state.drawn.borrow() == look {
        return;
    }

    let Some(mut pen) = Surface::new(l.width, l.height) else { return };
    *state.drawn.borrow_mut() = look;
    let width = l.width;
    let mut canvas = vec![0u32; (l.width * l.height) as usize];
    // desbloqueada tiene un fondo suave, para ver dónde está y poder agarrarla
    if !config.locked {
        let whole = Rect { left: 0, top: 0, right: l.width, bottom: l.height };
        fill(&mut canvas, width, whole, RADIUS * scale, [0.0; 3], 0.28);
    }

    write(pen.dc, config.face, 21.0 * scale * size_factor(config.face), next, l.next, CENTER | ONE_LINE | MIDDLE | ELLIPSIS);
    let soft = pen.take_mask();
    ink(&mut canvas, width, &soft, scale, None, WHITE, 0.62);
    write_line(pen.dc, config.face, scale, 1.5, line, l.line);
    let words = pen.take_mask();
    ink(&mut canvas, width, &words, scale, neon_tones(config.neon, tones), WHITE, 0.25 + 0.75 * fade);

    if !config.locked {
        let dot = (2.0 * scale).round().max(2.0) as i32;
        let step = (4.0 * scale).round().max(3.0) as i32;
        let inset = (6.0 * scale).round() as i32;
        for (i, j) in [(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)] {
            let (right, bottom) = (l.width - inset - i * step, l.height - inset - j * step);
            fill(&mut canvas, width, Rect { left: right - dot, top: bottom - dot, right, bottom }, dot as f32 / 2.0, WHITE, 0.6);
        }
    }

    pen.pixels().copy_from_slice(&canvas);
    let size = Size { width: l.width, height: l.height };
    let origin = Point { x: 0, y: 0 };
    let blend = Blend { op: 0, flags: 0, alpha: 255, format: 1 };
    UpdateLayeredWindow(hwnd, std::ptr::null_mut(), std::ptr::null(), &size, pen.dc, &origin, 0, &blend, 2);
}

fn position_file() -> std::path::PathBuf {
    mochy_core::profiles::base_dir().join("escritorio.txt")
}

fn saved() -> Option<(i32, i32, f32)> {
    let text = std::fs::read_to_string(position_file()).ok()?;
    let mut parts = text.split_whitespace();
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

unsafe fn save(hwnd: *mut c_void, zoom: f32) {
    let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(hwnd, &mut rect) != 0 {
        let _ = std::fs::write(position_file(), format!("{} {} {zoom:.2}", rect.left, rect.top));
    }
}

unsafe fn fit_zoom(dpi: f32, zoom: f32) -> f32 {
    let area = work_area();
    let most = MAX_ZOOM.min((area.right - area.left) as f32 / (WIDTH * dpi)).max(MIN_ZOOM);
    (zoom.clamp(MIN_ZOOM, most) * 100.0).round() / 100.0
}

unsafe fn set_zoom(hwnd: *mut c_void, state: &State, zoom: f32) {
    let zoom = fit_zoom(state.dpi, zoom);
    if (zoom - state.zoom.get()).abs() < 0.005 {
        return;
    }
    state.zoom.set(zoom);
    let l = state.layout();
    SetWindowPos(hwnd, 0, 0, 0, l.width, l.height, 0x0002 | 0x0004 | 0x0010);
    state.drawn.borrow_mut().clear();
}

// suelta lo que se estuviera arrastrando y lo recuerda
unsafe fn release(hwnd: *mut c_void, state: &State) {
    let moved = state.grab.take().is_some();
    let sized = state.sizing.take().is_some();
    if moved || sized {
        ReleaseCapture();
        save(hwnd, state.zoom.get());
    }
}

unsafe fn drag(hwnd: *mut c_void, state: &State) {
    if let Some(offset) = state.sizing.get() {
        let mut point = Point { x: 0, y: 0 };
        let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        if GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
            set_zoom(hwnd, state, (point.x + offset - rect.left) as f32 / (WIDTH * state.dpi));
        }
    } else if let Some(grab) = state.grab.get() {
        follow(hwnd, grab);
    }
}

unsafe fn menu(hwnd: *mut c_void, state: &State) {
    let Some(config) = config() else { return };
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let lock = wide(if config.locked { "Desbloquear" } else { "Fijar" });
    AppendMenuW(menu, 0, 1, lock.as_ptr());
    let hide = wide("Quitar del escritorio");
    AppendMenuW(menu, 0, 2, hide.as_ptr());
    let original = wide("Tamaño original");
    if !config.locked {
        AppendMenuW(menu, 0, 3, original.as_ptr());
    }
    let mut point = Point { x: 0, y: 0 };
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    state.menu_open.set(true);
    let chosen = TrackPopupMenu(menu, 0x0100 | 0x0002, point.x, point.y, 0, hwnd, std::ptr::null());
    state.menu_open.set(false);
    PostMessageW(hwnd, 0, 0, 0);
    DestroyMenu(menu);
    match chosen {
        1 => {
            if let Ok(mut current) = CONFIG.lock() {
                if let Some(c) = current.as_mut() {
                    c.locked = !config.locked;
                }
            }
            state.drawn.borrow_mut().clear();
            push(MediaKey::DeskLock(!config.locked));
        }
        2 => push(MediaKey::DeskClose),
        3 => {
            set_zoom(hwnd, state, 1.0);
            save(hwnd, state.zoom.get());
        }
        _ => {}
    }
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
        WM_MOUSEACTIVATE => return 3,
        WM_SETCURSOR => {
            let mut point = Point { x: 0, y: 0 };
            let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
            let unlocked = config().is_some_and(|c| !c.locked);
            if unlocked && GetCursorPos(&mut point) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                let over = STATE.with(|s| s.get().is_some_and(|state| state.sizing.get().is_some() || state.layout().grip.has(point.x - rect.left, point.y - rect.top)));
                if over {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), 32642 as *const u16));
                    return 1;
                }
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
                    DestroyWindow(hwnd);
                    return;
                };
                if state.grab.get().is_some() || state.sizing.get().is_some() {
                    if button_down() {
                        drag(hwnd, state);
                    } else {
                        release(hwnd, state);
                    }
                }
                let ticks = state.ticks.get().wrapping_add(1);
                state.ticks.set(ticks);
                if ticks % 6 == 0 && !state.menu_open.get() {
                    arrange(hwnd, &state.raised);
                }
                // en pausa mientras el escritorio no está al frente; solo se dibuja si acaba de cambiar de tamaño o de candado
                if state.raised.get() == Some(true) || state.drawn.borrow().is_empty() {
                    draw(hwnd, state, config);
                }
            }
            WM_LBUTTONDOWN => {
                if config().is_none_or(|c| c.locked) {
                    return;
                }
                let mut point = Point { x: 0, y: 0 };
                let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                if GetCursorPos(&mut point) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
                    return;
                }
                if state.layout().grip.has(x, y) {
                    state.sizing.set(Some(rect.right - point.x));
                } else {
                    state.grab.set(Some((point.x - rect.left, point.y - rect.top)));
                }
                SetCapture(hwnd);
            }
            WM_MOUSEMOVE => drag(hwnd, state),
            WM_LBUTTONUP => release(hwnd, state),
            WM_RBUTTONUP => menu(hwnd, state),
            _ => {}
        }
    });
    0
}

fn run() {
    register_fonts();
    let dpi = (unsafe { GetDpiForSystem() } as f32 / 96.0).clamp(1.0, 4.0);
    let (spot_saved, zoom) = match saved() {
        Some((x, y, zoom)) => (Some((x, y)), unsafe { fit_zoom(dpi, zoom) }),
        None => (None, unsafe { fit_zoom(dpi, 1.0) }),
    };
    let l = layout(dpi * zoom);
    STATE.with(|s| {
        let _ = s.set(State {
            dpi,
            zoom: Cell::new(zoom),
            cover: Arc::new(Mutex::new(None)),
            wanted: RefCell::new(String::new()),
            drawn: RefCell::new(String::new()),
            shown_line: RefCell::new(String::new()),
            changed: Cell::new(Instant::now()),
            raised: Cell::new(None),
            grab: Cell::new(None),
            sizing: Cell::new(None),
            ticks: Cell::new(0),
            menu_open: Cell::new(false),
        });
    });

    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("SwiftTubeLetrasEscritorio");
        let class = WndClass {
            style: 0,
            wnd_proc,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        RegisterClassW(&class);

        // donde se dejó; si no, en el centro. Que no quede fuera de las pantallas
        let (mut x, mut y) = spot_saved.unwrap_or_else(|| spot(2, l.width, l.height));
        let (left, top) = (GetSystemMetrics(76), GetSystemMetrics(77));
        x = x.min(left + GetSystemMetrics(78) - l.width).max(left);
        y = y.min(top + GetSystemMetrics(79) - l.height).max(top);

        // por capas, fuera de la barra de tareas y sin tomar el foco; no es "siempre encima"
        let hwnd = CreateWindowExW(
            0x0008_0000 | 0x0000_0080 | 0x0800_0000,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0x8000_0000,
            x,
            y,
            l.width,
            l.height,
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
                ShowWindow(hwnd, 4);
                arrange(hwnd, &state.raised);
            }
        });
        SetTimer(hwnd, 1, TICK_MS, std::ptr::null());
        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}
