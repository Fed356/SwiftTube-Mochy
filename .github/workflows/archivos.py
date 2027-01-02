# Selector de archivos de Android para "Mi personaje" y "Música local". Se ejecuta DESPUÉS de todos los demás parches.
import pathlib

def leer(r): return pathlib.Path(r).read_bytes().decode("utf-8")
def cambiar(r, viejo, nuevo, veces=1):
    t = leer(r)
    crlf = "\r\n" in t
    t = t.replace("\r\n", "\n")
    assert t.count(viejo) == veces, f"{r}: esperaba {veces} de {viejo!r}, hay {t.count(viejo)}"
    t = t.replace(viejo, nuevo)
    pathlib.Path(r).write_bytes((t.replace("\n", "\r\n") if crlf else t).encode("utf-8"))

# ---------- permisos ----------
M = "native/android/AndroidManifest.xml"
cambiar(M, '<uses-permission android:name="android.permission.WAKE_LOCK" />',
'''<uses-permission android:name="android.permission.WAKE_LOCK" />
    <uses-permission android:name="android.permission.READ_MEDIA_AUDIO" />
    <uses-permission android:name="android.permission.READ_MEDIA_IMAGES" />
    <uses-permission android:name="android.permission.READ_EXTERNAL_STORAGE" android:maxSdkVersion="32" />''')
cambiar(M, 'android:label="Mochy Native"', 'android:label="Mochy Native"\n        android:requestLegacyExternalStorage="true"')

# ---------- Java: explorador de archivos ----------
J = "native/android/MochyActivity.java"
cambiar(J, '    @Override protected void onCreate(Bundle b) {', '''    // ---------- archivos: 0 imagen (galería), 1 canciones, 2 carpeta, 3 cualquiera, 4 permiso de música ----------
    private static native void elegido(int pedido, String rutas);
    private final android.util.SparseIntArray pedidos = new android.util.SparseIntArray();

    public void elegir(final int pedido, final int modo) {
        runOnUiThread(() -> {
            if (modo == 4) { pedirMusica(pedido); return; }
            if (modo == 0) { pedirFotos(pedido); return; }
            try {
                Intent i = new Intent(modo == 2 ? Intent.ACTION_OPEN_DOCUMENT_TREE : Intent.ACTION_OPEN_DOCUMENT);
                if (modo != 2) {
                    i.addCategory(Intent.CATEGORY_OPENABLE);
                    i.setType(modo == 1 ? "audio/*" : "*/*");
                    if (modo == 1) i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                }
                pedidos.put(100 + modo, pedido);
                startActivityForResult(i, 100 + modo);
            } catch (Exception e) {
                avisar("No hay un explorador de archivos en este equipo");
                elegido(pedido, "");
            }
        });
    }

    // la galería: primero el permiso de fotos; solo enseña imágenes, nunca videos
    private String permisoDeFotos() {
        return Build.VERSION.SDK_INT >= 33 ? "android.permission.READ_MEDIA_IMAGES" : "android.permission.READ_EXTERNAL_STORAGE";
    }

    private void pedirFotos(int pedido) {
        pedidos.put(105, pedido);
        if (Build.VERSION.SDK_INT >= 23 && checkSelfPermission(permisoDeFotos()) != android.content.pm.PackageManager.PERMISSION_GRANTED)
            requestPermissions(new String[] {permisoDeFotos()}, 105);
        else abrirGaleria(pedido);
    }

    private void abrirGaleria(int pedido) {
        pedidos.put(100, pedido);
        try {
            Intent i = new Intent(Intent.ACTION_PICK, android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI);
            i.setType("image/*");
            startActivityForResult(i, 100);
        } catch (Exception e) {
            avisar("No se encontró la galería");
            elegido(pedido, "");
        }
    }

    private void avisar(final String texto) {
        runOnUiThread(() -> android.widget.Toast.makeText(this, texto, android.widget.Toast.LENGTH_LONG).show());
    }

    private String permisoDeMusica() {
        return Build.VERSION.SDK_INT >= 33 ? "android.permission.READ_MEDIA_AUDIO" : "android.permission.READ_EXTERNAL_STORAGE";
    }

    private void pedirMusica(int pedido) {
        if (Build.VERSION.SDK_INT < 23 || checkSelfPermission(permisoDeMusica()) == android.content.pm.PackageManager.PERMISSION_GRANTED) {
            elegido(pedido, "ok");
            return;
        }
        pedidos.put(104, pedido);
        requestPermissions(new String[] {permisoDeMusica()}, 104);
    }

    @Override public void onRequestPermissionsResult(int codigo, String[] permisos, int[] dados) {
        if (codigo == 105) {
            if (dados.length > 0 && dados[0] == android.content.pm.PackageManager.PERMISSION_GRANTED) abrirGaleria(pedidos.get(105));
            else {
                avisar("Mochy necesita permiso para ver tus fotos");
                if (Build.VERSION.SDK_INT >= 23 && !shouldShowRequestPermissionRationale(permisoDeFotos()))
                    startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", getPackageName(), null)));
                elegido(pedidos.get(105), "");
            }
            return;
        }
        if (codigo != 104) return;
        boolean si = dados.length > 0 && dados[0] == android.content.pm.PackageManager.PERMISSION_GRANTED;
        if (!si) {
            avisar("Activa el permiso de música para Mochy en Ajustes de Android");
            if (Build.VERSION.SDK_INT >= 23 && !shouldShowRequestPermissionRationale(permisoDeMusica()))
                startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", getPackageName(), null)));
        }
        elegido(pedidos.get(104), si ? "ok" : "");
    }

    @Override protected void onActivityResult(int codigo, int resultado, Intent datos) {
        super.onActivityResult(codigo, resultado, datos);
        if (codigo < 100 || codigo > 103) return;
        final int pedido = pedidos.get(codigo);
        final int modo = codigo - 100;
        if (resultado != RESULT_OK || datos == null) { elegido(pedido, ""); return; }
        new Thread(() -> {
            String rutas = "";
            try {
                if (modo == 2) rutas = carpeta(datos.getData());
                else {
                    StringBuilder todas = new StringBuilder();
                    ClipData varios = datos.getClipData();
                    if (varios != null)
                        for (int k = 0; k < varios.getItemCount(); k++) todas.append(copiar(varios.getItemAt(k).getUri(), modo)).append('\\n');
                    else todas.append(copiar(datos.getData(), modo));
                    rutas = todas.toString().trim();
                }
            } catch (Exception e) {
                avisar("No se pudo abrir: " + e.getMessage());
            }
            elegido(pedido, rutas);
        }).start();
    }

    // la carpeta elegida como ruta real del teléfono
    private String carpeta(android.net.Uri uri) {
        String id = android.provider.DocumentsContract.getTreeDocumentId(uri);
        if (id.startsWith("raw:")) return id.substring(4);
        if ("downloads".equals(id)) return Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).getPath();
        String[] partes = id.split(":", 2);
        if ("com.android.externalstorage.documents".equals(uri.getAuthority()) && partes.length == 2) {
            String raiz = "primary".equals(partes[0]) ? Environment.getExternalStorageDirectory().getPath()
                : "home".equals(partes[0]) ? Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS).getPath()
                : "/storage/" + partes[0];
            return partes[1].isEmpty() ? raiz : raiz + "/" + partes[1];
        }
        avisar("Elige una carpeta del teléfono o de la tarjeta SD");
        return "";
    }

    // copia lo elegido dentro de la app para poder leerlo siempre
    private String copiar(android.net.Uri uri, int modo) throws java.io.IOException {
        String nombre = null;
        try (android.database.Cursor c = getContentResolver().query(uri, new String[] {android.provider.OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) nombre = c.getString(0);
        }
        if (nombre == null) nombre = "archivo" + System.currentTimeMillis();
        nombre = nombre.replace('/', '_').replace('\\\\', '_').replace('\\n', ' ');
        if (nombre.lastIndexOf('.') < 0) {
            String ext = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(getContentResolver().getType(uri));
            if (ext != null) nombre = nombre + "." + ext;
        }
        java.io.File dir = new java.io.File(modo == 1 ? getFilesDir() : getCacheDir(), modo == 1 ? "Importadas" : "elegidos");
        dir.mkdirs();
        java.io.File destino = new java.io.File(dir, nombre);
        try (java.io.InputStream in = getContentResolver().openInputStream(uri);
             java.io.OutputStream out = new java.io.FileOutputStream(destino)) {
            byte[] trozo = new byte[65536];
            int n;
            while ((n = in.read(trozo)) > 0) out.write(trozo, 0, n);
        }
        if (modo == 0) {
            String tipo = String.valueOf(getContentResolver().getType(uri));
            if (!tipo.matches("image/(gif|png|jpeg|webp)")) {
                Bitmap b = BitmapFactory.decodeFile(destino.getPath());
                if (b != null) {
                    destino = new java.io.File(dir, "convertida.png");
                    try (java.io.OutputStream out = new java.io.FileOutputStream(destino)) { b.compress(Bitmap.CompressFormat.PNG, 100, out); }
                }
            }
        }
        return destino.getPath();
    }

    @Override protected void onCreate(Bundle b) {''')

# ---------- Rust <-> Java ----------
A = "native/src/shell/android_volume.rs"
cambiar(A, "pub(crate) fn bloqueo(si: bool) {", '''// ---------- el explorador de archivos ----------

static PEDIDOS: Mutex<Vec<(i32, tokio::sync::oneshot::Sender<String>)>> = Mutex::new(Vec::new());
static NUMERO: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);
// lo elegido para "Mi personaje": (es el bailarín, respuesta que falta)
static PERSONAJE: Mutex<Option<(bool, tokio::sync::oneshot::Receiver<String>)>> = Mutex::new(None);

// abre el explorador (ver MochyActivity.elegir) sin bloquear; las rutas llegan una por línea
pub(crate) fn elegir(modo: i32) -> tokio::sync::oneshot::Receiver<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let pedido = NUMERO.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut p) = PEDIDOS.lock() {
        p.push((pedido, tx));
    }
    if llamar_elegir(pedido, modo).is_none() {
        if let Ok(mut p) = PEDIDOS.lock() {
            p.retain(|(n, _)| *n != pedido);
        }
    }
    rx
}

fn llamar_elegir(pedido: i32, modo: i32) -> Option<()> {
    let vm = unsafe { jni::JavaVM::from_raw(VM.load(Ordering::SeqCst).cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(ACTIVITY.load(Ordering::SeqCst).cast()) };
    if env.call_method(&activity, "elegir", "(II)V", &[JValue::Int(pedido), JValue::Int(modo)]).is_err() {
        let _ = env.exception_clear();
        return None;
    }
    Some(())
}

#[no_mangle]
pub extern "system" fn Java_com_mochy_flotante_MochyActivity_elegido(mut env: jni::JNIEnv, _class: jni::objects::JClass, pedido: i32, rutas: jni::objects::JString) {
    let texto: String = env.get_string(&rutas).map(Into::into).unwrap_or_default();
    if let Ok(mut p) = PEDIDOS.lock() {
        if let Some(i) = p.iter().position(|(n, _)| *n == pedido) {
            let _ = p.remove(i).1.send(texto);
        }
    }
    if let Ok(w) = DESPERTAR.lock() {
        if let Some(wake) = w.as_ref() {
            wake();
        }
    }
}

pub(crate) fn elegir_personaje(bailarin: bool) {
    let rx = elegir(0);
    if let Ok(mut p) = PERSONAJE.lock() {
        *p = Some((bailarin, rx));
    }
}

// guarda la imagen elegida como bailarín o como foto de la barrita
fn guardar_personaje(bailarin: bool, origen: &std::path::Path) -> Option<std::path::PathBuf> {
    let base = mochy_core::profiles::base_dir();
    std::fs::create_dir_all(&base).ok()?;
    let bytes = std::fs::read(origen).ok()?;
    let nombre = if bailarin { "custom_dancer" } else { "custom_chibi" };
    let (datos, ext) = if bailarin {
        let ext = match image::guess_format(&bytes).ok()? {
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::Png => "png",
            image::ImageFormat::WebP => "webp",
            image::ImageFormat::Jpeg => "jpg",
            _ => return None,
        };
        (bytes, ext)
    } else {
        // las fotos de la cámara son enormes: se recorta al centro y se reduce
        let chica = image::load_from_memory(&bytes).ok()?.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3);
        let mut salida = std::io::Cursor::new(Vec::new());
        chica.to_rgba8().write_to(&mut salida, image::ImageFormat::Png).ok()?;
        (salida.into_inner(), "png")
    };
    for e in ["gif", "webp", "png", "jpg", "jpeg"] {
        let _ = std::fs::remove_file(base.join(format!("{nombre}.{e}")));
    }
    let destino = base.join(format!("{nombre}.{ext}"));
    std::fs::write(&destino, datos).ok()?;
    Some(destino)
}

impl Shell {
    fn poll_personaje(&mut self) {
        let Ok(mut espera) = PERSONAJE.lock() else { return };
        let Some((bailarin, rx)) = espera.as_mut() else { return };
        let bailarin = *bailarin;
        let rutas = match rx.try_recv() {
            Ok(rutas) => rutas,
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => return,
            Err(_) => String::new(),
        };
        *espera = None;
        let Some(ruta) = rutas.lines().next() else { return };
        match guardar_personaje(bailarin, std::path::Path::new(ruta)) {
            Some(destino) => {
                let destino = Some(destino.to_string_lossy().into_owned());
                if bailarin {
                    self.custom_dancer_path = destino;
                } else {
                    self.custom_chibi_path = destino;
                }
                crate::shell::skin::recargar();
                self.toast(if bailarin { "GIF guardado." } else { "Foto guardada." }.into());
            }
            None => self.toast("No se pudo usar esa imagen. Prueba con GIF, PNG, JPG o WebP.".into()),
        }
    }
}

pub(crate) fn bloqueo(si: bool) {''')
cambiar(A, '''                *w = Some(self.wake.clone());
            }
        }
''', '''                *w = Some(self.wake.clone());
            }
        }
        self.poll_personaje();
''')

# ---------- los selectores que estaban vacíos en Android ----------
S = "native/src/system.rs"
def ios(firma, cuerpo, nuevo):
    viejo = f'#[cfg(any(target_os = "android", target_os = "ios"))]\n{firma} {{\n    {cuerpo}\n}}\n'
    cambiar(S, viejo, f'#[cfg(target_os = "ios")]\n{firma} {{\n    {cuerpo}\n}}\n\n#[cfg(target_os = "android")]\n{nuevo}\n')

ios('pub(crate) async fn pick_file(_title: &str, _kind: &str, _extensions: &[&str]) -> Option<PathBuf>', 'None',
'''pub(crate) async fn pick_file(_title: &str, _kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    let modo = if extensions.contains(&"png") { 0 } else { 3 };
    let rutas = crate::shell::android_volume::elegir(modo).await.ok()?;
    rutas.lines().next().map(PathBuf::from)
}''')
ios('pub(crate) async fn pick_files(_title: &str, _kind: &str, _extensions: &[&str]) -> Vec<PathBuf>', 'Vec::new()',
'''pub(crate) async fn pick_files(_title: &str, _kind: &str, _extensions: &[&str]) -> Vec<PathBuf> {
    let rutas = crate::shell::android_volume::elegir(1).await.unwrap_or_default();
    rutas.lines().map(PathBuf::from).collect()
}''')
ios('pub(crate) async fn pick_folder(_title: &str) -> Option<PathBuf>', 'None',
'''pub(crate) async fn pick_folder(_title: &str) -> Option<PathBuf> {
    let rutas = crate::shell::android_volume::elegir(2).await.ok()?;
    rutas.lines().next().map(PathBuf::from)
}

// pide el permiso para leer la música, si todavía no está dado
#[cfg(target_os = "android")]
pub(crate) async fn permiso_musica() -> bool {
    crate::shell::android_volume::elegir(4).await.is_ok_and(|r| r == "ok")
}''')

# ---------- música local ----------
B = "native/src/backend.rs"
for arma in ["PickMusicFolder", "ScanOsLocal", "RescanLocal"]:
    cambiar(B, f"Request::{arma} => {{\n", f'''Request::{arma} => {{
                                    #[cfg(target_os = "android")]
                                    crate::system::permiso_musica().await;
''')
L = "core/src/local/mod.rs"
cambiar(L, '#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]',
'''#[cfg(target_os = "android")]
    {
        roots.push(PathBuf::from("/storage/emulated/0"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows", target_os = "android")))]''')
cambiar(L, 'if skip_os_dir(&name_s) ||', 'if (cfg!(target_os = "android") && name_s == "Android") || skip_os_dir(&name_s) ||')

# ---------- Mi personaje ----------
P = "native/src/shell/settings.rs"
for boton, quien, es in [("pick_dancer", "dancer", "true"), ("pick_chibi", "chibi", "false")]:
    cambiar(P, f'''    if ui.clicked({boton}) {{
        if let Some(p) = pick_file(''', f'''    #[cfg(target_os = "android")]
    {{
        if ui.clicked({boton}) {{
            super::android_volume::elegir_personaje({es});
        }}
    }}
    if !cfg!(target_os = "android") && ui.clicked({boton}) {{
        if let Some(p) = pick_file(''')
# los cambios se ven al momento, sin reiniciar
cambiar(P, 'shell.toast("GIF quitado. Reinicia la app para aplicar.".into());', 'super::skin::recargar();\n        shell.toast("GIF quitado.".into());')
cambiar(P, 'shell.toast("Foto quitada. Reinicia la app para aplicar.".into());', 'super::skin::recargar();\n        shell.toast("Foto quitada.".into());')
cambiar(P, 'shell.toast("Guardado. Reinicia la app para ver el personaje.".into());', 'super::skin::recargar();\n            shell.toast("Guardado.".into());')

K = "native/src/shell/skin.rs"
cambiar(K, "impl SkinArt {\n", '''static RECARGAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// vuelve a leer las imágenes de "Mi personaje" en el siguiente fotograma
pub(crate) fn recargar() {
    RECARGAR.store(true, std::sync::atomic::Ordering::SeqCst);
}

impl SkinArt {
''')
cambiar(K, "        if self.small.as_ref().is_some_and(|s| s.skin != skin) {", '''        let otra = RECARGAR.swap(false, std::sync::atomic::Ordering::SeqCst);
        if self.small.as_ref().is_some_and(|s| otra || s.skin != skin) {''')
cambiar(K, "if !dancer_on || self.big.as_ref().is_some_and(|b| b.skin != skin) {", "if !dancer_on || self.big.as_ref().is_some_and(|b| otra || b.skin != skin) {")
cambiar(K, "if !dancer_on || self.pending.as_ref().is_some_and(|(s, _)| *s != skin) {", "if !dancer_on || self.pending.as_ref().is_some_and(|(s, _)| otra || *s != skin) {")
# vista previa dentro de "Mi personaje", para ver el cambio al momento
cambiar(K, "// la miniatura para la letra:", '''// el muñeco ya cargado, para la vista previa de Ajustes
pub(crate) fn previa(scene: &mut Scene, area: Rect, t: f32) {
    if let Some(dancer) = MINI.with(Cell::get) {
        draw_figure(scene, dancer, t, area, 1.0);
    }
}

// la miniatura para la letra:''')
cambiar(P, "    // abrir selector de archivos nativo\n", '''    // al elegir un GIF se enciende el baile, si estaba apagado
    if ui.clicked(pick_dancer) && !pref_bool(&shell.settings, &["appearance", "dancer"], true) {
        set_pref(&mut shell.settings, &["appearance", "dancer"], json!(true));
        *_dirty = true;
    }
    let reloj = ui.time();
    ui.keep_moving();
    let vista_gif = paint(move |p: &mut Painter<'_>, r: Rect| super::skin::previa(p.scene, r, reloj)).size(96.0, 96.0);
    let cara = super::skin::knob();
    let vista_foto = paint(move |p: &mut Painter<'_>, r: Rect| {
        if let Some(img) = cara {
            p.scene.image(img, r, r.w * 0.5, 1.0);
        }
    })
    .size(64.0, 64.0);

    // abrir selector de archivos nativo
''')
cambiar(P, '''        .child(df)''', '''        .child(vista_gif)
        .child(df)''')
cambiar(P, '''        .child(cf)''', '''        .child(vista_foto)
        .child(cf)''')
print("archivos.py: selector de archivos y música local listos")
