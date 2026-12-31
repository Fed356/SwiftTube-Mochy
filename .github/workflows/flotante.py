# agrega el panel flotante al manifiesto y al script de compilacion
import re

def guardar(ruta, texto):
    open(ruta, "w", encoding="utf-8").write(texto)

ruta = "native/android/AndroidManifest.xml"
m = open(ruta, encoding="utf-8").read()
assert "android.app.NativeActivity" in m, "no encontre NativeActivity"
m = m.replace("android.app.NativeActivity", "com.mochy.flotante.MochyActivity")
m = re.sub(r'android:hasCode="false"', 'android:hasCode="true"', m)
permisos = "".join(f'<uses-permission android:name="android.permission.{p}"/>\n' for p in
    ["SYSTEM_ALERT_WINDOW", "FOREGROUND_SERVICE", "FOREGROUND_SERVICE_MEDIA_PLAYBACK"])
m = m.replace("<application", permisos + "<application", 1)
m = m.replace("</application>", '<service android:name="com.mochy.flotante.MochyActivity$Servicio" '
    'android:exported="false" android:foregroundServiceType="mediaPlayback"/>\n</application>')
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
