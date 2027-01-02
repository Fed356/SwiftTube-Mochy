# Botón de bloqueo del reproductor (Android). Se ejecuta DESPUÉS de los demás parches y antes de compilar.
import pathlib, re

def leer(r): return pathlib.Path(r).read_text(encoding="utf-8")
def guardar(r, t): pathlib.Path(r).write_text(t, encoding="utf-8")
def cambiar(r, viejo, nuevo, veces=1):
    t = leer(r)
    assert t.count(viejo) == veces, f"{r}: esperaba {veces} de {viejo!r}, hay {t.count(viejo)}"
    guardar(r, t.replace(viejo, nuevo))

# icono de candado abierto, a partir del cerrado
guardar("native/assets/icons/unlock.svg",
    '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">'
    '<rect x="5" y="10.5" width="14" height="10" rx="2.6"/><path d="M8.2 10.5V7.8a3.8 3.8 0 0 1 7.4-1.2"/></svg>\n')
I = "native/src/ui/icons.rs"
cambiar(I, '"lock", "link",', '"lock", "unlock", "link",')

# estado del bloqueo y zona del botón (medidas en puntos de pantalla)
guardar("native/src/candado.rs", '''use std::sync::atomic::{AtomicBool, Ordering};

static BLOQUEADO: AtomicBool = AtomicBool::new(false);
static CAMBIO: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
// lo mismo que dura Temblor en las notificaciones
pub(crate) const TEMBLOR: f32 = 2.1;

// avance de 0 a 1 de la animación desde el último cambio
pub(crate) fn avance() -> Option<f32> {
    let desde = (*CAMBIO.lock().ok()?)?;
    let t = desde.elapsed().as_secs_f32() / TEMBLOR;
    (t < 1.0).then_some(t)
}
pub(crate) const LADO: f32 = 36.0;

static AVISO: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
const AVISO_SECS: f32 = 2.5;

// se tocó la pantalla estando bloqueada
pub(crate) fn avisar() {
    if let Ok(mut a) = AVISO.lock() {
        *a = Some(std::time::Instant::now());
    }
}

// cuánto se ve el aviso, de 0 a 1, mientras dura
pub(crate) fn aviso() -> Option<f32> {
    let t = (*AVISO.lock().ok()?)?.elapsed().as_secs_f32();
    (t < AVISO_SECS).then(|| (t / 0.15).min((AVISO_SECS - t) / 0.4).clamp(0.0, 1.0))
}

pub(crate) fn bloqueado() -> bool {
    BLOQUEADO.load(Ordering::Relaxed)
}

pub(crate) fn poner(si: bool) {
    BLOQUEADO.store(si, Ordering::Relaxed);
    if let Ok(mut a) = AVISO.lock() {
        *a = None;
    }
    if let Ok(mut c) = CAMBIO.lock() {
        *c = Some(std::time::Instant::now());
    }
    #[cfg(target_os = "android")]
    crate::shell::android_volume::bloqueo(si);
}

// esquina del botón para una pantalla de alto h
pub(crate) fn esquina(h: f32) -> (f32, f32) {
    (13.0, h - 67.0)
}

pub(crate) fn dentro(x: f32, y: f32, h: f32) -> bool {
    let (bx, by) = esquina(h);
    x >= bx - 6.0 && x <= bx + LADO + 6.0 && y >= by - 6.0 && y <= by + LADO + 6.0
}
''')
L = "native/src/lib.rs"
cambiar(L, "\nmod audio;\n", "\nmod audio;\nmod candado;\n")

# la parte de Android: brillo y pantalla encendida
V = "native/src/shell/android_volume.rs"
guardar(V, leer(V) + '''
pub(crate) fn bloqueo(si: bool) {
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(VM.load(Ordering::SeqCst).cast()) }) else { return };
    let Ok(mut env) = vm.attach_current_thread() else { return };
    let activity = unsafe { JObject::from_raw(ACTIVITY.load(Ordering::SeqCst).cast()) };
    if env.call_method(&activity, "bloqueo", "(Z)V", &[JValue::Bool(si as u8)]).is_err() {
        let _ = env.exception_clear();
    }
}
''')
J = "native/android/MochyActivity.java"
cambiar(J, "    @Override protected void onCreate(Bundle b) {",
'''    public void bloqueo(final boolean si) {
        runOnUiThread(() -> {
            android.view.WindowManager.LayoutParams p = getWindow().getAttributes();
            p.screenBrightness = si ? 0.05f : -1f;
            getWindow().setAttributes(p);
            if (si) getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    @Override protected void onCreate(Bundle b) {''')

# toques: bloqueado solo responde el candado; tocar otra cosa muestra el aviso
cambiar(L, "        let now = Instant::now();\n        match touch.phase {\n            TouchPhase::Started if self.finger.is_none() => {",
'''        let now = Instant::now();
        if candado::bloqueado() {
            let h = self.config.height as f32 / scale as f32;
            let on_lock = candado::dentro(at.0, at.1, h);
            match touch.phase {
                TouchPhase::Started if self.finger.is_none() && on_lock => {
                    self.finger = Some(Finger { id: touch.id, from: at, last: at, down_at: now, moved_at: now, velocity: (0.0, 0.0), scrolling: false, held: true });
                }
                TouchPhase::Started if !on_lock => candado::avisar(),
                TouchPhase::Ended if self.finger.is_some_and(|f| f.id == touch.id) => {
                    self.finger = None;
                    if on_lock {
                        candado::poner(false);
                    }
                }
                TouchPhase::Cancelled => self.finger = None,
                _ => {}
            }
            self.dirty = true;
            self.queue_redraw();
            return;
        }
        match touch.phase {
            TouchPhase::Started if self.finger.is_none() => {''')
cambiar(L, "            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {",
'''            // bloqueado: el botón atrás y las teclas no hacen nada, el volumen sí
            WindowEvent::KeyboardInput { ref event, .. }
                if candado::bloqueado()
                    && !matches!(event.logical_key, winit::keyboard::Key::Named(
                        winit::keyboard::NamedKey::AudioVolumeUp | winit::keyboard::NamedKey::AudioVolumeDown | winit::keyboard::NamedKey::AudioVolumeMute)) => {}
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {''')

# dibujo
P = "native/src/shell/player.rs"
cambiar(P, "    let keep_shown = hovering_player\n",
'''    // tocar donde está el candado no debe volver a sacar los controles
    let sobre_candado = cfg!(target_os = "android")
        && time - shell.fp_controls_at >= CONTROLS_IDLE_SECS
        && pointer.is_some_and(|(x, y)| crate::candado::dentro(x, y, h));
    let hovering_player = hovering_player && !sobre_candado;
    let keep_shown = hovering_player
''')
cambiar(P, "        || ui.input.down\n        || !shell.playing()", "        || (ui.input.down && !sobre_candado)\n        || !shell.playing()")
cambiar(P, "        content(shell, ui, scene, text_system, w, h, time);\n    }\n    if moving {",
'''        content(shell, ui, scene, text_system, w, h, time);
    }
    if cfg!(target_os = "android") && crate::candado::bloqueado() {
        scene.fill(full, 0.0, Color::BLACK.with_alpha(0.4));
        draw_lock(ui, scene, text_system, h, true, 1.0);
        if let Some(alpha) = crate::candado::aviso() {
            ui.keep_moving();
            let pill = row()
                .px(20.0)
                .py(12.0)
                .radius(22.0)
                .bg(Color::BLACK.with_alpha(0.82))
                .opacity(alpha)
                .child(text("Usa el botón de desbloquear para poder usar el reproductor", bold(14.0, TEXT)));
            ui.render(scene, text_system, row().w_full().h_full().center().child(pill), full);
        }
    }
    if moving {''')
cambiar(P, "    let info = info_block(shell, ui, cw, h, controls_vis);\n    ui.render(scene, text_system, info, Rect::new(0.0, 0.0, cw, h));\n",
'''    let info = info_block(shell, ui, cw, h, controls_vis);
    ui.render(scene, text_system, info, Rect::new(0.0, 0.0, cw, h));

    // el candado abierto sale cuando los controles se ocultan
    if cfg!(target_os = "android") && !crate::candado::bloqueado() && controls_vis < 0.5 {
        if ui.clicked(id("fp-lock")) {
            crate::candado::poner(true);
        } else {
            draw_lock(ui, scene, text_system, h, false, 1.0 - controls_vis);
        }
    }
''')
cambiar(P, "// round button that stays readable over both bright covers and dark washes",
'''// el candado, con la animación Temblor al cambiar: tiembla, se deshace en polvo y sale con su nuevo estado
fn draw_lock(ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, h: f32, locked: bool, alpha: f32) {
    let (x, y) = crate::candado::esquina(h);
    let side = crate::candado::LADO;
    let (now, before) = if locked { ("lock", "unlock") } else { ("unlock", "lock") };
    let Some(t) = crate::candado::avance() else {
        let boton = lock_disc(ui, now).opacity(alpha);
        ui.render(scene, text_system, boton, Rect::new(x, y, side, side));
        return;
    };
    ui.keep_moving();
    const BREAK: f32 = 0.4;
    if t < BREAK {
        let grow = t / BREAK;
        let shake = (grow * std::f32::consts::TAU * 7.0).sin() * (1.5 + 7.0 * grow) * grow.sqrt();
        let boton = lock_disc(ui, before).opacity(alpha);
        ui.render(scene, text_system, boton, Rect::new(x, y + shake, side, side));
        return;
    }
    let time = (t - BREAK) / (1.0 - BREAK);
    let noise = |i: i32, j: i32, salt: u32| {
        let mut n = (i as u32).wrapping_mul(0x8DA6_B343) ^ (j as u32).wrapping_mul(0xD816_3841) ^ salt.wrapping_mul(0xCB1A_B31F);
        n = (n ^ (n >> 13)).wrapping_mul(0x5BD1_E995);
        ((n ^ (n >> 15)) & 0xFFFF) as f32 / 65536.0
    };
    for i in 0..12 {
        for j in 0..12 {
            let (dx, dy) = (i as f32 * 3.0 - 16.5, j as f32 * 3.0 - 16.5);
            if dx.hypot(dy) > side * 0.5 {
                continue;
            }
            let (a, b, c) = (noise(i, j, 5), noise(i, j, 6), noise(i, j, 7));
            let life = (time / (0.55 + 0.45 * a)).min(1.0);
            if life >= 1.0 {
                continue;
            }
            let angle = dy.atan2(dx) + (b - 0.5) * 1.8;
            let burst = (8.0 + 40.0 * c * c) * (1.0 - (1.0 - life).powi(4));
            let wind = life * life;
            let px = x + side * 0.5 + dx + angle.cos() * burst + wind * (10.0 + 25.0 * b);
            let py = y + side * 0.5 + dy + angle.sin() * burst - wind * (7.0 + 20.0 * a);
            let size = (3.0 * (1.0 - 0.7 * life)).max(1.0);
            let ash = ((life - 0.2) / 0.6).clamp(0.0, 1.0);
            let color = Color::WHITE.lerp(Color::hex(0x96765C), ash * 0.8);
            scene.fill(Rect::new(px, py, size, size), 0.0, color.with_alpha((1.0 - life * life) * 0.75 * alpha));
        }
    }
    let back = ((time - 0.55) / 0.45).clamp(0.0, 1.0);
    if back > 0.0 {
        let boton = lock_disc(ui, now).opacity(back * alpha);
        ui.render(scene, text_system, boton, Rect::new(x, y, side, side));
    }
}

// mismo estilo que los botones de la derecha
fn lock_disc<'a>(ui: &mut Ui, glyph: &'static str) -> El<'a> {
    let me = id("fp-lock");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.06, 0.92);
    row()
        .id(me)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.18 + 0.1 * lit))
        .scale(press)
        .child(icon(glyph, 15.0, Color::WHITE))
}

// round button that stays readable over both bright covers and dark washes''')
print("Parche de bloqueo aplicado")
