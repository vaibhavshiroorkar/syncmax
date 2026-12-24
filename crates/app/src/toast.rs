//! Windows notifications (G5). The app is not a packaged one, so Windows
//! needs to be told once, in the user's registry, what name and icon go
//! with its notifications.

use std::path::Path;

use crate::{Error, Result};

/// The name Windows files Syncmax's notifications under.
#[cfg(windows)]
const APP_ID: &str = "dev.syncmax.syncmax";

/// Show a notification; one with the same `tag` is replaced. `on_click`
/// runs, on a thread of Windows, if the user clicks it while this process
/// lives. `icon` is an image file.
#[cfg(windows)]
pub fn show_toast(
    title: &str,
    text: &str,
    tag: &str,
    icon: &Path,
    on_click: impl Fn() + Send + 'static,
) -> Result<()> {
    register(&format!(r"Software\Classes\AppUserModelId\{APP_ID}"), icon)?;
    show(title, text, tag, on_click)
        .map_err(|e| Error::State(format!("Windows notification: {}", e.message())))
}

#[cfg(windows)]
fn show(
    title: &str,
    text: &str,
    tag: &str,
    on_click: impl Fn() + Send + 'static,
) -> windows::core::Result<()> {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        ToastNotification, ToastNotificationManager, ToastTemplateType,
    };
    use windows::core::HSTRING;

    /// The last toast of each tag. A dropped one no longer reports clicks.
    static SHOWN: Mutex<BTreeMap<String, ToastNotification>> = Mutex::new(BTreeMap::new());

    let xml = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
    let lines = xml.GetElementsByTagName(&HSTRING::from("text"))?;
    for (i, s) in [title, text].into_iter().enumerate() {
        // As a text node, so a folder name cannot add markup.
        let node = xml.CreateTextNode(&HSTRING::from(s))?;
        lines.Item(i as u32)?.AppendChild(&node)?;
    }
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetTag(&HSTRING::from(tag))?;
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        on_click();
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
    SHOWN
        .lock()
        .expect("toasts lock")
        .insert(tag.to_string(), toast);
    Ok(())
}

/// The name and icon under `key`, written only if they changed.
#[cfg(windows)]
fn register(key: &str, icon: &Path) -> Result<()> {
    let fail = |e: windows_result::Error| {
        Error::State(format!("Windows registry, {key}: {}", e.message()))
    };
    let k = windows_registry::CURRENT_USER.create(key).map_err(fail)?;
    for (name, value) in [
        ("DisplayName", "Syncmax".to_string()),
        ("IconUri", icon.display().to_string()),
    ] {
        if k.get_string(name).ok().as_ref() != Some(&value) {
            k.set_string(name, &value).map_err(fail)?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn show_toast(
    _title: &str,
    _text: &str,
    _tag: &str,
    _icon: &Path,
    _on_click: impl Fn() + Send + 'static,
) -> Result<()> {
    Err(Error::State(
        "Windows notifications are for Windows only".into(),
    ))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_name_and_icon_are_registered_under_the_key_given() {
        // A key of the test's own, never the app's.
        let key = format!(r"Software\SyncmaxTest\toast-{}", std::process::id());
        for icon in [r"C:\Apps\a.ico", r"C:\Apps\b.ico"] {
            register(&key, Path::new(icon)).unwrap();
            let k = windows_registry::CURRENT_USER.open(&key).unwrap();
            assert_eq!(k.get_string("DisplayName").unwrap(), "Syncmax");
            assert_eq!(k.get_string("IconUri").unwrap(), icon);
        }
        windows_registry::CURRENT_USER.remove_tree(&key).unwrap();
    }

    /// By hand: `cargo test -p syncmax-app --lib real_toast -- --ignored
    /// --nocapture`, then click the notification within 20 seconds.
    #[test]
    #[ignore = "shows a real notification"]
    fn a_real_toast_shows_and_reports_its_click() {
        let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/icon/icon-256.png");
        let icon = icon.canonicalize().unwrap();
        let icon = icon.to_str().unwrap().trim_start_matches(r"\\?\");
        let (tx, rx) = std::sync::mpsc::channel();
        show_toast(
            "Syncmax test: <b>Notes</b> & more",
            "This is a test. Click it.",
            "test",
            Path::new(icon),
            move || {
                let _ = tx.send(());
            },
        )
        .unwrap();
        println!(
            "shown; clicked: {}",
            rx.recv_timeout(std::time::Duration::from_secs(20)).is_ok()
        );
    }
}
