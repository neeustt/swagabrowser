use super::*;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use windows::core::{PWSTR, w};
pub fn blocked(url: &str) -> bool {
    const DOMAINS: &[&str] = &[
        "doubleclick.net",
        "googleadservices.com",
        "googlesyndication.com",
        "google-analytics.com",
        "googletagmanager.com",
        "adservice.google.com",
        "adsystem.com",
        "amazon-adsystem.com",
        "adnxs.com",
        "adsrvr.org",
        "scorecardresearch.com",
        "hotjar.com",
        "clarity.ms",
        "mc.yandex.ru",
        "an.yandex.ru",
        "adfox.ru",
        "ads.yahoo.com",
        "taboola.com",
        "outbrain.com",
        "criteo.com",
        "criteo.net",
        "pixel.wp.com",
        "analytics.tiktok.com",
        "connect.facebook.net",
        "ads-twitter.com",
    ];
    Url::parse(url).ok().is_some_and(|u| {
        u.host_str().is_some_and(|h| {
            DOMAINS
                .iter()
                .any(|d| h == *d || h.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
        })
    })
}
pub fn shield(
    view: &WebView,
    on: Rc<Cell<bool>>,
    count: Rc<Cell<usize>>,
) -> windows::core::Result<()> {
    let env = view.environment();
    let web = view.webview();
    let handler =
        webview2_com::WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args.filter(|_| on.get()) {
                unsafe {
                    let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    args.ResourceContext(&mut kind)?;
                    if kind != COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                        let mut raw = PWSTR::null();
                        args.Request()?.Uri(&mut raw)?;
                        if blocked(&webview2_com::take_pwstr(raw)) {
                            let r = env.CreateWebResourceResponse(
                                None,
                                403,
                                w!("Blocked by Swaga Shield"),
                                w!("Cache-Control: no-store"),
                            )?;
                            args.SetResponse(&r)?;
                            count.set(count.get() + 1);
                        }
                    }
                }
            }
            Ok(())
        }));
    unsafe {
        web.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        let mut token = 0;
        web.add_WebResourceRequested(&handler, &mut token)
    }
}
pub fn suspend(view: &WebView, sleep: bool) {
    unsafe {
        if let Ok(v) = view.webview().cast::<ICoreWebView2_3>() {
            if sleep {
                let cb = webview2_com::TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                let _ = v.TrySuspend(&cb);
            } else {
                let _ = v.Resume();
            }
        }
    }
}
pub fn save(path: &Path, urls: &[String]) {
    if let Some(parent) = path.parent() {
        if let Ok(tmp) = tempfile::NamedTempFile::new_in(parent) {
            if fs::write(tmp.path(), json!(urls).to_string()).is_ok() {
                let _ = tmp.persist(path);
            }
        }
    }
}
pub fn profile(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
}
#[test]
fn filters() {
    assert!(blocked("https://ad.doubleclick.net/a"));
    assert!(!blocked("https://notdoubleclick.net/"));
    assert!(!blocked("https://example.com/?q=doubleclick.net"));
    assert!(!profile("../Default"));
    assert!(profile("Игры"))
}
