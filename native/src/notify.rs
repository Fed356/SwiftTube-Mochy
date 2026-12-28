// SwiftTube: un aviso del sistema cuando empieza una canción nueva y la ventana no se ve (minimizada,
// oculta en la bandeja o tapada por otra ventana), para que sepas qué está sonando sin tener que
// volver a abrir la app. Cada aviso se manda desde su propio hilo de corta duración, igual que mpris
// mantiene su conexión de d-bus fuera del hilo que dibuja la ventana.

#[cfg(target_os = "linux")]
pub(crate) fn song_changed(title: &str, subtitle: &str, _cover: &str, popup: bool, _simple: bool) {
    // en Linux solo existe la ventanita; sin ella no hay nada que mostrar
    if !popup {
        return;
    }
    let title = title.to_string();
    let subtitle = subtitle.to_string();
    let _ = std::thread::Builder::new().name("mochy-notify".into()).spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        rt.block_on(async {
            use std::collections::HashMap;
            use zbus::zvariant::Value;

            let Ok(conn) = zbus::Connection::session().await else { return };
            // org.freedesktop.Notifications.Notify, llamado directo por d-bus: la misma conexión que ya
            // usa mpris, sin sumar otra librería solo para esto
            let _ = conn
                .call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "SwiftTube Mochy",
                        0u32,
                        "audio-x-generic",
                        title.as_str(),
                        subtitle.as_str(),
                        Vec::<&str>::new(),
                        HashMap::<&str, Value<'_>>::new(),
                        5000i32,
                    ),
                )
                .await;
        });
    });
}

#[cfg(target_os = "windows")]
const APP_ID: &str = "SwiftTube.Mochy";

// todos los avisos llevan la misma etiqueta y grupo: un aviso nuevo reemplaza al anterior en su lugar,
// en la ventanita y en el panel, en vez de borrarlo y apilar otro
#[cfg(target_os = "windows")]
const TOAST_TAG: &str = "cancion-actual";
#[cfg(target_os = "windows")]
const TOAST_GROUP: &str = "swifttube";

// el aviso tiene dos formas. Normal: carátula grande arriba a todo lo ancho y botones de texto (de altura normal).
// Simple: carátula pequeña junto al texto y botones con icono (windows los dibuja más altos y no deja cambiarlo)
// tamaño en píxeles de los iconos del modo simple (windows recomienda 16)
#[cfg(target_os = "windows")]
const BUTTON_ICON_PX: u32 = 16;

// la última posición y duración que llegaron del reproductor, para la barra de la ventanita (ver popup.rs)
#[cfg(target_os = "windows")]
static LATEST: std::sync::Mutex<(f64, f64)> = std::sync::Mutex::new((0.0, 0.0));

// cada aviso nuevo sube este contador; si cuando termina de bajar la carátula ya empezó otra canción, se descarta
#[cfg(target_os = "windows")]
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
// una canción nueva pide ventanita; si antes de mostrarse llega un refresco silencioso, la ventanita no se pierde
#[cfg(target_os = "windows")]
static POPUP_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// windows solo muestra el nombre "SwiftTube" si ese identificador está registrado para el usuario
#[cfg(target_os = "windows")]
fn register_app() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let key = format!(r"HKCU\Software\Classes\AppUserModelId\{APP_ID}");
        let _ = std::process::Command::new("reg")
            .args(["add", key.as_str(), "/v", "DisplayName", "/t", "REG_SZ", "/d", "SwiftTube", "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if let Some(icon) = save_icon() {
            let _ = std::process::Command::new("reg")
                .args(["add", key.as_str(), "/v", "IconUri", "/t", "REG_SZ", "/d"])
                .arg(icon)
                .arg("/f")
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    });
}

// el icono junto al nombre va en una carpeta que no se borra con los temporales
#[cfg(target_os = "windows")]
fn save_icon() -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("SwiftTube");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("aviso-nota.png");
    std::fs::write(&path, include_bytes!("aviso-nota.png")).ok()?;
    Some(path)
}

// el aviso solo acepta imágenes guardadas en disco, así que la carátula se baja y se guarda como png
#[cfg(target_os = "windows")]
fn save_cover(url: &str, generation: u64) -> Option<std::path::PathBuf> {
    let bytes = if url.starts_with("http") {
        // las carátulas de google vienen pequeñas: se pide una más grande
        let url = match url.rfind("=w") {
            Some(cut) if url.contains("googleusercontent.com") || url.contains("ggpht.com") => format!("{}=w544-h544-l90-rj", &url[..cut]),
            _ => url.to_string(),
        };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        rt.block_on(async {
            let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(5)).build().ok()?;
            let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
            response.bytes().await.ok().map(|b| b.to_vec())
        })?
    } else {
        std::fs::read(url.trim_start_matches("file://")).ok()?
    };
    let dir = std::env::temp_dir().join("swifttube-aviso");
    std::fs::create_dir_all(&dir).ok()?;
    // un archivo por aviso, para que el aviso viejo no cambie de carátula cuando se guarda la nueva
    let path = dir.join(format!("caratula-{generation}.png"));
    image::load_from_memory(&bytes).ok()?.save(&path).ok()?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let old = name.strip_prefix("caratula-").and_then(|n| n.strip_suffix(".png")).and_then(|n| n.parse::<u64>().ok());
            if old.is_some_and(|n| n + 3 <= generation) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Some(path)
}

// los iconos de los botones tienen que estar en disco, igual que la carátula
#[cfg(target_os = "windows")]
fn save_button_icon(name: &str, bytes: &[u8]) -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("SwiftTube");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(name);
    image::load_from_memory(bytes).ok()?.resize(BUTTON_ICON_PX, BUTTON_ICON_PX, image::imageops::FilterType::Lanczos3).save(&path).ok()?;
    Some(path)
}

// 83.4 segundos -> "01:23"
#[cfg(target_os = "windows")]
pub(crate) fn clock(secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 { secs as u64 } else { 0 };
    format!("{:02}:{:02}", total / 60, total % 60)
}

// lo que dice la barra del aviso: cuánto lleva (0 a 1), el total a la derecha y el tiempo actual abajo a la izquierda,
// como "01:20 ... 02:39" debajo de la línea en el reproductor de Android
#[cfg(target_os = "windows")]
fn progress_texts(position: f64, duration: f64) -> (String, String, String) {
    let value = if duration.is_finite() && duration > 0.0 { (position / duration).clamp(0.0, 1.0) } else { 0.0 };
    let total = if duration.is_finite() && duration > 0.0 { clock(duration) } else { "--:--".to_string() };
    (format!("{value:.3}"), total, clock(position))
}

// los datos que llenan la barra; el aviso nace con ellos y después se actualizan sin volver a mostrarlo
#[cfg(target_os = "windows")]
fn progress_data(position: f64, duration: f64) -> windows::core::Result<windows::UI::Notifications::NotificationData> {
    use windows::core::HSTRING;
    use windows::UI::Notifications::NotificationData;
    let data = NotificationData::new()?;
    let values = data.Values()?;
    let (value, total, status) = progress_texts(position, duration);
    values.Insert(&HSTRING::from("pv"), &HSTRING::from(value))?;
    values.Insert(&HSTRING::from("ptotal"), &HSTRING::from(total))?;
    values.Insert(&HSTRING::from("pstatus"), &HSTRING::from(status))?;
    Ok(data)
}

#[cfg(target_os = "windows")]
pub(crate) fn latest() -> (f64, f64) {
    LATEST.lock().map(|l| *l).unwrap_or((0.0, 0.0))
}

// la carátula en rgb, recortada para llenar ese tamaño
#[cfg(target_os = "windows")]
pub(crate) fn load_art(path: &std::path::Path, width: u32, height: u32) -> Option<Vec<u8>> {
    Some(image::open(path).ok()?.resize_to_fill(width, height, image::imageops::FilterType::Lanczos3).to_rgb8().into_raw())
}

// un icono incluido en la app, en rgba y del tamaño pedido
#[cfg(target_os = "windows")]
pub(crate) fn load_icon(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    Some(image::load_from_memory(bytes).ok()?.resize_exact(size, size, image::imageops::FilterType::Lanczos3).to_rgba8().into_raw())
}

// el aviso se arma a mano porque la librería anterior no permite botones con icono
#[cfg(target_os = "windows")]
fn show_toast(title: &str, subtitle: &str, cover: Option<std::path::PathBuf>, simple: bool, position: f64, duration: f64) -> windows::core::Result<()> {
    use windows::core::{IInspectable, Interface, HSTRING};
    use windows::Data::Xml::Dom::{XmlDocument, XmlElement};
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};

    let doc = XmlDocument::new()?;
    let element = |name: &str, attributes: &[(&str, &str)]| -> windows::core::Result<XmlElement> {
        let el = doc.CreateElement(&HSTRING::from(name))?;
        for (key, value) in attributes {
            el.SetAttribute(&HSTRING::from(*key), &HSTRING::from(*value))?;
        }
        Ok(el)
    };
    let file = |path: &std::path::Path| format!("file:///{}", path.display());

    let toast = element("toast", &[("duration", "short")])?;
    let visual = element("visual", &[])?;
    let binding = element("binding", &[("template", "ToastGeneric")])?;
    if let Some(path) = cover {
        binding.AppendChild(&element("image", &[("placement", if simple { "appLogoOverride" } else { "hero" }), ("src", &file(&path))])?)?;
    }
    for line in [title, subtitle] {
        let text = element("text", &[])?;
        text.SetInnerText(&HSTRING::from(line))?;
        binding.AppendChild(&text)?;
    }
    // la línea de progreso va entre el texto y los botones; sus valores se actualizan mientras suena
    binding.AppendChild(&element("progress", &[("value", "{pv}"), ("valueStringOverride", "{ptotal}"), ("status", "{pstatus}")])?)?;
    visual.AppendChild(&binding)?;
    toast.AppendChild(&visual)?;
    toast.AppendChild(&element("audio", &[("silent", "true")])?)?;

    // los controles van debajo del texto, en la parte gris, solo con icono
    let actions = element("actions", &[])?;
    let buttons: [(&str, &str, &str, &[u8]); 3] = [
        ("anterior", "Anterior", "icono-anterior.png", include_bytes!("icono-anterior.png")),
        ("pausa", "Pausa", "icono-pausa.png", include_bytes!("icono-pausa.png")),
        ("siguiente", "Siguiente", "icono-siguiente.png", include_bytes!("icono-siguiente.png")),
    ];
    for (action, label, name, bytes) in buttons {
        let icon = if simple { save_button_icon(name, bytes).map(|p| file(&p)) } else { None };
        // sin icono (o si no se pudo guardar), el botón sale con su texto
        let (content, uri) = match &icon {
            Some(uri) => ("", uri.as_str()),
            None => (label, ""),
        };
        actions.AppendChild(&element("action", &[("content", content), ("imageUri", uri), ("arguments", action)])?)?;
    }
    toast.AppendChild(&actions)?;
    doc.AppendChild(&toast)?;

    let notification = ToastNotification::CreateToastNotification(&doc)?;
    notification.SetData(&progress_data(position, duration)?)?;
    notification.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(|_, args| {
        use crate::media_keys::{push, MediaKey};
        let args: &Option<IInspectable> = &args;
        let action = args
            .as_ref()
            .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
            .and_then(|a| a.Arguments().ok())
            .map(|a| a.to_string());
        match action.as_deref() {
            Some("anterior") => push(MediaKey::NoticePrevious),
            Some("pausa") => push(MediaKey::NoticePlayPause),
            Some("siguiente") => push(MediaKey::NoticeNext),
            _ => {}
        }
        Ok(())
    }))?;

    // misma etiqueta y grupo que el aviso anterior: windows lo reemplaza en el panel en vez de apilar otro
    let _ = notification.SetTag(&HSTRING::from(TOAST_TAG));
    let _ = notification.SetGroup(&HSTRING::from(TOAST_GROUP));
    // este aviso solo va al panel: la ventanita del escritorio la dibuja la app (popup.rs)
    let _ = notification.SetSuppressPopup(true);

    let app_id = HSTRING::from(APP_ID);
    ToastNotificationManager::CreateToastNotifierWithId(&app_id)?.Show(&notification)?;
    std::thread::sleep(std::time::Duration::from_millis(10));
    Ok(())
}

#[cfg(target_os = "windows")]
fn post(title: &str, subtitle: &str, cover: &str, popup: bool, simple: bool, position: f64, duration: f64) {
    use std::sync::atomic::Ordering;
    if popup {
        POPUP_PENDING.store(true, Ordering::SeqCst);
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let title = title.to_string();
    let subtitle = subtitle.to_string();
    let cover = cover.to_string();
    let _ = std::thread::Builder::new().name("mochy-notify".into()).spawn(move || {
        register_app();
        // si no se puede obtener la carátula, el aviso sale solo con el texto
        let cover = save_cover(&cover, generation);
        // mientras se bajaba la carátula pudo empezar otra canción: este aviso ya quedó viejo y no se muestra
        if GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        let popup = POPUP_PENDING.swap(false, Ordering::SeqCst);
        let _ = show_toast(&title, &subtitle, cover.clone(), simple, position, duration);
        if popup {
            crate::popup::show(title, subtitle, cover, simple);
        }
    });
}

// una canción nueva: el aviso se actualiza en su lugar y salta como ventanita
#[cfg(target_os = "windows")]
pub(crate) fn song_changed(title: &str, subtitle: &str, cover: &str, popup: bool, simple: bool) {
    // la barra empieza en cero, sin arrastrar el tiempo de la canción anterior
    if let Ok(mut latest) = LATEST.lock() {
        *latest = (0.0, 0.0);
    }
    post(title, subtitle, cover, popup, simple, 0.0, 0.0);
}

// vuelve a poner el aviso en el panel sin ventanita, porque windows lo quita al pulsar uno de sus botones
#[cfg(target_os = "windows")]
pub(crate) fn refresh(title: &str, subtitle: &str, cover: &str, simple: bool, position: f64, duration: f64) {
    post(title, subtitle, cover, false, simple, position, duration);
}

// al cerrar la app, el aviso se quita del panel de notificaciones
#[cfg(target_os = "windows")]
pub(crate) fn clear() {
    use std::sync::atomic::Ordering;
    use windows::core::HSTRING;
    use windows::UI::Notifications::ToastNotificationManager;
    // un aviso que todavía se está preparando en otro hilo ya no debe aparecer
    GENERATION.fetch_add(1, Ordering::SeqCst);
    crate::popup::close();
    let _ = (|| -> windows::core::Result<()> {
        ToastNotificationManager::History()?.RemoveGroupedTagWithId(&HSTRING::from(TOAST_TAG), &HSTRING::from(TOAST_GROUP), &HSTRING::from(APP_ID))
    })();
}

// mueve la línea de progreso del aviso que ya está en el panel, como mucho una vez por segundo y desde un hilo aparte
#[cfg(target_os = "windows")]
pub(crate) fn progress(position: f64, duration: f64) {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{mpsc, Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::core::HSTRING;
    use windows::UI::Notifications::ToastNotificationManager;

    if let Ok(mut latest) = LATEST.lock() {
        *latest = (position, duration);
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    static SEQUENCE: AtomicU32 = AtomicU32::new(1);
    static WORKER: OnceLock<Option<mpsc::Sender<(f64, f64)>>> = OnceLock::new();

    if let Ok(mut last) = LAST.lock() {
        if last.is_some_and(|at| at.elapsed() < Duration::from_millis(950)) {
            return;
        }
        *last = Some(Instant::now());
    }
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(f64, f64)>();
        std::thread::Builder::new()
            .name("mochy-notify-progress".into())
            .spawn(move || {
                while let Ok(mut latest) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        latest = newer;
                    }
                    let _ = (|| -> windows::core::Result<()> {
                        let data = progress_data(latest.0, latest.1)?;
                        // windows ignora una actualización cuyo número no sea mayor que la anterior
                        data.SetSequenceNumber(SEQUENCE.fetch_add(1, Ordering::SeqCst))?;
                        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.UpdateWithTagAndGroup(&data, &HSTRING::from(TOAST_TAG), &HSTRING::from(TOAST_GROUP))?;
                        Ok(())
                    })();
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = tx {
        let _ = tx.send((position, duration));
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub(crate) fn song_changed(_title: &str, _subtitle: &str, _cover: &str, _popup: bool, _simple: bool) {}

#[cfg(not(target_os = "windows"))]
pub(crate) fn clear() {}
