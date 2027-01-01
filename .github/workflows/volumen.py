# Ajustes que se aplican solo al compilar para Android. No cambian los archivos del repositorio.
import pathlib, re

def cambiar(ruta, viejo, nuevo):
    p = pathlib.Path(ruta)
    s = p.read_text(encoding="utf-8")
    assert s.count(viejo) == 1, f"{ruta}: no encontré una sola vez: {viejo!r}"
    p.write_text(s.replace(viejo, nuevo), encoding="utf-8")

# el selector de archivos de computadora no existe en Android
ruta = pathlib.Path("native/src/shell/settings.rs")
s, n = re.subn(r"(?ms)^fn pick_file\(.*?^}", '''fn pick_file(title: &str, exts: &[&str]) -> Option<String> {
    crate::system::pick_file_now(title, "Imagen", exts).map(|p| p.to_string_lossy().into_owned())
}''', ruta.read_text(encoding="utf-8"))
assert n == 1, "no encontré pick_file"
ruta.write_text(s, encoding="utf-8")

# para hablar con el volumen de Android
cambiar("native/Cargo.toml",
    'features = ["android-native-activity"] }',
    'features = ["android-native-activity"] }\njni = "0.21"\nab_glyph = "0.2"')

# la app recibe las teclas de volumen
cambiar("native/src/lib.rs",
    "run_window(EventLoop::with_user_event().with_android_app(app).build(),",
    "shell::android_volume::init(app.vm_as_ptr(), app.activity_as_ptr());\n    run_window(EventLoop::with_user_event().with_android_app(app).handle_volume_keys().build(),")

cambiar("native/src/lib.rs",
    "                // media keys work even while typing in a field",
    '''                #[cfg(target_os = "android")]
                {
                    let step = match &event.logical_key {
                        Key::Named(NamedKey::AudioVolumeUp) => Some(1),
                        Key::Named(NamedKey::AudioVolumeDown) => Some(-1),
                        _ => None,
                    };
                    if let Some(step) = step {
                        r.shell.volume_key(step);
                        r.dirty = true;
                        return;
                    }
                }
                // media keys work even while typing in a field''')

# el panel
PANEL = r'''// tu panel de volumen en Android: mismo dibujo y animaciones, con el dedo en lugar del raton
use super::{settings_prefs, Shell};
use crate::gfx::{Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::popup_anim::{self, Kind};
use crate::ui::{div, id, Ui};
use ab_glyph::{point, Font, FontRef, ScaleFont};
use jni::objects::{JObject, JValue};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

type Rgb = [f32; 3];

//@MEDIDAS
//@PINCELES
//@DESENFOQUE

// ---------- el volumen de Android ----------

static VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ACTIVITY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
const MUSIC: i32 = 3;

pub(crate) fn init(vm: *mut c_void, activity: *mut c_void) {
    VM.store(vm, Ordering::SeqCst);
    ACTIVITY.store(activity, Ordering::SeqCst);
}

fn with_audio<T>(f: impl FnOnce(&mut jni::JNIEnv, &JObject) -> Option<T>) -> Option<T> {
    let vm = unsafe { jni::JavaVM::from_raw(VM.load(Ordering::SeqCst).cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(ACTIVITY.load(Ordering::SeqCst).cast()) };
    let name = env.new_string("audio").ok()?;
    let audio = env
        .call_method(&activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])
        .ok()?
        .l()
        .ok()?;
    let result = f(&mut env, &audio);
    if result.is_none() {
        let _ = env.exception_clear();
    }
    let _ = env.delete_local_ref(audio);
    let _ = env.delete_local_ref(name);
    result
}

fn number(env: &mut jni::JNIEnv, audio: &JObject, method: &str) -> Option<i32> {
    env.call_method(audio, method, "(I)I", &[JValue::Int(MUSIC)]).ok()?.i().ok()
}

// de 0 a 1
fn volume() -> f32 {
    with_audio(|env, audio| {
        let now = number(env, audio, "getStreamVolume")?;
        let max = number(env, audio, "getStreamMaxVolume")?;
        Some(now as f32 / max.max(1) as f32)
    })
    .unwrap_or(0.0)
}

fn set_volume(level: f32) {
    with_audio(|env, audio| {
        let max = number(env, audio, "getStreamMaxVolume")?;
        let step = (level.clamp(0.0, 1.0) * max as f32).round() as i32;
        env.call_method(audio, "setStreamVolume", "(III)V", &[JValue::Int(MUSIC), JValue::Int(step), JValue::Int(0)]).ok()?;
        Some(())
    });
}

fn step_volume(step: i32, flags: i32) {
    with_audio(|env, audio| {
        env.call_method(audio, "adjustStreamVolume", "(III)V", &[JValue::Int(MUSIC), JValue::Int(step), JValue::Int(flags)]).ok()?;
        Some(())
    });
}

// ---------- las letras ----------

static FONT_DATA: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

// la del telefono, otra para japones y chino, y la de la app por si faltan
fn fonts() -> Vec<FontRef<'static>> {
    let data = FONT_DATA.get_or_init(|| {
        let mut all: Vec<Vec<u8>> = ["/system/fonts/Roboto-Regular.ttf", "/system/fonts/NotoSansCJK-Regular.ttc", "/system/fonts/DroidSansFallback.ttf"]
            .iter()
            .filter_map(|path| std::fs::read(path).ok())
            .collect();
        all.push(include_bytes!("../../assets/fonts/inter_semibold.ttf").to_vec());
        all
    });
    data.iter().filter_map(|bytes| FontRef::try_from_slice_and_index(bytes, 0).ok()).collect()
}

fn write(c: &mut Canvas, fonts: &[FontRef<'static>], size: f32, value: &str, r: (f32, f32, f32, f32), s: f32, center: bool) {
    let Some(main) = fonts.first() else { return };
    let em = size * s;
    let scale_of = |f: &FontRef<'static>| em * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0);
    let pick = |ch: char| fonts.iter().find(|f| f.glyph_id(ch).0 != 0).unwrap_or(main);
    let advance = |ch: char| {
        let f = pick(ch);
        f.as_scaled(scale_of(f)).h_advance(f.glyph_id(ch))
    };
    let room = (r.2 - r.0) * s;
    let mut chars: Vec<char> = value.chars().collect();
    let mut wide: f32 = chars.iter().map(|&ch| advance(ch)).sum();
    if wide > room {
        let dots = advance('…');
        while wide + dots > room {
            let Some(last) = chars.pop() else { break };
            wide -= advance(last);
        }
        chars.push('…');
        wide += dots;
    }
    let line = main.as_scaled(scale_of(main));
    let baseline = r.1 * s + ((r.3 - r.1) * s - (line.ascent() - line.descent())) / 2.0 + line.ascent();
    let mut x = if center { r.0 * s + (room - wide) / 2.0 } else { r.0 * s };
    for ch in chars {
        let f = pick(ch);
        let glyph = f.glyph_id(ch).with_scale_and_position(scale_of(f), point(x, baseline));
        if let Some(shape) = f.outline_glyph(glyph) {
            let bounds = shape.px_bounds();
            shape.draw(|gx, gy, cover| c.blend(bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32, [255.0; 3], cover));
        }
        x += advance(ch);
    }
}

// ---------- el panel ----------

struct View<'a> {
    background: &'a [u32],
    photo: Option<&'a image::RgbaImage>,
    level: f32,
    muted: bool,
    tint: Option<[f32; 3]>,
    amp: f32,
    time: f32,
    scale: f32,
}

fn render(px: &mut [u32], view: &View, fonts: &[FontRef<'static>], info: (&str, &str, bool), w: i32, h: i32) {
    let s = view.scale;
    let (title, artist, playing) = info;
    {
//@DIBUJO
    let mut c = Canvas { px: &mut *px, w, h };
    let title = if title.is_empty() { "SwiftTube" } else { title };
    write(&mut c, fonts, 36.0, title, (196.0, 38.0, 478.0, 86.0), s, false);
    write(&mut c, fonts, 20.0, artist, (198.0, 86.0, 478.0, 114.0), s, false);
    let number = if view.muted { "0".to_string() } else { format!("{}", (view.level * 100.0).round() as i32) };
    write(&mut c, fonts, 30.0, &number, (666.0, 158.0, 728.0, 200.0), s, true);

//@ESQUINAS
}

struct Panel {
    born: Instant,
    active: Instant,
    arriving: Option<Instant>,
    leaving: Option<Instant>,
    amp: f32,
    dragging: bool,
    ready: bool,
    back: Vec<u32>,
    tint: Option<[f32; 3]>,
    used: String,
    photo: Option<image::RgbaImage>,
    image: Option<(ImageId, u32, u32)>,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);
// la caratula ya descargada, con la direccion de la que salio
static COVER: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);
static WANTED: Mutex<String> = Mutex::new(String::new());

fn fetch_cover(url: &str) {
    let Ok(mut wanted) = WANTED.lock() else { return };
    if url.is_empty() || *wanted == url {
        return;
    }
    *wanted = url.to_string();
    let url = url.to_string();
    std::thread::spawn(move || {
        if let Some(bytes) = crate::notify::cover_bytes(&url) {
            if let Ok(mut cover) = COVER.lock() {
                *cover = Some((url, bytes));
            }
        }
    });
}

impl Shell {
    pub(crate) fn volume_key(&mut self, step: i32) {
        // con el panel apagado en Ajustes se ve el de Android
        let own = settings_prefs::volume_panel_enabled(&self.settings);
        step_volume(step, if own { 0 } else { 1 });
        if !own {
            return;
        }
        let Ok(mut slot) = PANEL.lock() else { return };
        let now = Instant::now();
        match slot.as_mut() {
            Some(panel) => {
                panel.active = now;
                panel.leaving = None;
            }
            None => {
                *slot = Some(Panel {
                    born: now,
                    active: now,
                    arriving: Some(now),
                    leaving: None,
                    amp: if self.playing() { 1.0 } else { 0.0 },
                    dragging: false,
                    ready: false,
                    back: Vec::new(),
                    tint: None,
                    used: String::from("-"),
                    photo: None,
                    image: None,
                });
            }
        }
    }
}

pub(super) fn awake() -> bool {
    PANEL.lock().is_ok_and(|p| p.is_some())
}

// cuantos puntos de pantalla mide cada unidad del diseno
fn unit(width: f32) -> f32 {
    0.5 * ((width - 60.0) / (W * 0.5)).clamp(0.3, 1.0)
}

// dibuja el fotograma y lo sube a la tarjeta grafica
pub(super) fn tick(shell: &Shell, gpu: &Gpu, renderer: &mut Renderer) {
    let Ok(mut slot) = PANEL.lock() else { return };
    let Some(panel) = slot.as_mut() else { return };
    if panel.leaving.is_none() && !panel.dragging && panel.active.elapsed().as_secs_f32() > STAY {
        panel.leaving = Some(Instant::now());
    }
    let gone = panel.leaving.map(|start| start.elapsed().as_secs_f32() / Kind::Quake.secs());
    if gone.is_some_and(|t| t >= 1.0) || !settings_prefs::volume_panel_enabled(&shell.settings) {
        if let Some((image, _, _)) = panel.image {
            renderer.remove_image(image);
        }
        *slot = None;
        return;
    }
    // pixeles por unidad, con tope para que la animacion no vaya a tirones
    let s = 1.5f32;
    let (w, h, margin) = ((W * s).round() as i32, (H * s).round() as i32, (MARGIN * s).round() as i32);
    let (ow, oh) = (w + 2 * margin, h + 2 * margin);
    if !panel.ready {
        panel.ready = true;
        panel.back = background(None, w, h, s);
        panel.photo = knob_photo(56.0 * s);
    }
    let (title, artist, url) = shell.current.as_ref().map_or_else(Default::default, |song| (song.title.clone(), song.artist_names(), song.thumbnail.clone()));
    fetch_cover(&url);
    if url != panel.used {
        let ready = COVER.lock().ok().and_then(|c| c.as_ref().filter(|(u, _)| *u == url).map(|(_, b)| b.clone()));
        if let Some(bytes) = ready {
            panel.back = background(Some(&bytes), w, h, s);
            panel.tint = cover_tint(&bytes);
            panel.used = url;
        } else if !panel.used.is_empty() {
            panel.back = background(None, w, h, s);
            panel.tint = None;
            panel.used.clear();
        }
    }
    let playing = shell.playing();
    panel.amp += (if playing { 1.0 } else { 0.0 } - panel.amp) * 0.2;
    if panel.amp < 0.01 {
        panel.amp = 0.0;
    }
    if panel.arriving.is_some_and(|start| start.elapsed().as_secs_f32() >= ARRIVE) {
        panel.arriving = None;
    }
    let coming = panel.arriving.map(|start| 1.0 - start.elapsed().as_secs_f32() / ARRIVE);
    let level = volume();
    let view = View { background: &panel.back, photo: panel.photo.as_ref(), level, muted: level <= 0.0, tint: panel.tint, amp: panel.amp, time: panel.born.elapsed().as_secs_f32(), scale: s };
    let mut shot = vec![0u32; (w * h) as usize];
    render(&mut shot, &view, &fonts(), (title.as_str(), artist.as_str(), playing), w, h);
    let mut out = vec![0u32; (ow * oh) as usize];
    match gone.or(coming) {
        Some(t) => popup_anim::frame(Kind::Quake, &mut out, ow, &shot, w, margin, t, s),
        None => {
            for (y, row) in shot.chunks(w as usize).enumerate() {
                let start = (y + margin as usize) * ow as usize + margin as usize;
                out[start..start + w as usize].copy_from_slice(row);
            }
        }
    }
    let rgba: Vec<u8> = out.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
    let (ow, oh) = (ow as u32, oh as u32);
    match panel.image {
        Some((image, iw, ih)) if iw == ow && ih == oh => {
            renderer.update_image_premul(gpu, image, ow, oh, &rgba);
        }
        _ => panel.image = Some((renderer.upload_image_premul(gpu, ow, oh, &rgba), ow, oh)),
    }
}

// lo pone en pantalla y atiende los toques: botones y barra
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, width: f32, top: f32) {
    let k = unit(width);
    let (x, y) = (40.0 * k, top + 40.0 * k);
    let me = id("android-volume");
    let mut button = None;
    {
        let Ok(mut slot) = PANEL.lock() else { return };
        let Some(panel) = slot.as_mut() else { return };
        if let Some((image, _, _)) = panel.image {
            scene.image(image, Rect::new(x - MARGIN * k, y - MARGIN * k, (W + 2.0 * MARGIN) * k, (H + 2.0 * MARGIN) * k), 0.0, 1.0);
        }
        if panel.leaving.is_some() {
            panel.dragging = false;
            return;
        }
        let finger = ui.input.pointer.map(|(px, py)| ((px - x) / k, (py - y) / k));
        let level_at = |dx: f32| ((dx - BAR.0) / (BAR.2 - BAR.0)).clamp(0.0, 1.0);
        // se pregunta en cada fotograma, así el panel queda anotado como arrastrable antes de que llegue el dedo
        let held = ui.dragging(me);
        if ui.input.pressed && ui.hovered(me) {
            panel.active = Instant::now();
            if let Some((px, py)) = ui.input.press_at {
                let (dx, dy) = ((px - x) / k, (py - y) / k);
                // el volumen solo cambia si se agarra la perilla (su radio es 31, se deja margen para el dedo)
                let knob = (BAR.0 + (BAR.2 - BAR.0) * volume()).clamp(BAR.0 + 18.6, BAR.2 - 18.6);
                if (BAR.1 - 30.0..=BAR.3 + 30.0).contains(&dy) && (dx - knob).abs() <= 60.0 {
                    panel.dragging = true;
                } else {
                    button = BUTTONS.iter().position(|b| (dx - b).hypot(dy - 74.0) <= 32.0);
                }
            }
        }
        if panel.dragging {
            if held {
                panel.active = Instant::now();
                if let Some((dx, _)) = finger {
                    set_volume(level_at(dx));
                }
            } else {
                panel.dragging = false;
            }
        }
    }
    match button {
        Some(0) => shell.previous(),
        Some(1) => shell.toggle_play(),
        Some(2) => shell.next(),
        _ => {}
    }
    ui.render(scene, text_system, div().id(me).size(W * k, H * k), Rect::new(x, y, W * k, H * k));
}
'''

# tu animacion de polvo, el aro, la foto y la descarga de la caratula tambien en Android
cambiar("native/src/lib.rs", "#[cfg(windows)]\nmod popup_anim;\n", '#[cfg(any(windows, target_os = "android"))]\nmod popup_anim;\n')
for firma in ["pub(crate) fn osd_photo(", "pub(crate) fn osd_ring("]:
    cambiar("native/src/shell/skin.rs", "#[cfg(windows)]\n" + firma, '#[cfg(any(windows, target_os = "android"))]\n' + firma)
cambiar("native/src/notify.rs", '#[cfg(target_os = "windows")]\npub(crate) fn cover_bytes(',
    '#[cfg(any(target_os = "windows", target_os = "android"))]\npub(crate) fn cover_bytes(')

# el panel
cambiar("native/src/shell/mod.rs", "mod volume;\n",
    'mod volume;\n#[cfg(target_os = "android")]\npub(crate) mod android_volume;\n')
firma = "    pub fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) {\n"
cambiar("native/src/shell/mod.rs", firma,
    firma + '        #[cfg(target_os = "android")]\n        android_volume::tick(self, gpu, renderer);\n')
firma = "        window_controls::draw(self, ui, scene, text, m.width);\n"
cambiar("native/src/shell/mod.rs", firma,
    firma + '        #[cfg(target_os = "android")]\n        android_volume::draw(self, ui, scene, text, m.width, m.safe_top);\n')
firma = "pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {\n"
cambiar("native/src/shell/mod.rs", firma,
    firma + '        #[cfg(target_os = "android")]\n        if android_volume::awake() {\n            return Some(Duration::from_millis(33));\n        }\n')

# el dibujo se copia de tu panel de Windows, para que se vea igual
def trozo(texto, desde, hasta):
    a = texto.index(desde)
    return texto[a:texto.index(hasta, a)]

osd = pathlib.Path("native/src/volume_osd.rs").read_text(encoding="utf-8")
popup = pathlib.Path("native/src/popup.rs").read_text(encoding="utf-8")
partes = {
    "//@MEDIDAS": trozo(osd, "// medidas del panel", "struct Info"),
    "//@PINCELES": trozo(osd, "struct Canvas<'a> {", "struct View<'a> {").replace("crate::popup::blur", "blur"),
    "//@DESENFOQUE": trozo(popup, "fn blur_line(", "// el píxel tal como"),
    "//@DIBUJO": trozo(osd, "        let mut c = Canvas { px: shot.pixels(), w, h };", "    SetBkMode(shot.dc, 1);").replace("px: shot.pixels()", "px: &mut *px"),
    "//@ESQUINAS": trozo(osd, "    let whole = (0.0, 0.0, w as f32", "\n}\n").replace("shot.pixels().iter_mut()", "px.iter_mut()"),
}
panel = PANEL
for marca, codigo in partes.items():
    panel = panel.replace(marca, codigo)
pathlib.Path("native/src/shell/android_volume.rs").write_text(panel, encoding="utf-8")
print("Ajustes de Android aplicados")

# ajustes: en Android no se muestra la categoría del overlay de letras
cambiar("native/src/shell/settings.rs", 'let me = id_at("sp-cat", idx);\n',
    'if cfg!(target_os = "android") && matches!(cat, Category::Overlay) {\n                continue;\n            }\n            let me = id_at("sp-cat", idx);\n')

# reproductor del sistema: Rust avisa a Java qué suena y Java devuelve los botones
ruta = pathlib.Path("native/src/shell/mod.rs")
marca = "#[cfg(windows)]\n        self.poll_media_keys();"
texto = ruta.read_text(encoding="utf-8")
assert marca in texto, "no encontre poll_media_keys"
ruta.write_text(texto.replace(marca, '#[cfg(target_os = "android")]\n        self.poll_android();\n        ' + marca), encoding="utf-8")

with open("native/src/shell/android_volume.rs", "a", encoding="utf-8") as f:
    f.write('''
static ORDENES: std::sync::Mutex<Vec<(i32, i64)>> = std::sync::Mutex::new(Vec::new());
static DESPERTAR: std::sync::Mutex<Option<crate::backend::Wake>> = std::sync::Mutex::new(None);
static ENVIADO: std::sync::Mutex<Option<(String, bool, i64, i64, std::time::Instant)>> = std::sync::Mutex::new(None);

#[no_mangle]
pub extern "system" fn Java_com_mochy_flotante_MochyActivity_orden(_env: *mut c_void, _class: *mut c_void, que: i32, ms: i64) {
    if let Ok(mut o) = ORDENES.lock() {
        o.push((que, ms));
    }
    if let Ok(w) = DESPERTAR.lock() {
        if let Some(wake) = w.as_ref() {
            wake();
        }
    }
}

fn enviar(title: &str, artist: &str, cover: &str, playing: bool, pos: i64, dur: i64) -> Option<()> {
    let vm = unsafe { jni::JavaVM::from_raw(VM.load(std::sync::atomic::Ordering::SeqCst).cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { jni::objects::JObject::from_raw(ACTIVITY.load(std::sync::atomic::Ordering::SeqCst).cast()) };
    let title = env.new_string(title).ok()?;
    let artist = env.new_string(artist).ok()?;
    let cover = env.new_string(cover).ok()?;
    let sent = env.call_method(&activity, "reproductor", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZJJ)V", &[
        jni::objects::JValue::Object(&title), jni::objects::JValue::Object(&artist), jni::objects::JValue::Object(&cover),
        jni::objects::JValue::Bool(playing as u8), jni::objects::JValue::Long(pos), jni::objects::JValue::Long(dur)]);
    if sent.is_err() {
        let _ = env.exception_clear();
    }
    let _ = env.delete_local_ref(title);
    let _ = env.delete_local_ref(artist);
    let _ = env.delete_local_ref(cover);
    Some(())
}

impl Shell {
    pub(super) fn poll_android(&mut self) {
        if let Ok(mut w) = DESPERTAR.lock() {
            if w.is_none() {
                *w = Some(self.wake.clone());
            }
        }
        let ordenes: Vec<(i32, i64)> = ORDENES.lock().map(|mut o| o.drain(..).collect()).unwrap_or_default();
        for (que, ms) in ordenes {
            match que {
                1 if !self.playing() => self.toggle_play(),
                2 if self.playing() => self.toggle_play(),
                3 => self.next(),
                4 => self.previous(),
                5 => self.seek(ms as f64 / 1000.0),
                _ => {}
            }
        }
        let Some((title, artist, cover)) = self.current.as_ref().map(|s| (s.title.clone(), s.artist_names(), s.thumbnail.clone())) else { return };
        let playing = self.playing();
        let pos = (self.position() * 1000.0) as i64;
        let dur = (self.duration() * 1000.0) as i64;
        let Ok(mut last) = ENVIADO.lock() else { return };
        // solo se avisa si algo cambió o la posición saltó
        let same = last.as_ref().is_some_and(|(t, p, d, at, when)| {
            let expected = at + if *p { when.elapsed().as_millis() as i64 } else { 0 };
            *t == title && *p == playing && *d == dur && (expected - pos).abs() < 2000
        });
        if !same && enviar(&title, &artist, &cover, playing, pos, dur).is_some() {
            *last = Some((title, playing, dur, pos, std::time::Instant::now()));
        }
    }
}
''')

cambiar("native/android/AndroidManifest.xml", "<application",
    '<uses-permission android:name="android.permission.POST_NOTIFICATIONS"/>\n    <application')

# el botón atrás de Android hace lo mismo que Esc
ruta = pathlib.Path("native/src/lib.rs")
texto = ruta.read_text(encoding="utf-8")
assert "Key::Named(NamedKey::Escape)" in texto, "no encontre la tecla Escape"
ruta.write_text(texto.replace("Key::Named(NamedKey::Escape)", "Key::Named(NamedKey::Escape | NamedKey::BrowserBack)"), encoding="utf-8")

# arrastre con el dedo: un movimiento horizontal sobre una barra la arrastra, el vertical sigue desplazando
cambiar("native/src/ui/mod.rs", "    active: Option<Id>,\n",
    "    active: Option<Id>,\n    arrastrables: std::cell::RefCell<Vec<Id>>,\n")
cambiar("native/src/ui/mod.rs", "active: None,\n", "active: None,\n            arrastrables: Default::default(),\n")
cambiar("native/src/ui/mod.rs", "        self.active == Some(id) && self.input.down\n",
    "        let mut lista = self.arrastrables.borrow_mut();\n        if !lista.contains(&id) {\n            lista.push(id);\n        }\n        self.active == Some(id) && self.input.down\n")
cambiar("native/src/ui/mod.rs", "    pub fn over_anything(&self) -> bool {",
    "    pub fn apretado(&self) -> bool {\n        self.input.down\n    }\n\n    pub fn sobre_arrastrable(&self, x: f32, y: f32) -> bool {\n        self.over_any_of(x, y, &self.arrastrables.borrow())\n    }\n\n    pub fn over_anything(&self) -> bool {")

cambiar("native/src/lib.rs", "                    finger.scrolling = true;\n                }\n                if finger.scrolling {",
    "                    let (ax, ay) = ((at.0 - finger.from.0).abs(), (at.1 - finger.from.1).abs());\n"
    "                    if (ax > ay && self.ui.sobre_arrastrable(finger.from.0, finger.from.1)) || (ay >= ax && self.ui.over_swipeable(finger.from.0, finger.from.1)) {\n"
    "                        finger.held = true;\n"
    "                        self.ui.input.moved(finger.from.0, finger.from.1);\n"
    "                        self.ui.input.button(true);\n"
    "                    } else {\n"
    "                        finger.scrolling = true;\n"
    "                    }\n"
    "                }\n"
    "                if self.ui.apretado() {\n"
    "                    self.ui.input.moved(at.0, at.1);\n"
    "                }\n"
    "                if finger.scrolling {")
cambiar("native/src/lib.rs", "                self.lift_pointer = true;\n                if finger.scrolling {",
    "                self.lift_pointer = true;\n                if self.ui.apretado() {\n                    self.ui.input.moved(at.0, at.1);\n                    self.ui.input.button(false);\n                }\n                if finger.scrolling {")
cambiar("native/src/lib.rs", "            TouchPhase::Cancelled => {\n                self.finger = None;",
    "            TouchPhase::Cancelled => {\n                if self.ui.apretado() {\n                    self.ui.input.button(false);\n                }\n                self.finger = None;")

# con el dedo no se traba la dirección: se puede pasar de horizontal a vertical
cambiar("native/src/ui/mod.rs", "if dx == 0.0 && dy == 0.0 {", "if self.input.touching || (dx == 0.0 && dy == 0.0) {")

# ajustes: la ventana nunca es más alta que la pantalla
cambiar("native/src/shell/settings.rs", "let card_h = (h - 56.0).min(720.0).max(460.0);",
    'let card_h = if cfg!(target_os = "android") { (h - 16.0).min(720.0) } else { (h - 56.0).min(720.0).max(460.0) };')

# el panel de volumen se desvanece al irse (los colores están premultiplicados)
cambiar("native/src/shell/android_volume.rs",
    "let (ow, oh) = (ow as u32, oh as u32);",
    "let quedan = gone.map_or(1.0, |t| (1.0 - t).clamp(0.0, 1.0));\n    let rgba: Vec<u8> = rgba.into_iter().map(|c| (c as f32 * quedan) as u8).collect();\n    let (ow, oh) = (ow as u32, oh as u32);")
