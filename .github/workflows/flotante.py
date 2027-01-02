# agrega el panel flotante al manifiesto y al script de compilacion
import re

def guardar(ruta, texto):
    open(ruta, "w", encoding="utf-8").write(texto)

ruta = "native/android/AndroidManifest.xml"
m = open(ruta, encoding="utf-8").read()
assert "android.app.NativeActivity" in m, "no encontre NativeActivity"
m = m.replace("android.app.NativeActivity", "com.mochy.flotante.MochyActivity")
m = re.sub(r'android:hasCode="false"', 'android:hasCode="true"', m)
servicio = """<service android:name="com.mochy.flotante.MochyActivity$Teclas" android:exported="true"
    android:label="Volumen de Mochy" android:permission="android.permission.BIND_ACCESSIBILITY_SERVICE">
  <intent-filter><action android:name="android.accessibilityservice.AccessibilityService"/></intent-filter>
  <meta-data android:name="android.accessibilityservice" android:resource="@xml/teclas"/>
</service>
"""
m = m.replace("</application>", servicio + "</application>")
guardar(ruta, m)

ruta = "scripts/build-android.sh"
s = open(ruta, encoding="utf-8").read()
marca = '(cd "$STAGE" && zip -q base.apk lib/arm64-v8a/libmochy_native.so)'
assert marca in s, "no encontre el paso del zip"
java = '''mkdir -p "$STAGE/cls"
javac --release 8 -encoding utf-8 -cp "$PLATFORM" -d "$STAGE/cls" native/android/MochyActivity.java
"$BUILD_TOOLS/d8" --lib "$PLATFORM" --min-api 26 --output "$STAGE" "$STAGE"/cls/com/mochy/flotante/*.class
(cd "$STAGE" && zip -q base.apk classes.dex)
'''
guardar(ruta, s.replace(marca, java + marca))

s = open(ruta, encoding="utf-8").read()
paso = '"$BUILD_TOOLS/aapt2" compile'
assert paso in s, "no encontre aapt2"
xml = """mkdir -p "$STAGE/res/xml"
cat > "$STAGE/res/xml/teclas.xml" <<'XML'
<accessibility-service xmlns:android="http://schemas.android.com/apk/res/android"
    android:accessibilityFeedbackType="feedbackGeneric"
    android:accessibilityFlags="flagRequestFilterKeyEvents"
    android:canRequestFilterKeyEvents="true" />
XML
"""
guardar(ruta, s.replace(paso, xml + paso, 1))

# tipografía: en Android, Saira Stencil ocupa el lugar de Outward
def reemplazar(archivo, viejo, nuevo):
    t = open(archivo, encoding="utf-8").read()
    assert t.count(viejo) == 1, f"no encontre {viejo!r} en {archivo}"
    guardar(archivo, t.replace(viejo, nuevo))

reemplazar("native/src/gfx/text.rs", "fonts/Outward-Block.ttf", "fonts/SairaStencilOne-Regular.ttf")
reemplazar("native/src/gfx/text.rs", '9 => ("Outward",', '9 => ("Saira Stencil One",')
reemplazar("native/src/shell/settings.rs", '"Pilowlava", "Outward"]', '"Pilowlava", "Saira Stencil"]')
reemplazar("native/src/shell/lyrics.rs", "9 => 1.4, ", "")


# muñeco de la letra: chico, salta letra por letra o, sin tiempos por palabra, de línea en línea
def muneco():
    ruta = "native/src/shell/lyrics.rs"
    t = open(ruta, encoding="utf-8").read()

    def cambia(viejo, nuevo, veces=1):
        nonlocal t
        assert t.count(viejo) == veces, f"muñeco: no encontre {viejo!r}"
        t = t.replace(viejo, nuevo)

    # la línea que suena anota dónde está la letra actual
    cambia("look.high_bloom, true, rd)", "look.high_bloom, true, d == 0, rd)")
    cambia("scale, None, false, false, None)", "scale, None, false, false, false, None)", 2)
    cambia("    glow: bool,\n    readings: Option<Readings>,\n) -> El<'a> {",
           "    glow: bool,\n    track: bool,\n    readings: Option<Readings>,\n) -> El<'a> {")
    cambia("        let pad = (size * 0.28).ceil();\n",
           """        let pad = (size * 0.28).ceil();
        if track && PET.load(Ordering::Relaxed) {
            let dpi = p.scene.scale();
            let laid = p.text.layout(&text_owned, style, dpi);
            if let Some(w) = frame.spans.get(frame.head_word).filter(|_| frame.timed) {
                let head = sweep_head(&frame.spans, frame.head_word, frame.now);
                let k = head.floor().clamp(0.0, (w.letters.max(1) - 1) as f32) as usize;
                let byte = text_owned[w.start_byte..w.end_byte].char_indices().nth(k).map_or(w.start_byte, |(off, _)| w.start_byte + off);
                if let Some(i) = laid.glyphs.iter().position(|g| g.start >= byte) {
                    let spot = |i: usize| {
                        let g = &laid.glyphs[i];
                        (rect.x + g.left + g.advance * 0.5, rect.y + g.line as f32 * line_pitch - shift + size * 0.2)
                    };
                    let to = spot(i);
                    let from = if i > 0 { spot(i - 1) } else { to };
                    // salta durante la primera parte de la letra y cae encima
                    let u = ((head - k as f32) / 0.7).clamp(0.0, 1.0);
                    let x = from.0 + (to.0 - from.0) * u;
                    let y = from.1 + (to.1 - from.1) * u - (u * std::f32::consts::PI).sin().max(0.0) * size * 0.5;
                    LETRA.with(|c| c.set(Some((x, y))));
                }
            } else if let Some(g) = laid.glyphs.first() {
                // letra sin tiempos por palabra: cae sobre el comienzo de la línea que suena
                let rise = frame.whole_rise.clamp(0.0, 1.0);
                let x = rect.x + g.left + g.advance * 0.5;
                let y = rect.y + g.line as f32 * line_pitch - shift + size * 0.2 - (rise * std::f32::consts::PI).sin().max(0.0) * size * 0.8;
                LETRA.with(|c| c.set(Some((x, y))));
            }
        }
""")

    # la capa de encima dibuja el muñeco en ese punto
    inicio = t.index("// de pie sobre la línea que suena; al cambiar salta en arco")
    fin = t.index("// each line split once per set of lyrics")
    t = t[:inicio] + """thread_local! {
    static LETRA: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

fn pet_hop<'a>(ui: &mut Ui, look: &LyricsLook, _song: usize, _sung: usize, _right: bool, now: f64) -> El<'a> {
    let Some(view) = ui.rect(look.view) else {
        ui.keep_moving();
        return div();
    };
    let h = look.size.max(22.0);
    let w = h * 1.4;
    let (activo, t) = super::skin::estado_chiquito();
    // se sigue dibujando mientras está o se está yendo, también en pausa
    if activo || t < 1.0 {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, _| {
        thread_local! {
            static ULTIMO: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
        }
        if let Some(spot) = LETRA.with(|c| c.take()) {
            ULTIMO.with(|c| c.set(Some(spot)));
            super::skin::chiquito_visto();
        }
        let (activo, t) = super::skin::estado_chiquito();
        if let Some((x, feet)) = ULTIMO.with(|c| c.get()) {
            if feet > view.y && feet < view.y + view.h {
                let roto = if activo { 1.0 - t } else { t };
                let area = Rect::new(x - w * 0.5, feet - h, w, h);
                super::skin::temblor(p.scene, area, roto, 1.0, |scene, area| super::skin::draw_mini(scene, area, now as f32, 1.0));
            }
        }
    })
}

""" + t[fin:]
    # la capa está siempre, para que el chiquito también pueda irse con su animación
    cambia("if !PET.load(Ordering::Relaxed) {\n        return list;\n    }\n", "")
    guardar(ruta, t)

    # con «Muñeco en la letra», el grande solo sale en las pausas de la letra
    with open("native/src/shell/lyrics.rs", "a", encoding="utf-8") as f:
        f.write(r'''
// SwiftTube: si está encendido «Muñeco en la letra»
pub(crate) fn pet_on() -> bool {
    PET.load(Ordering::Relaxed)
}

// si en este momento no hay letra que leer: la entrada, los huecos entre líneas y el final
pub(crate) fn en_pausa(state: &LyricsState, now: f64) -> bool {
    let found = match state {
        LyricsState::Found(found) if found.is_synced => found,
        LyricsState::Finding => return false,
        _ => return true,
    };
    let lines: Vec<&LyricLine> = visible(&found.lines).collect();
    let Some(first) = lines.first() else { return true };
    if now < first.time {
        return first.time >= INTERLUDE_SECS;
    }
    let i = lines.iter().rposition(|l| l.time <= now).unwrap_or(0);
    let line = lines[i];
    // donde acaba la línea; sin tiempos por palabra, la marca vacía que la sigue
    let from = line
        .end
        .or_else(|| line.words.last().map(|w| w.end))
        .or_else(|| found.lines.iter().find(|l| l.time > line.time && l.text.trim().is_empty()).map(|l| l.time));
    let Some(from) = from else { return false };
    match lines.get(i + 1) {
        Some(next) => next.time - from >= INTERLUDE_SECS && now >= from && now < next.time,
        None => now >= from,
    }
}
''')

    cambiar_en = "native/src/shell/player.rs"
    p = open(cambiar_en, encoding="utf-8").read()
    viejo = "shell.skin_art.draw_dancer(scene, dancer_area, 1.0 - swap);"
    assert p.count(viejo) == 1, "no encontre el muñeco grande en player.rs"
    guardar(cambiar_en, p.replace(viejo, """if super::skin::grande(!lyrics::pet_on() || lyrics::en_pausa(&shell.lyrics, now)) {
                ui.keep_moving();
            }
            """ + viejo))
    ruta = "native/src/shell/skin.rs"
    t = open(ruta, encoding="utf-8").read()
    cambia("draw_figure(scene, big.dancer, self.dance_t, area, opacity);",
           "temblor(scene, area, GRANDE.with(Cell::get).2, opacity, |scene, area| draw_figure(scene, big.dancer, self.dance_t, area, opacity));")
    t += """
thread_local! {
    // si el grande debe verse, cuándo empezó a cambiar, cuánto está deshecho (0 entero, 1 nada) y la última vez que se miró
    static GRANDE: Cell<(bool, Option<std::time::Instant>, f32, Option<std::time::Instant>)> = const { Cell::new((true, None, 0.0, None)) };
}

// aparece o desaparece el muñeco grande con la animación 4; devuelve si todavía se está moviendo
pub(crate) fn grande(ver: bool) -> bool {
    if ver {
        // el chiquito se va en cuanto llega el grande
        VISTO.with(|v| v.set(None));
    }
    GRANDE.with(|g| {
        let (antes, mut desde, roto, visto) = g.get();
        let ahora = std::time::Instant::now();
        // al abrir el reproductor ya sale como toca, sin animación
        if visto.is_none_or(|v| v.elapsed().as_secs_f32() > 0.5) {
            g.set((ver, None, if ver { 0.0 } else { 1.0 }, Some(ahora)));
            return false;
        }
        if antes != ver {
            // si cambia a media animación, sigue desde donde iba
            let hecho = if ver { 1.0 - roto } else { roto };
            desde = ahora.checked_sub(std::time::Duration::from_secs_f32(hecho * 2.1));
        }
        let t = desde.map_or(1.0, |d| (d.elapsed().as_secs_f32() / 2.1).min(1.0));
        g.set((ver, desde, if ver { 1.0 - t } else { t }, Some(ahora)));
        t < 1.0
    })
}

thread_local! {
    static VISTO: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static CAMBIO: Cell<(bool, Option<std::time::Instant>)> = const { Cell::new((false, None)) };
}

pub(crate) fn chiquito_visto() {
    // mientras está el grande, el chiquito no sale
    let hay_grande = GRANDE.with(|g| {
        let (ver, _, _, visto) = g.get();
        ver && visto.is_some_and(|v| v.elapsed().as_secs_f32() < 0.5)
    });
    if !hay_grande {
        VISTO.with(|v| v.set(Some(std::time::Instant::now())));
    }
}

// si el chiquito está en pantalla y cuánto lleva el cambio, de 0 a 1
pub(crate) fn estado_chiquito() -> (bool, f32) {
    let activo = VISTO.with(Cell::get).is_some_and(|v| v.elapsed().as_secs_f32() < 0.5);
    CAMBIO.with(|c| {
        let (antes, mut desde) = c.get();
        if antes != activo {
            desde = Some(std::time::Instant::now());
            c.set((activo, desde));
        }
        (activo, desde.map_or(1.0, |d| (d.elapsed().as_secs_f32() / 2.1).min(1.0)))
    })
}

// la animación 4: primero tiembla y después se deshace en polvo. 0 entero, 1 desaparecido
pub(crate) fn temblor(scene: &mut Scene, area: Rect, roto: f32, opacity: f32, figura: impl FnOnce(&mut Scene, Rect)) {
    const ROMPE: f32 = 0.4;
    if roto <= 0.0 {
        figura(scene, area);
    } else if roto < ROMPE {
        let g = roto / ROMPE;
        let sacude = (g * std::f32::consts::TAU * 7.0).sin() * (0.03 + 0.15 * g) * g.sqrt() * area.h;
        figura(scene, Rect::new(area.x, area.y + sacude, area.w, area.h));
    } else if roto < 1.0 && opacity > 0.01 {
        let tiempo = (roto - ROMPE) / (1.0 - ROMPE);
        let azar = |i: u32, k: u32| (i.wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503)).wrapping_mul(2246822519) >> 16) as f32 / 65535.0;
        for i in 0..90u32 {
            let (a, b, c) = (azar(i, 1), azar(i, 2), azar(i, 3));
            let vida = (tiempo / (0.55 + 0.45 * a)).min(1.0);
            if vida >= 1.0 {
                continue;
            }
            let (ox, oy) = (area.x + area.w * (0.2 + 0.6 * b), area.y + area.h * c);
            let (dx, dy) = (ox - (area.x + area.w * 0.5), oy - (area.y + area.h * 0.5));
            let salto = 1.0 - (1.0 - vida).powi(3);
            let x = ox + dx * salto * 1.5 + vida * vida * area.w * (0.2 + 0.4 * b);
            let y = oy + dy * salto * 1.5 - vida * vida * area.h * (0.2 + 0.5 * a);
            let lado = (area.h * 0.05 * (1.0 - 0.7 * vida)).max(1.0);
            let color = crate::gfx::Color::rgba(0.59, 0.46, 0.36, (1.0 - vida * vida) * opacity);
            scene.fill(Rect::new(x, y, lado, lado), lado * 0.5, color);
        }
    }
}
"""
    guardar(ruta, t)

muneco()
