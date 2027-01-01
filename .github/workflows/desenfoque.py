# Desenfoque de pantalla al abrir el panel de volumen (con la animacion 4, temblor y polvo) y sus ajustes.
# Se ejecuta DESPUES de volumen.py y panel.py.
import pathlib

def cambiar(ruta, viejo, nuevo):
    p = pathlib.Path(ruta)
    s = p.read_text(encoding="utf-8")
    assert s.count(viejo) == 1, f"desenfoque.py: {ruta}: no encontre una sola vez: {viejo!r}"
    p.write_text(s.replace(viejo, nuevo), encoding="utf-8")

# ---------- los ajustes ----------
PREFS = "native/src/shell/settings_prefs.rs"
marca = "// el overlay de letras en el escritorio\npub(crate) fn overlay_enabled"
cambiar(PREFS, marca, '''// el desenfoque de toda la pantalla mientras se ve el panel de volumen
pub(crate) fn volume_screen_blur_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "volumeScreenBlur"], true)
}

// cuanto se desenfoca la caratula del fondo del panel
pub(crate) fn volume_panel_blur(s: &AppSettings) -> f32 {
    pref_f32(s, &["behavior", "volumePanelBlur"], 18.0).clamp(0.0, 40.0)
}

''' + marca)

SET = "native/src/shell/settings.rs"
marca = "    let group = card_group().child(r_data)"
cambiar(SET, marca, '''    let screen_blur = crate::shell::settings_prefs::volume_screen_blur_enabled(&shell.settings);
    let (r_screen, f_screen) = toggle_row(ui, id("bh-screenblur"), Some("winMax"), "Desenfocar la pantalla con el panel", screen_blur);
    if f_screen {
        set_pref(&mut shell.settings, &["behavior", "volumeScreenBlur"], json!(!screen_blur));
        *dirty = true;
    }
    let amount = crate::shell::settings_prefs::volume_panel_blur(&shell.settings);
    let (r_amount, amount_changed) = slider_row(ui, id("bh-panelblur"), "Desenfoque del panel", format!("{}", amount.round() as i32), amount, 0.0, 40.0, 1.0);
    if let Some(v) = amount_changed {
        set_pref(&mut shell.settings, &["behavior", "volumePanelBlur"], json!(v));
        *dirty = true;
    }
    let volume_group = if cfg!(target_os = "android") {
        card_group().child(r_volume).child(row_divider()).child(r_screen).child(row_divider()).child(r_amount)
    } else {
        card_group().child(r_volume)
    };

''' + marca)
cambiar(SET, '''        .child_if(cfg!(windows), || section_title("Volumen"))
        .child_if(cfg!(windows), || card_group().child(r_volume))
''', '''        .child_if(cfg!(any(windows, target_os = "android")), || section_title("Volumen"))
        .child_if(cfg!(any(windows, target_os = "android")), || volume_group)
''')
cambiar(SET, 'let volume_note = ("Con SwiftTube abierto, las teclas de volumen muestran el panel con ola en vez del de Windows", TEXT_SECONDARY);',
    'let volume_note = (if cfg!(target_os = "android") { "Con SwiftTube abierto, las teclas de volumen muestran el panel con ola en vez del de Android" } else { "Con SwiftTube abierto, las teclas de volumen muestran el panel con ola en vez del de Windows" }, TEXT_SECONDARY);')

# ---------- el panel ----------
PANEL = "native/src/shell/android_volume.rs"

# desenfoque del propio panel, segun la barra de Ajustes
cambiar(PANEL, "blur(&mut soft, w as usize, h as usize, (18.0 * s).round().max(1.0) as usize);",
    '''let radio = f32::from_bits(PANEL_BLUR.load(Ordering::Relaxed)) * s;
            if radio >= 0.5 {
                blur(&mut soft, w as usize, h as usize, radio.round().max(1.0) as usize);
            }''')
cambiar(PANEL, "    let (title, artist, url) = shell.current",
    '''    let amount = settings_prefs::volume_panel_blur(&shell.settings).to_bits();
    if PANEL_BLUR.swap(amount, Ordering::Relaxed) != amount {
        panel.back = background(None, w, h, s);
        panel.tint = None;
        panel.used = String::from("-");
    }
    VEIL.with(|veil| {
        if veil.borrow().is_none() {
            *veil.borrow_mut() = renderer.shader(gpu, VEIL_SRC).ok();
        }
    });
    let (title, artist, url) = shell.current''')

# el desenfoque de pantalla sigue el mismo tiempo que la animacion del panel
cambiar(PANEL, "    dragging: bool,\n    ready: bool,\n", "    dragging: bool,\n    ready: bool,\n    veil: f32,\n")
cambiar(PANEL, "dragging: false,\n                    ready: false,\n", "dragging: false,\n                    ready: false,\n                    veil: 1.0,\n")
cambiar(PANEL, "    let level = volume();\n    let view",
    "    panel.veil = gone.or(coming).unwrap_or(0.0).clamp(0.0, 1.0);\n    let level = volume();\n    let view")

# se dibuja antes que el panel, para que el panel quede encima
cambiar(PANEL, "pub(super) fn draw(_shell: &mut Shell,", "pub(super) fn draw(shell: &mut Shell,")
cambiar(PANEL, "        if let Some((image, _, _)) = panel.image {\n            scene.image(",
    '''        if settings_prefs::volume_screen_blur_enabled(&shell.settings) {
            let (sw, sh, unit) = (scene.width(), scene.height(), scene.scale());
            let glass = Backdrop::blur(Rect::new(0.0, 0.0, sw, sh), 24.0);
            let glass = match VEIL.with(|veil| veil.borrow().as_ref().map(|v| v.effect())) {
                Some(effect) => glass.shader(effect.float2("size", sw * unit, sh * unit).float("t", panel.veil).float("unit", unit)),
                None => glass.opacity(1.0 - panel.veil),
            };
            scene.backdrop(glass);
        }
        if let Some((image, _, _)) = panel.image {
            scene.image(''')

with open(PANEL, "a", encoding="utf-8") as f:
    f.write('''
use crate::gfx::{Backdrop, RuntimeShader};

static PANEL_BLUR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
thread_local! {
    static VEIL: std::cell::RefCell<Option<std::rc::Rc<RuntimeShader>>> = std::cell::RefCell::new(None);
}

// la animacion 4 (temblor y polvo) sobre la pantalla desenfocada: t = 0 entera, t = 1 desaparecida
const VEIL_SRC: &str = r#"
uniform shader content;
uniform float2 size;
uniform float t;
uniform float unit;

float noise(float2 id, float salt) {
    return fract(sin(dot(id, float2(12.9898, 78.233)) + salt * 4.1) * 43758.5453);
}

half4 main(float2 p) {
    if (t <= 0.0) {
        return content.eval(p);
    }
    if (t < 0.4) {
        float grow = t / 0.4;
        float shake = sin(grow * 43.9823) * (6.0 + 30.0 * grow) * sqrt(grow) * unit * 0.5;
        float2 moved = float2(p.x, p.y - shake);
        if (moved.y < 0.0 || moved.y > size.y) {
            return half4(0.0);
        }
        return content.eval(moved);
    }
    float time = (t - 0.4) / 0.6;
    float rest = 1.0 - time;
    float burst = 1.0 - rest * rest * rest * rest;
    float2 center = size * 0.5;
    float2 q = center + (p - center) / (1.0 + 0.18 * burst) - float2(55.0, -40.0) * unit * time * time;
    float cell = 9.0 * unit;
    float2 id = floor(q / cell);
    float life = min(time / (0.55 + 0.45 * noise(id, 5.0)), 1.0);
    float2 d = abs(fract(q / cell) - 0.5) * 2.0;
    if (life >= 1.0 || max(d.x, d.y) > 1.0 - 0.7 * life) {
        return half4(0.0);
    }
    float spark = max(1.0 - life * 5.0, 0.0) * 0.25;
    float ash = smoothstep(0.2, 0.8, life) * 0.8;
    float alpha = 1.0 - life * life;
    half4 seen = content.eval(q);
    float3 color = mix(float3(seen.r, seen.g, seen.b), float3(0.59, 0.46, 0.36), ash);
    color = mix(color, float3(1.0), spark);
    return half4(color * alpha, alpha);
}
"#;
''')

print("Desenfoque aplicado")
