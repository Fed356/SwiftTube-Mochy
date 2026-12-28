// SwiftTube: un aviso del sistema cuando empieza una canción nueva y la ventana no se ve (minimizada,
// oculta en la bandeja o tapada por otra ventana), para que sepas qué está sonando sin tener que
// volver a abrir la app. Cada aviso se manda desde su propio hilo de corta duración, igual que mpris
// mantiene su conexión de d-bus fuera del hilo que dibuja la ventana.

#[cfg(target_os = "linux")]
pub(crate) fn song_changed(title: &str, subtitle: &str, _cover: &str) {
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
fn save_cover(url: &str) -> Option<std::path::PathBuf> {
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
    let path = dir.join("caratula.png");
    image::load_from_memory(&bytes).ok()?.save(&path).ok()?;
    Some(path)
}

// los iconos de los botones tienen que estar en disco, igual que la carátula
#[cfg(target_os = "windows")]
fn save_button_icon(name: &str, bytes: &[u8]) -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("SwiftTube");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

// el aviso se arma a mano porque la librería anterior no permite botones con icono
#[cfg(target_os = "windows")]
fn show_toast(title: &str, subtitle: &str, cover: Option<std::path::PathBuf>) -> windows::core::Result<()> {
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
        binding.AppendChild(&element("image", &[("placement", "hero"), ("src", &file(&path))])?)?;
    }
    for line in [title, subtitle] {
        let text = element("text", &[])?;
        text.SetInnerText(&HSTRING::from(line))?;
        binding.AppendChild(&text)?;
    }
    visual.AppendChild(&binding)?;
    toast.AppendChild(&visual)?;
    toast.AppendChild(&element("audio", &[("silent", "true")])?)?;

    // los controles van debajo del texto, en la parte gris, solo con icono
    let actions = element("actions", &[])?;
    let buttons: [(&str, &str, &[u8]); 3] = [
        ("anterior", "icono-anterior.png", include_bytes!("icono-anterior.png")),
        ("pausa", "icono-pausa.png", include_bytes!("icono-pausa.png")),
        ("siguiente", "icono-siguiente.png", include_bytes!("icono-siguiente.png")),
    ];
    for (action, name, bytes) in buttons {
        let icon = save_button_icon(name, bytes).map(|p| file(&p));
        // si el icono no se pudo guardar, el botón sale con su nombre
        let (content, uri) = match &icon {
            Some(uri) => ("", uri.as_str()),
            None => (action, ""),
        };
        actions.AppendChild(&element("action", &[("content", content), ("imageUri", uri), ("arguments", action)])?)?;
    }
    toast.AppendChild(&actions)?;
    doc.AppendChild(&toast)?;

    let notification = ToastNotification::CreateToastNotification(&doc)?;
    notification.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(|_, args| {
        use crate::media_keys::{push, MediaKey};
        let args: &Option<IInspectable> = &args;
        let action = args
            .as_ref()
            .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
            .and_then(|a| a.Arguments().ok())
            .map(|a| a.to_string());
        match action.as_deref() {
            Some("anterior") => push(MediaKey::Previous),
            Some("pausa") => push(MediaKey::NoticePlayPause),
            Some("siguiente") => push(MediaKey::Next),
            _ => {}
        }
        Ok(())
    }))?;

    let app_id = HSTRING::from(APP_ID);
    // se borran los avisos anteriores para que en la bandeja quede solo el último
    if let Ok(history) = ToastNotificationManager::History() {
        let _ = history.ClearWithId(&app_id);
    }
    ToastNotificationManager::CreateToastNotifierWithId(&app_id)?.Show(&notification)?;
    std::thread::sleep(std::time::Duration::from_millis(10));
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn song_changed(title: &str, subtitle: &str, cover: &str) {
    let title = title.to_string();
    let subtitle = subtitle.to_string();
    let cover = cover.to_string();
    let _ = std::thread::Builder::new().name("mochy-notify".into()).spawn(move || {
        register_app();
        // la carátula va arriba, a lo ancho; si no se puede obtener, el aviso sale solo con el texto
        let _ = show_toast(&title, &subtitle, save_cover(&cover));
    });
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub(crate) fn song_changed(_title: &str, _subtitle: &str, _cover: &str) {}
