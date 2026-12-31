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
    'features = ["android-native-activity"] }\njni = "0.21"')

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
cambiar("native/src/shell/mod.rs", "mod volume;\n",
    'mod volume;\n#[cfg(target_os = "android")]\npub(crate) mod android_volume;\n')
cambiar("native/src/shell/mod.rs",
    "        window_controls::draw(self, ui, scene, text, m.width);\n",
    '''        window_controls::draw(self, ui, scene, text, m.width);
        #[cfg(target_os = "android")]
        android_volume::draw(self, ui, scene, text, m.width, m.safe_top);
''')
cambiar("native/src/shell/mod.rs",
    "pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {\n",
    '''pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {
        #[cfg(target_os = "android")]
        if android_volume::awake() {
            return Some(Duration::from_millis(33));
        }
''')

pathlib.Path("native/src/shell/android_volume.rs").write_text('''// panel de volumen en Android: cambia el volumen multimedia del telefono y lo muestra unos segundos
use super::{settings_prefs, Shell};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font};
use crate::ui::{col, div, row, text, Ui};
use jni::objects::{JObject, JValue};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const STAY: f32 = 3.0;
const STREAM_MUSIC: i32 = 3;

static VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ACTIVITY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static SHOWN: Mutex<Option<(Instant, f32)>> = Mutex::new(None);

pub(crate) fn init(vm: *mut c_void, activity: *mut c_void) {
    VM.store(vm, Ordering::SeqCst);
    ACTIVITY.store(activity, Ordering::SeqCst);
}

// mueve el volumen un paso y devuelve el nivel de 0 a 1
fn adjust(step: i32, flags: i32) -> Option<f32> {
    let vm = unsafe { jni::JavaVM::from_raw(VM.load(Ordering::SeqCst).cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(ACTIVITY.load(Ordering::SeqCst).cast()) };
    let name = env.new_string("audio").ok()?;
    let audio = env
        .call_method(&activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])
        .ok()?
        .l()
        .ok()?;
    env.call_method(&audio, "adjustStreamVolume", "(III)V", &[JValue::Int(STREAM_MUSIC), JValue::Int(step), JValue::Int(flags)]).ok()?;
    let now = env.call_method(&audio, "getStreamVolume", "(I)I", &[JValue::Int(STREAM_MUSIC)]).ok()?.i().ok()?;
    let max = env.call_method(&audio, "getStreamMaxVolume", "(I)I", &[JValue::Int(STREAM_MUSIC)]).ok()?.i().ok()?;
    let _ = env.delete_local_ref(audio);
    let _ = env.delete_local_ref(name);
    Some(now as f32 / max.max(1) as f32)
}

impl Shell {
    pub(crate) fn volume_key(&mut self, step: i32) {
        // con el panel apagado en Ajustes se ve el de Android
        let own = settings_prefs::volume_panel_enabled(&self.settings);
        let level = adjust(step, if own { 0 } else { 1 });
        if let Ok(mut shown) = SHOWN.lock() {
            *shown = level.filter(|_| own).map(|l| (Instant::now(), l));
        }
    }
}

fn age() -> Option<(f32, f32)> {
    let shown = SHOWN.lock().ok()?;
    shown.map(|(at, level)| (at.elapsed().as_secs_f32(), level))
}

pub(super) fn awake() -> bool {
    age().is_some_and(|(age, _)| age < STAY + 0.2)
}

fn short(s: &str) -> String {
    if s.chars().count() > 36 {
        s.chars().take(35).chain(['…']).collect()
    } else {
        s.to_string()
    }
}

pub(super) fn draw(shell: &Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, width: f32, top: f32) {
    let Some((_, level)) = age().filter(|(age, _)| *age < STAY) else { return };
    let (title, artist) = match shell.current.as_ref() {
        Some(song) => (short(&song.title), short(&song.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "))),
        None => ("Volumen".to_string(), String::new()),
    };
    let panel = col()
        .w(360.0)
        .pad(14.0, 18.0, 16.0, 18.0)
        .gap(6.0)
        .radius(22.0)
        .bg(Color::hex(0x17172b))
        .shadow(8.0, 22.0, Color::BLACK.with_alpha(0.4))
        .child(text(title, bold(14.0, Color::WHITE)))
        .child(text(artist, font(12.0, Color::WHITE.with_alpha(0.65))))
        .child(
            div()
                .w_full()
                .h(12.0)
                .radius(6.0)
                .clip()
                .bg(Color::WHITE.with_alpha(0.18))
                .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(level).bg(Color::WHITE.with_alpha(0.9))),
        )
        .child(text(format!("{}%", (level * 100.0).round() as i32), bold(12.5, Color::WHITE.with_alpha(0.75))));
    ui.render(scene, text_system, row().child(panel), Rect::new((width - 360.0) * 0.5, top + 16.0, 360.0, 130.0));
}
''', encoding="utf-8")
print("Ajustes de Android aplicados")
