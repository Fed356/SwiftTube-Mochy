# Desenfoque de pantalla (sin animacion) mientras se ve el panel de volumen, y sus ajustes.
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
    let (title, artist, url) = shell.current''')

# se dibuja antes que el panel, para que el panel quede encima
cambiar(PANEL, "pub(super) fn draw(_shell: &mut Shell,", "pub(super) fn draw(shell: &mut Shell,")
cambiar(PANEL, "        if let Some((image, _, _)) = panel.image {\n            scene.image(",
    '''        if settings_prefs::volume_screen_blur_enabled(&shell.settings) {
            // al cerrarse el panel, el desenfoque se desvanece con él
            let mut fondo = Backdrop::blur(Rect::new(0.0, 0.0, scene.width(), scene.height()), 24.0);
            fondo.opacity = panel.leaving.map_or(1.0, |start| (1.0 - start.elapsed().as_secs_f32() / Kind::Quake.secs()).clamp(0.0, 1.0));
            scene.backdrop(fondo);
        }
        if let Some((image, _, _)) = panel.image {
            scene.image(''')

with open(PANEL, "a", encoding="utf-8") as f:
    f.write('''
use crate::gfx::Backdrop;

static PANEL_BLUR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
''')

print("Desenfoque aplicado")
