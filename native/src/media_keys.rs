// las teclas multimedia en windows (Fn + F5..F8), también con la ventana minimizada u oculta
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};

// por aquí entran también los botones de la notificación
type Push = (Sender<MediaKey>, Arc<dyn Fn() + Send + Sync>);
static PUSH: OnceLock<Push> = OnceLock::new();

pub fn push(key: MediaKey) {
    if let Some((tx, wake)) = PUSH.get() {
        if tx.send(key).is_ok() {
            wake();
        }
    }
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
    fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, vk: u32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
}

const MOD_NOREPEAT: u32 = 0x4000;
const WM_HOTKEY: u32 = 0x0312;

#[derive(Clone, Copy)]
pub enum MediaKey {
    Previous,
    Next,
    PlayPause,
    Stop,
    // los botones de la notificación
    NoticePrevious,
    NoticePlayPause,
    NoticeNext,
    // la barra de la ventanita: a qué parte de la canción saltar, de 0 a 1
    NoticeSeek(f64),
    // lo elegido en el menú del overlay de letras, para guardarlo en los ajustes
    OverlayLock(bool),
    OverlayClose,
    // lo mismo para la letra en el escritorio
    DeskLock(bool),
    DeskClose,
}

// el código virtual de windows de cada tecla
const KEYS: [(u32, MediaKey); 4] = [
    (0xB1, MediaKey::Previous),
    (0xB0, MediaKey::Next),
    (0xB3, MediaKey::PlayPause),
    (0xB2, MediaKey::Stop),
];

pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Receiver<MediaKey> {
    let (tx, rx) = channel();
    let _ = PUSH.set((tx.clone(), wake.clone()));
    std::thread::spawn(move || {
        // los atajos pertenecen al hilo que los registra, por eso se registran y se leen aquí
        for (id, (vk, _)) in KEYS.iter().enumerate() {
            if unsafe { RegisterHotKey(std::ptr::null_mut(), id as i32, MOD_NOREPEAT, *vk) } == 0 {
                eprintln!("otra aplicación ya usa la tecla multimedia {vk:#X}");
            }
        }
        let mut msg: Msg = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            if msg.message != WM_HOTKEY {
                continue;
            }
            if let Some((_, key)) = KEYS.get(msg.wparam) {
                if tx.send(*key).is_err() {
                    break;
                }
                wake();
            }
        }
    });
    rx
}
