// SwiftTube: para lo que vive solo en el escritorio (mascota, overlay y letra). Con varios monitores, pulsar el
// escritorio de uno pone "el escritorio" al frente aunque en los otros siga habiendo programas, así que no basta con
// mirar quién tiene el foco: hay que ver si algo está tapando nuestro sitio.
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
extern "system" {
    fn GetTopWindow(parent: *mut c_void) -> *mut c_void;
    fn GetWindow(hwnd: *mut c_void, command: u32) -> *mut c_void;
    fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
    fn GetWindowLongW(hwnd: *mut c_void, index: i32) -> i32;
    fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    fn IsIconic(hwnd: *mut c_void) -> i32;
    fn GetClassNameW(hwnd: *mut c_void, name: *mut u16, max: i32) -> i32;
    fn FindWindowExW(parent: *mut c_void, after: *mut c_void, class: *const u16, name: *const u16) -> *mut c_void;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmGetWindowAttribute(hwnd: *mut c_void, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

// las ventanas que existen pero windows no enseña: apps suspendidas u otro escritorio virtual
unsafe fn cloaked(hwnd: *mut c_void) -> bool {
    let mut value = 0u32;
    DwmGetWindowAttribute(hwnd, 14, (&mut value as *mut u32).cast(), 4) == 0 && value != 0
}

unsafe fn class_of(hwnd: *mut c_void) -> String {
    let mut name = [0u16; 64];
    let length = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&name[..length.min(name.len())])
}

// hay un programa encima del escritorio tapando (aunque sea en parte) a `mine`. `desktop` es la ventana del
// escritorio que está al frente. Se recorren las ventanas de arriba hacia abajo hasta llegar a él: al "mostrar
// escritorio" (Win + D) sube por encima de los programas y entonces ninguno cuenta
pub(crate) unsafe fn covered(mine: *mut c_void, desktop: *mut c_void) -> bool {
    let mut own = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    if GetWindowRect(mine, &mut own) == 0 {
        return false;
    }
    let icons: Vec<u16> = "SHELLDLL_DefView\0".encode_utf16().collect();
    let mut window = GetTopWindow(std::ptr::null_mut());
    // el tope solo evita dar vueltas si la lista cambia mientras se recorre
    for _ in 0..4000 {
        if window.is_null() || window == desktop {
            break;
        }
        if IsWindowVisible(window) != 0 && IsIconic(window) == 0 {
            let class = class_of(window);
            if (class == "Progman" || class == "WorkerW") && !FindWindowExW(window, std::ptr::null_mut(), icons.as_ptr(), std::ptr::null()).is_null() {
                break;
            }
            // no cuentan las barras de tareas ni las ventanitas de herramientas o que dejan pasar el clic (como las nuestras)
            let style = GetWindowLongW(window, -20) as u32;
            if style & (0x0000_0080 | 0x0000_0020) == 0 && class != "Shell_TrayWnd" && class != "Shell_SecondaryTrayWnd" && class != "WorkerW" && class != "Progman" && !cloaked(window) {
                let mut other = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                if GetWindowRect(window, &mut other) != 0 && other.left < own.right && other.right > own.left && other.top < own.bottom && other.bottom > own.top {
                    return true;
                }
            }
        }
        window = GetWindow(window, 2);
    }
    false
}
