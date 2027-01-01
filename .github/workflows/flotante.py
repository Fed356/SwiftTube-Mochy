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


# muñeco de la letra: solo en modo palabra, más chico y saltando letra por letra
def muneco():
    ruta = "native/src/shell/lyrics.rs"
    t = open(ruta, encoding="utf-8").read()

    def cambia(viejo, nuevo, veces=1):
        nonlocal t
        assert t.count(viejo) == veces, f"muñeco: no encontre {viejo!r}"
        t = t.replace(viejo, nuevo)

    cambia('PET.store(pref_bool(settings, &["lyricsStyle", "pet"], false), Ordering::Relaxed);',
           'PET.store(pref_bool(settings, &["lyricsStyle", "pet"], false) && super::settings_prefs::pref_str(settings, &["lyricsStyle", "mode"], "linea") == "palabra", Ordering::Relaxed);')

    # la línea que suena anota dónde está la letra actual
    cambia("look.high_bloom, true, rd)", "look.high_bloom, true, d == 0, rd)")
    cambia("scale, None, false, false, None)", "scale, None, false, false, false, None)", 2)
    cambia("    glow: bool,\n    readings: Option<Readings>,\n) -> El<'a> {",
           "    glow: bool,\n    track: bool,\n    readings: Option<Readings>,\n) -> El<'a> {")
    cambia("        let pad = (size * 0.28).ceil();\n",
           """        let pad = (size * 0.28).ceil();
        if track && frame.timed && PET.load(Ordering::Relaxed) {
            let dpi = p.scene.scale();
            let laid = p.text.layout(&text_owned, style, dpi);
            if let Some(w) = frame.spans.get(frame.head_word) {
                let head = sweep_head(&frame.spans, frame.head_word, frame.now);
                let k = head.floor().clamp(0.0, (w.letters.max(1) - 1) as f32) as usize;
                let byte = text_owned[w.start_byte..w.end_byte].char_indices().nth(k).map_or(w.start_byte, |(off, _)| w.start_byte + off);
                if let Some(i) = laid.glyphs.iter().position(|g| g.start >= byte) {
                    let spot = |g: &GlyphAt| (rect.x + g.left + g.advance * 0.5, rect.y + g.line as f32 * line_pitch - shift + size * 0.2);
                    let to = spot(&laid.glyphs[i]);
                    let from = if i > 0 { spot(&laid.glyphs[i - 1]) } else { to };
                    // salta durante la primera parte de la letra y cae encima
                    let u = ((head - k as f32) / 0.7).clamp(0.0, 1.0);
                    let x = from.0 + (to.0 - from.0) * u;
                    let y = from.1 + (to.1 - from.1) * u - (u * std::f32::consts::PI).sin().max(0.0) * size * 0.5;
                    LETRA.with(|c| c.set(Some((x, y))));
                }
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
    paint(move |p: &mut Painter<'_>, _| {
        if let Some((x, feet)) = LETRA.with(|c| c.take()) {
            if feet > view.y && feet < view.y + view.h {
                super::skin::draw_mini(p.scene, Rect::new(x - w * 0.5, feet - h, w, h), now as f32, 1.0);
            }
        }
    })
}

""" + t[fin:]
    guardar(ruta, t)

muneco()
