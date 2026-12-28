// SwiftTube: un aviso del sistema cuando empieza una canción nueva y la ventana no se ve (minimizada,
// oculta en la bandeja o tapada por otra ventana), para que sepas qué está sonando sin tener que
// volver a abrir la app. Cada aviso se manda desde su propio hilo de corta duración, igual que mpris
// mantiene su conexión de d-bus fuera del hilo que dibuja la ventana.

#[cfg(target_os = "linux")]
pub(crate) fn song_changed(title: &str, subtitle: &str) {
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
pub(crate) fn song_changed(title: &str, subtitle: &str) {
    use tauri_winrt_notification::{Duration, Toast};

    let title = title.to_string();
    let subtitle = subtitle.to_string();
    let _ = std::thread::Builder::new().name("mochy-notify".into()).spawn(move || {
        // sin AppUserModelID propio todavía, así que usa el mismo recurso que notify-rust para estos casos
        let _ = Toast::new(Toast::POWERSHELL_APP_ID).title(&title).text1(&subtitle).duration(Duration::Short).sound(None).show();
    });
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub(crate) fn song_changed(_title: &str, _subtitle: &str) {}
