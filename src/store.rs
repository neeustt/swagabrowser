use base64::Engine;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Cursor, Read},
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
};
use tempfile::TempDir;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Package {
    pub folder: TempDir,
    pub details: Value,
    pub id: String,
}
fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c))
}
pub fn listing(link: &str) -> Option<String> {
    let u = url::Url::parse(link).ok()?;
    if u.scheme() != "https"
        || u.host_str() != Some("chromewebstore.google.com")
        || !u.path().starts_with("/detail/")
    {
        return None;
    }
    let id = u.path().trim_end_matches('/').rsplit('/').next()?;
    valid(id).then(|| id.to_owned())
}
pub fn download(root: &Path, id: &str) -> Result<Package> {
    if !valid(id) {
        return Err("Неверный ID".into());
    }
    let dir = tempfile::tempdir_in(root)?;
    let path = dir.path().join("package.crx");
    let ver = wry::webview_version().unwrap_or_else(|_| "145.0.0.0".into());
    let ver = ver.split_whitespace().next().unwrap_or("145.0.0.0");
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={ver}&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows")?)
        .join("System32/curl.exe");
    let status = Command::new(curl)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSL",
            "--max-filesize",
            "67108864",
            "--max-time",
            "90",
            &url,
            "-o",
        ])
        .arg(&path)
        .status()?;
    if !status.success() || path.metadata()?.len() > 67108864 {
        return Err("Магазин не вернул пакет (лимит 64 МБ)".into());
    }
    unpack(root, id, &fs::read(path)?)
}
fn unpack(root: &Path, id: &str, bytes: &[u8]) -> Result<Package> {
    let info = crx3::verify(
        bytes,
        &crx3::Policy::new().required_keys(&[crx3::WEBSTORE_PUBLISHER_KEY_HASH]),
    )
    .map_err(|_| "Не подтверждена подпись Chrome Web Store")?;
    if info.diff || info.id != id {
        return Err("ID или тип пакета не совпадает".into());
    }
    let folder = tempfile::tempdir_in(root)?;
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes[info.archive_offset as usize..]))?;
    if zip.len() > 10000 {
        return Err("Слишком много файлов".into());
    }
    let mut left = 256u64 * 1024 * 1024;
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        if f.is_symlink()
            || f.name().contains(['\\', ':'])
            || f.name().split('/').any(|s| {
                s.ends_with(['.', ' '])
                    || matches!(
                        s.split('.')
                            .next()
                            .unwrap_or("")
                            .to_ascii_uppercase()
                            .as_str(),
                        "CON" | "AUX" | "PRN" | "NUL"
                    )
                    || s.to_uppercase().starts_with("COM")
                        && s.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
                    || s.to_uppercase().starts_with("LPT")
                        && s.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
            })
        {
            return Err("Недопустимый путь".into());
        }
        let rel = f.enclosed_name().ok_or("Небезопасный путь")?;
        if rel.starts_with("_metadata") || f.is_dir() {
            continue;
        }
        let out = folder.path().join(rel);
        fs::create_dir_all(out.parent().ok_or("Путь")?)?;
        let mut file = fs::File::create_new(out)?;
        let n = io::copy(&mut f.take(left + 1), &mut file)?;
        left = left
            .checked_sub(n)
            .ok_or("Распакованный пакет больше 256 МБ")?;
    }
    let file = folder.path().join("manifest.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&file)?)?;
    if m["manifest_version"] != 3 {
        return Err("Поддерживаются только расширения Manifest V3".into());
    }
    m["key"] = json!(base64::engine::general_purpose::STANDARD.encode(info.public_key));
    fs::write(file, serde_json::to_vec(&m)?)?;
    let matches = m["content_scripts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| s["matches"].clone())
        .collect::<Vec<_>>();
    let details = json!({"name":m["name"],"id":id,"version":m["version"],"permissions":m["permissions"],"sites":m["host_permissions"],"scripts":matches,"optional":m["optional_permissions"],"optional_hosts":m["optional_host_permissions"]});
    Ok(Package {
        folder,
        details,
        id: id.into(),
    })
}
#[test]
fn urls() {
    let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
    assert_eq!(
        listing(&format!(
            "https://chromewebstore.google.com/detail/dark-reader/{id}?hl=ru"
        ))
        .as_deref(),
        Some(id)
    );
    assert!(
        listing(&format!(
            "https://chromewebstore.google.com.invalid/detail/x/{id}"
        ))
        .is_none()
    );
    assert!(!valid("../bad"))
}
#[test]
#[ignore = "uses the live Chrome Web Store"]
fn signed_package() {
    let dir = tempfile::tempdir().unwrap();
    let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
    let pack = download(dir.path(), id).unwrap();
    assert!(pack.folder.path().join("manifest.json").is_file());
    println!("{}", pack.details);
    assert!(unpack(dir.path(), id, b"invalid").is_err());
}
use super::{ICoreWebView2_13, ICoreWebView2Profile7, Interface, Msg, WebViewExtWindows};
type Proxy = tao::event_loop::EventLoopProxy<Msg>;
fn profile(view: &wry::WebView) -> windows::core::Result<ICoreWebView2Profile7> {
    unsafe { view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}
pub fn install(view: &wry::WebView, p: Package, root: &Path, proxy: Proxy) -> Result<()> {
    let target = root.join("Store");
    fs::create_dir_all(&target)?;
    let path = target.join(&p.id);
    if path.exists() {
        return Err("Уже загружено. Сначала удалите установленную версию.".into());
    }
    fs::rename(p.folder.path(), &path)?;
    let hold = path.clone();
    let cb = webview2_com::ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
        move |result, ext| {
            let ok = result.is_ok() && ext.is_some();
            if !ok {
                let _ = fs::rename(&hold, hold.with_extension("failed"));
            }
            let _ = proxy.send_event(Msg::Notice(
                if ok {
                    "WebView2 подтвердил установку. Обновите открытые страницы."
                } else {
                    "WebView2 отклонил пакет. Проверьте совместимость расширения."
                }
                .into(),
            ));
            Ok(())
        },
    ));
    if let Err(e) = unsafe {
        profile(view)
            .and_then(|v| v.AddBrowserExtension(&windows::core::HSTRING::from(path.as_path()), &cb))
    } {
        let _ = fs::rename(&path, path.with_extension("failed"));
        return Err(e.into());
    }
    Ok(())
}
pub fn manage(
    view: &wry::WebView,
    remove: String,
    root: &Path,
    proxy: Proxy,
) -> windows::core::Result<()> {
    let store = root.join("Store");
    let cb = webview2_com::ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(
        move |_, list| {
            let mut items = vec![];
            if let Some(list) = list {
                unsafe {
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for i in 0..count {
                        let extension = list.GetValueAtIndex(i)?;
                        let mut raw = windows::core::PWSTR::null();
                        extension.Id(&mut raw)?;
                        let id = webview2_com::take_pwstr(raw);
                        extension.Name(&mut raw)?;
                        let name = webview2_com::take_pwstr(raw);
                        let mut enabled = windows::core::BOOL::default();
                        extension.IsEnabled(&mut enabled)?;
                        let managed = valid(&id) && store.join(&id).is_dir();
                        if managed && remove == id {
                            let path = store.join(&id);
                            let notify = proxy.clone();
                            let done = webview2_com::BrowserExtensionRemoveCompletedHandler::create(
                                Box::new(move |result| {
                                    let msg = if result.is_ok() {
                                        let _ = fs::rename(
                                            &path,
                                            path.with_extension(format!(
                                                "removed-{}",
                                                std::process::id()
                                            )),
                                        );
                                        "Расширение отключено и удалено из профиля"
                                    } else {
                                        "Не удалось удалить расширение"
                                    };
                                    let _ = notify.send_event(Msg::Notice(msg.into()));
                                    Ok(())
                                }),
                            );
                            extension.Remove(&done)?;
                            return Ok(());
                        }
                        items.push(json!({"id":id,"name":name,"managed":managed,"enabled":enabled.as_bool()}));
                    }
                }
            }
            let _ = proxy.send_event(Msg::Installed(json!(items)));
            Ok(())
        },
    ));
    unsafe { profile(view)?.GetBrowserExtensions(&cb) }
}
