# Compatibilidad con Android 5 (API 21). Se ejecuta DESPUÉS de los demás parches y antes de compilar.
import pathlib

def leer(r): return pathlib.Path(r).read_text(encoding="utf-8")
def guardar(r, t): pathlib.Path(r).write_text(t, encoding="utf-8")
def cambiar(r, viejo, nuevo, veces=1):
    t = leer(r)
    assert t.count(viejo) == veces, f"{r}: esperaba {veces} de {viejo!r}, hay {t.count(viejo)}"
    guardar(r, t.replace(viejo, nuevo))

# 1. manifiesto: Android 5, sin exigir Vulkan (basta OpenGL ES 3.0)
M = "native/android/AndroidManifest.xml"
cambiar(M, 'android:minSdkVersion="26"', 'android:minSdkVersion="21"')
cambiar(M, '<uses-feature android:name="android.hardware.vulkan.version" android:version="0x400003" android:required="true" />',
           '<uses-feature android:glEsVersion="0x00030000" android:required="true" />')

# 2. gráficos: OpenGL ES cuando no hay Vulkan
C = "native/Cargo.toml"
cambiar(C, '"metal", "vulkan", "dx12"]', '"metal", "vulkan", "dx12", "gles"]')
G = "native/src/gfx/mod.rs"
t = leer(G)
i = t.index("fn gpu_attempts(")
j = t.index("fn instance_for(")
cuerpo = t[i:j].replace("wgpu::Backends::PRIMARY", "BASE")
guardar(G, t[:i] + '''const BASE: wgpu::Backends = if cfg!(target_os = "android") {
    wgpu::Backends::PRIMARY.union(wgpu::Backends::GL)
} else {
    wgpu::Backends::PRIMARY
};

''' + cuerpo + t[j:])
cambiar(G, "required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),",
'''required_limits: if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::downlevel_defaults()
        }
        .using_resolution(adapter.limits()),''')

# 3. sonido: Oboe usa AAudio si existe y OpenSL ES en Android viejo
cambiar(C, 'cpal = "0.18"\n', '')
cambiar(C, "# on a phone the window is android's NativeActivity",
           "[target.'cfg(not(target_os = \"android\"))'.dependencies]\ncpal = \"0.18\"\n\n# on a phone the window is android's NativeActivity")
cambiar(C, '\njni = "0.21"', '\noboe = "0.6"\njni = "0.21"')
cambiar("native/src/audio/mod.rs", "mod output;", '#[cfg_attr(target_os = "android", path = "output_android.rs")]\nmod output;')
o = leer("native/src/audio/output.rs")
cuerpo = o[o.index("    let mut level = 0.0f32;"):o.index("    // a device unplugged or switched off")]
cuerpo = cuerpo.replace("|out: &mut [f32], _: &cpal::OutputCallbackInfo|", "|out: &mut [f32]|")
guardar("native/src/audio/output_android.rs", '''// salida de sonido en Android con Oboe (AAudio o OpenSL ES según el teléfono)
use super::Shared;
use oboe::{AudioOutputCallback, AudioOutputStreamSafe, AudioStream, AudioStreamAsync, AudioStreamBuilder,
    DataCallbackResult, PerformanceMode, SampleRateConversionQuality, Stereo};
use rtrb::Consumer;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const FADE_FRAMES: f32 = 480.0;
const RATE: u32 = 48_000;

struct Speaker {
    fill: Box<dyn FnMut(&mut [f32]) + Send>,
    shared: Arc<Shared>,
}

impl AudioOutputCallback for Speaker {
    type FrameType = (f32, Stereo);

    fn on_audio_ready(&mut self, _: &mut dyn AudioOutputStreamSafe, data: &mut [(f32, f32)]) -> DataCallbackResult {
        // estéreo intercalado: dos f32 por cuadro
        let out = unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr() as *mut f32, data.len() * 2) };
        (self.fill)(out);
        DataCallbackResult::Continue
    }

    fn on_error_after_close(&mut self, _: &mut dyn AudioOutputStreamSafe, _: oboe::Error) {
        self.shared.lost.store(true, Ordering::Release);
    }
}

pub(crate) struct Stream(AudioStreamAsync<oboe::Output, Speaker>);
unsafe impl Send for Stream {}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.0.stop();
        let _ = self.0.close();
    }
}

pub(crate) struct Output {
    pub _stream: Stream,
    pub rate: u32,
    pub channels: usize,
    pub device: Option<String>,
    pub device_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputChoice {
    pub id: String,
    pub name: String,
}

pub(crate) fn default_device() -> Option<String> {
    Some("android".into())
}

pub fn devices() -> Vec<OutputChoice> {
    vec![OutputChoice { id: "android".into(), name: "Android".into() }]
}

pub(crate) fn has_device(id: &str) -> bool {
    id == "android"
}

pub(crate) fn open(shared: Arc<Shared>, _preferred: Option<&str>, make_ring: impl FnOnce(u32, usize) -> Consumer<f32>) -> Result<Output, String> {
    let rate = RATE;
    let channels = 2usize;
    let mut ring = make_ring(rate, channels);
''' + cuerpo + '''    let speaker = Speaker { fill: Box::new(callback), shared: shared.clone() };
    let stream = AudioStreamBuilder::default()
        .set_format::<f32>()
        .set_stereo()
        .set_sample_rate(RATE as i32)
        .set_sample_rate_conversion_quality(SampleRateConversionQuality::Medium)
        .set_format_conversion_allowed(true)
        .set_channel_conversion_allowed(true)
        .set_performance_mode(PerformanceMode::None)
        .set_callback(speaker)
        .open_stream()
        .map_err(|_| "No se pudo abrir la salida de sonido.".to_string())?;
    let mut stream = Stream(stream);
    stream.0.request_start().map_err(|_| "No se pudo iniciar la salida de sonido.".to_string())?;
    Ok(Output { _stream: stream, rate, channels, device: default_device(), device_name: Some("Android".into()) })
}
''')

# 4. getifaddrs no existe antes de Android 7: se busca en tiempo de ejecución
guardar("native/src/android_viejo.rs", '''use std::ffi::{c_char, c_int, c_void};

extern "C" {
    fn dlopen(file: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

unsafe fn de_libc(name: &[u8]) -> *mut c_void {
    let libc = dlopen(b"libc.so\\0".as_ptr().cast(), 2);
    if libc.is_null() {
        return std::ptr::null_mut();
    }
    dlsym(libc, name.as_ptr().cast())
}

#[no_mangle]
pub unsafe extern "C" fn getifaddrs(out: *mut *mut c_void) -> c_int {
    let f = de_libc(b"getifaddrs\\0");
    if f.is_null() {
        return -1;
    }
    let f: unsafe extern "C" fn(*mut *mut c_void) -> c_int = std::mem::transmute(f);
    f(out)
}

#[no_mangle]
pub unsafe extern "C" fn freeifaddrs(list: *mut c_void) {
    let f = de_libc(b"freeifaddrs\\0");
    if !f.is_null() {
        let f: unsafe extern "C" fn(*mut c_void) = std::mem::transmute(f);
        f(list)
    }
}
''')
L = "native/src/lib.rs"
t = leer(L)
k = t.index("\nmod ") + 1
guardar(L, t[:k] + '#[cfg(target_os = "android")]\nmod android_viejo;\n' + t[k:])

# 5. Java: evitar funciones que no existen en Android 5 a 7
J = "native/android/MochyActivity.java"
cambiar(J, 'getSystemService(NotificationManager.class).cancel(2);', '((NotificationManager) getSystemService("notification")).cancel(2);')
cambiar(J, 'NotificationManager n = getSystemService(NotificationManager.class);', 'NotificationManager n = (NotificationManager) getSystemService("notification");')
cambiar(J, 'n.createNotificationChannel(', 'if (Build.VERSION.SDK_INT >= 26) n.createNotificationChannel(')
cambiar(J, 'n.notify(2, new Notification.Builder(this, "reproductor")',
           'Notification.Builder nb = Build.VERSION.SDK_INT >= 26 ? new Notification.Builder(this, "reproductor") : new Notification.Builder(this);\n        n.notify(2, nb')
cambiar(J, '!getSystemService(ActivityManager.class)', '!((ActivityManager) getSystemService("activity"))')
cambiar(J, 'getSystemService(WindowManager.class)', '((WindowManager) getSystemService("window"))', 2)
cambiar(J, 'if (!pref.getBoolean("pedido", false)', 'if (Build.VERSION.SDK_INT >= 22 && !pref.getBoolean("pedido", false)')
cambiar(J, 'int tecla = e.getKeyCode();', 'if (Build.VERSION.SDK_INT < 22) return false;\n            int tecla = e.getKeyCode();')

# 6. compilar para 64 y 32 bits
S = "scripts/build-android.sh"
cambiar(S, "API=26", "API=21")
cambiar(S, "--min-api 26", "--min-api 21")
t = leer(S)
i = t.index("# the ndk's clang links")
j = t.index("# same keys as the desktop builds")
t = t[:i] + '''export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLS/aarch64-linux-android$API-clang"
export CC_aarch64_linux_android="$TOOLS/aarch64-linux-android$API-clang"
export CXX_aarch64_linux_android="$TOOLS/aarch64-linux-android$API-clang++"
export AR_aarch64_linux_android="$TOOLS/llvm-ar"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$TOOLS/armv7a-linux-androideabi$API-clang"
export CC_armv7_linux_androideabi="$TOOLS/armv7a-linux-androideabi$API-clang"
export CXX_armv7_linux_androideabi="$TOOLS/armv7a-linux-androideabi$API-clang++"
export AR_armv7_linux_androideabi="$TOOLS/llvm-ar"
# Oboe es C++
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-lc++_static -C link-arg=-lc++abi"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_RUSTFLAGS="-C link-arg=-lc++_static -C link-arg=-lc++abi"

''' + t[j:]
i = t.index('echo "Building the library')
j = t.index("STAGE=\"$(mktemp -d)\"")
t = t[:i] + '''for T in aarch64-linux-android armv7-linux-androideabi; do
  (cd native && cargo rustc --lib --crate-type cdylib --target "$T" ${PROFILE_FLAG[@]+"${PROFILE_FLAG[@]}"})
done

''' + t[j:]
i = t.index('"$TOOLS/llvm-strip"')
j = t.index('echo "Packaging the apk')
t = t[:i] + '''for PAR in aarch64-linux-android:arm64-v8a armv7-linux-androideabi:armeabi-v7a; do
  mkdir -p "$STAGE/lib/${PAR#*:}"
  "$TOOLS/llvm-strip" --strip-unneeded -o "$STAGE/lib/${PAR#*:}/libmochy_native.so" "native/target/${PAR%:*}/$PROFILE_DIR/libmochy_native.so"
done

''' + t[j:]
t = t.replace('zip -q base.apk lib/arm64-v8a/libmochy_native.so)', 'zip -qr base.apk lib)').replace("-arm64.apk", "-universal.apk")
guardar(S, t)
print("Parche de Android 5 aplicado")
