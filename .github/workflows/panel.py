# Panel de volumen nuevo (pildora, centrado, ola de la app). Se ejecuta DESPUES de volumen.py.
import pathlib

def leer(ruta):
    return pathlib.Path(ruta).read_text(encoding="utf-8")

def guardar(ruta, texto):
    pathlib.Path(ruta).write_text(texto, encoding="utf-8")

def cambiar(s, viejo, nuevo):
    assert s.count(viejo) == 1, f"panel.py: no encontre una sola vez: {viejo!r}"
    return s.replace(viejo, nuevo)

def entre(s, desde, hasta, nuevo):
    # cambia todo lo que va desde `desde` hasta justo antes de `hasta`
    assert s.count(desde) == 1, f"panel.py: no encontre: {desde!r}"
    a = s.index(desde)
    b = s.find(hasta, a)
    assert b >= 0, f"panel.py: no encontre: {hasta!r}"
    return s[:a] + nuevo + s[b:]

RUTA = "native/src/shell/android_volume.rs"
s = leer(RUTA)

# medidas: la barra va a la derecha de la caratula, sin botones
s = cambiar(s, "const BAR: (f32, f32, f32, f32) = (24.0, 158.0, 650.0, 200.0);",
               "const BAR: (f32, f32, f32, f32) = (222.0, 121.0, 626.0, 135.0);")
s = cambiar(s, "const BUTTONS: [f32; 3] = [522.0, 600.0, 678.0];\n", "")
s = entre(s, "// un triángulo que apunta", "fn load(bytes", "")

# caratula cuadrada con bordes redondeados
s = entre(s, "    match cover.and_then(|b| load(b, 150.0 * s, 100.0 * s)) {", "    px\n}",
'''    match cover.and_then(|b| load(b, 124.0 * s, 124.0 * s)) {
        Some(art) => paste(&mut canvas, &art, 52.0 * s, 33.0 * s, 26.0 * s),
        None => {
            let r = (52.0 * s, 33.0 * s, 176.0 * s, 157.0 * s);
            canvas.shape(r, [53.0, 80.0, 200.0], 1.0, |x, y| round_rect(x, y, r, 26.0 * s));
        }
    }
''')

# letras un poco mas gruesas
s = cambiar(s, "shape.draw(|gx, gy, cover| c.blend(bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32, [255.0; 3], cover));",
'''shape.draw(|gx, gy, cover| {
                let (px, py) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
                c.blend(px, py, [255.0; 3], cover);
                c.blend(px + 1, py, [255.0; 3], cover);
            });''')

s = cambiar(s, "let (title, artist, playing) = info;", "let (title, _, _) = info;")

# la ola de la barra de tiempo sobre rayitas separadas
s = entre(s, "        // anterior, pausa y siguiente", "        // la foto al final de la ola",
'''        let track = (BAR.0 * s, BAR.1 * s, BAR.2 * s, BAR.3 * s);
        let level = view.level.clamp(0.0, 1.0);
        let end = track.0 + (track.2 - track.0) * level;
        let color = if view.muted { [120.0, 120.0, 135.0] } else { view.tint.unwrap_or([30.0, 167.0, 255.0]) };
        let long = end - track.0;
        if view.amp > 0.01 && long >= 4.0 {
            let columns = long.floor() as usize;
            let base = track.1.round();
            let rise = 48.0 * s * view.amp * (long / (60.0 * s)).min(1.0);
            for (phase, alpha) in [(2.4, 0.38), (0.0, 0.9)] {
                for i in 0..columns {
                    let h: f32 = (0..4)
                        .map(|k| crate::wave::height((i as f32 + (k as f32 + 0.5) / 4.0) / columns as f32, view.time, phase))
                        .sum::<f32>()
                        / 4.0
                        * rise;
                    let x = track.0.round() as i32 + i as i32;
                    let top = base - h;
                    for y in top.floor() as i32..base as i32 {
                        let cover = (y as f32 + 1.0 - top).min(1.0);
                        c.blend(x, y, color, alpha * cover);
                    }
                }
            }
        }
        // las rayitas siempre separadas
        let count = 18;
        let step = (track.2 - track.0) / count as f32;
        for i in 0..count {
            let left = track.0 + i as f32 * step;
            let part = (left, track.1, left + step - 5.0 * s, track.3);
            let lit = (i as f32 + 0.5) / count as f32 <= level;
            c.shape(part, color, if lit { 1.0 } else { 0.25 }, |x, y| round_rect(x, y, part, 4.0 * s));
        }

''')

# nombre debajo de la caratula y numero a la derecha
s = entre(s, "    write(&mut c, fonts, 36.0, title,", "    let number =",
          "    write(&mut c, fonts, 27.0, title, (39.0, 165.0, 189.0, 199.0), s, true);\n")
s = cambiar(s, "write(&mut c, fonts, 30.0, &number, (666.0, 158.0, 728.0, 200.0), s, true);",
               "write(&mut c, fonts, 32.0, &number, (640.0, 110.0, 710.0, 146.0), s, true);")

# forma de pildora
s = cambiar(s, "round_rect(x, y, whole, 32.0 * s)", "round_rect(x, y, whole, 115.0 * s)")

# en el centro de la pantalla
s = cambiar(s, "pub(super) fn draw(shell: &mut Shell,", "pub(super) fn draw(_shell: &mut Shell,")
s = cambiar(s, "width: f32, top: f32) {", "width: f32, _top: f32) {")
s = cambiar(s, "let (x, y) = (40.0 * k, top + 40.0 * k);",
               "let (x, y) = ((width - W * k) / 2.0, (scene.height() - H * k) / 2.0);")
s = cambiar(s, "    let mut button = None;\n", "")

# el volumen se cambia solo arrastrando la bola
s = entre(s, "        if ui.input.pressed && ui.hovered(me) {", "    ui.render(scene, text_system, div().id(me)",
'''        // se consulta siempre, asi el primer arrastre ya cuenta
        let held = ui.dragging(me);
        if ui.input.pressed && ui.hovered(me) {
            panel.active = Instant::now();
            if let Some((dx, dy)) = finger {
                let knob = (BAR.0 + (BAR.2 - BAR.0) * volume()).clamp(BAR.0 + 18.6, BAR.2 - 18.6);
                if held && (dx - knob).hypot(dy - (BAR.1 + BAR.3) / 2.0) <= 75.0 {
                    panel.dragging = true;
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
''')
guardar(RUTA, s)

# dejar el dedo quieto sobre la bola antes de moverla no anula el arrastre
ruta = "native/src/lib.rs"
linea = "        if now.saturating_duration_since(finger.down_at) < LONG_PRESS {"
guardar(ruta, cambiar(leer(ruta), linea,
    "        if self.ui.sobre_arrastrable(finger.from.0, finger.from.1) {\n            return;\n        }\n" + linea))

print("Panel nuevo aplicado")
