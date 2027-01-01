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
