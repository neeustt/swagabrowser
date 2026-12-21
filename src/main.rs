#![windows_subsystem = "windows"]
use serde_json::json;
use std::{collections::BTreeMap, fs, path::PathBuf};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use url::Url;
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};
type Marks = BTreeMap<String, String>;
fn http(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
fn address(s: &str) -> String {
    let s = s.trim();
    if http(s) {
        return s.into();
    }
    let candidate = format!("https://{s}");
    if s.contains('.') && !s.contains(char::is_whitespace) && !s.contains("://") && http(&candidate)
    {
        return candidate;
    }
    let mut u = Url::parse("https://duckduckgo.com/").unwrap();
    u.query_pairs_mut().append_pair("q", s);
    u.into()
}
fn collect_links(value: &serde_json::Value, m: &mut Marks) {
    if let Some(u) = value["url"]
        .as_str()
        .or_else(|| value["uri"].as_str())
        .filter(|u| http(u))
    {
        let name = value["name"]
            .as_str()
            .or_else(|| value["title"].as_str())
            .unwrap_or(u);
        m.entry(u.into()).or_insert_with(|| name.into());
    }
    if let Some(roots) = value["roots"].as_object() {
        for folder in roots.values() {
            collect_links(folder, m);
        }
    }
    if let Some(children) = value["children"].as_array() {
        for child in children {
            collect_links(child, m);
        }
    }
}
fn import(html: &str, m: &mut Marks) {
    if html.trim_start().starts_with('{') {
        if let Ok(data) = serde_json::from_str(html) {
            collect_links(&data, m);
        }
        return;
    }
    let doc = scraper::Html::parse_document(html);
    for a in doc.select(&scraper::Selector::parse("a[href]").unwrap()) {
        let u = a.attr("href").unwrap();
        if http(u) {
            m.entry(u.into())
                .or_insert_with(|| a.text().collect::<String>());
        }
    }
}
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Interface;
use wry::WebViewExtWindows;
fn shortcuts(view: &WebView, proxy: tao::event_loop::EventLoopProxy<Msg>) {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    let handler =
        webview2_com::AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                unsafe {
                    let mut k = 0;
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                    a.KeyEventKind(&mut kind)?;
                    a.VirtualKey(&mut k)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                    {
                        return Ok(());
                    }
                    let ctrl = GetKeyState(17) < 0;
                    let shift = GetKeyState(16) < 0;
                    let alt = GetKeyState(18) < 0;
                    let action = match (ctrl, shift, alt, k) {
                        (true, true, false, 84) => "restore",
                        (true, true, false, 78) => "private",
                        (true, true, false, 46) => "panel data",
                        (true, false, false, 84) => "home",
                        (true, false, false, 87 | 115) => "close",
                        (true, false, false, 78) => "window",
                        (true, false, false, 76) => "address",
                        (true, false, false, 68) => "save",
                        (true, false, false, 72) => "panel history",
                        (true, false, false, 74) => "downloads",
                        (true, false, false, 80) => "print",
                        (true, false, false, 82) | (_, _, false, 116) => "reload",
                        (true, false, false, 9) => "next",
                        (true, true, false, 9) => "prev",
                        (true, _, false, 187 | 107) => "zoom +",
                        (true, _, false, 189 | 109) => "zoom -",
                        (true, false, false, 48) => "zoom reset",
                        (false, false, true, 37) => "back",
                        (false, false, true, 39) => "forward",
                        (false, false, false, 122) => "full",
                        (true, false, false, 49..=57) => {
                            a.SetHandled(true)?;
                            let _ = proxy.send_event(Msg::Command(format!("number {}", k - 49)));
                            return Ok(());
                        }
                        _ => return Ok(()),
                    };
                    a.SetHandled(true)?;
                    let _ = proxy.send_event(Msg::Command(action.into()));
                }
            }
            Ok(())
        }));
    unsafe {
        let mut token = 0;
        let _ = view
            .controller()
            .add_AcceleratorKeyPressed(&handler, &mut token);
    }
}
enum Msg {
    Command(String),
    Page(usize, String),
    Open(String),
}
fn main() {
    let private = std::env::args().any(|a| a == "--private");
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("swagabrowser");
    let root = if private {
        std::env::temp_dir().join(format!("swaga-private-{}", std::process::id()))
    } else {
        root
    };
    let ext = root.join("Extensions");
    fs::create_dir_all(&ext).unwrap();
    let file = root.join("bookmarks.json");
    let mut marks: Marks = (!private)
        .then(|| fs::read(&file))
        .transpose()
        .ok()
        .flatten()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let ev = EventLoopBuilder::<Msg>::with_user_event().build();
    use tao::platform::windows::IconExtWindows;
    let win = WindowBuilder::new()
        .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        .with_decorations(false)
        .with_title(if private {
            "swagabrowser · Приватное окно"
        } else {
            "swagabrowser"
        })
        .with_inner_size(LogicalSize::new(1150., 780.))
        .with_min_inner_size(LogicalSize::new(740., 420.))
        .build(&ev)
        .unwrap();
    let p = ev.create_proxy();
    let mut shell = WebContext::new(Some(root.join("Shell")));
    let ui = WebViewBuilder::new_with_web_context(&mut shell)
        .with_bounds(Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(win.inner_size().width, win.inner_size().height)
                .into(),
        })
        .with_html(
            include_str!("ui.html")
                .replace("/*THEME*/", include_str!("theme.css"))
                .replace("/*SETTINGS*/", include_str!("settings.js")),
        )
        .with_navigation_handler(|s| s == "about:blank" || s.starts_with("data:text/html"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |r| {
            let _ = p.send_event(Msg::Command(r.body().clone()));
        })
        .build_as_child(&win)
        .unwrap();
    let mut ctx = WebContext::new(Some(root.join("Web")));
    let proxy = ev.create_proxy();
    let mut tabs: BTreeMap<usize, WebView> = BTreeMap::new();
    let mut active = 0usize;
    shortcuts(&ui, proxy.clone());
    let settings = root.join("preferences.json");
    let mut prefs: serde_json::Value = fs::read(&settings)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| json!({}));
    let mut overlay = false;
    let mut closed = Vec::<String>::new();
    let mut scale = 1.0_f64;
    let mut split = 0;
    let hist = root.join("history.json");
    let mut history: Vec<String> = if private {
        vec![]
    } else {
        fs::read(&hist)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    };
    let mut seq = 0usize;
    ev.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
        let previous = active;
        let mut open = None;
        match e {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {}
            Event::UserEvent(Msg::Page(id, url)) => {
                if !private && tabs.contains_key(&id) && http(&url) && history.last() != Some(&url)
                {
                    history.push(url.clone());
                    if history.len() > 1000 {
                        history.remove(0);
                    }
                    let _ = fs::write(&hist, json!(history).to_string());
                }
                let _ = ui.evaluate_script(&format!("page({id},{})", json!(url)));
                return;
            }
            Event::UserEvent(Msg::Open(u)) if http(&u) => open = Some(u),
            Event::UserEvent(Msg::Command(s)) => {
                let (cmd, arg) = s.split_once(' ').unwrap_or((&s, ""));
                let tab = tabs.get(&active);
                if matches!(
                    cmd,
                    "go" | "home"
                        | "switch"
                        | "close"
                        | "restore"
                        | "next"
                        | "prev"
                        | "number"
                        | "dismiss"
                        | "split"
                ) {
                    overlay = false;
                    let _ = ui.evaluate_script("hide()");
                }
                match cmd {
                    "prefs" => {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) {
                            if v.is_object() {
                                prefs = v;
                                if !private {
                                    let _ = fs::write(&settings, prefs.to_string());
                                }
                                for t in tabs.values() {
                                    unsafe {
                                        if let Ok(s) = t
                                            .webview()
                                            .Settings()
                                            .and_then(|s| s.cast::<ICoreWebView2Settings4>())
                                        {
                                            let _ = s.SetIsPasswordAutosaveEnabled(
                                                !private
                                                    && prefs["password"].as_bool().unwrap_or(true),
                                            );
                                            let _ = s.SetIsGeneralAutofillEnabled(
                                                !private && prefs["fill"].as_bool().unwrap_or(true),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        return;
                    }
                    "resize" => {
                        use tao::window::ResizeDirection::*;
                        let _ = win.drag_resize_window(match arg {
                            "e" => East,
                            "w" => West,
                            "s" => South,
                            "n" => North,
                            "sw" => SouthWest,
                            "nw" => NorthWest,
                            "ne" => NorthEast,
                            _ => SouthEast,
                        });
                        return;
                    }
                    "find" => {
                        if let Some(t) = tab {
                            let _ = t.evaluate_script(&format!(
                                "window.find({},false,false,true)",
                                json!(arg)
                            ));
                        }
                        return;
                    }
                    "historyImport" if !private => {
                        let mut added = 0;
                        if let Ok(data) = serde_json::from_str::<serde_json::Value>(arg) {
                            if let Some(rows) = data["Browser History"].as_array() {
                                let mut links: Vec<_> = rows
                                    .iter()
                                    .filter_map(|row| {
                                        Some((
                                            row["time_usec"].as_i64().unwrap_or(0),
                                            row["url"].as_str().filter(|s| http(s))?,
                                        ))
                                    })
                                    .collect();
                                links.sort_by_key(|r| r.0);
                                for (_, url) in links
                                    .into_iter()
                                    .rev()
                                    .take(1000)
                                    .collect::<Vec<_>>()
                                    .into_iter()
                                    .rev()
                                {
                                    history.push(url.into());
                                    added += 1;
                                }
                                history.drain(..history.len().saturating_sub(1000));
                                if fs::write(&hist, json!(history).to_string()).is_err() {
                                    added = 0;
                                }
                            }
                        }
                        let _ = ui.evaluate_script(&format!(
                            "alert('Добавлено записей истории: {added}')"
                        ));
                        return;
                    }
                    "ready2" => {
                        let names = fs::read_dir(&ext)
                            .into_iter()
                            .flatten()
                            .flatten()
                            .filter_map(|d| {
                                let v: serde_json::Value = serde_json::from_slice(
                                    &fs::read(d.path().join("manifest.json")).ok()?,
                                )
                                .ok()?;
                                Some(v["name"].as_str()?.to_owned())
                            })
                            .collect::<Vec<_>>();
                        let _ = ui
                            .evaluate_script(&format!("init({private},{prefs},{})", json!(names)));
                        return;
                    }
                    "panel" => {
                        overlay = true;
                        let _ = ui.focus();
                        let _ = ui.evaluate_script(&format!(
                            "panel({},{},{scale})",
                            json!(arg),
                            json!(history)
                        ));
                    }
                    "dismiss" => {}
                    "address" => {
                        let _ = ui.focus();
                        let _ = ui.evaluate_script("bar.focus();bar.select()");
                        return;
                    }
                    "window" | "private" => {
                        if let Ok(exe) = std::env::current_exe() {
                            let mut c = std::process::Command::new(exe);
                            if cmd == "private" || private {
                                c.arg("--private");
                            }
                            let _ = c.spawn();
                        }
                        return;
                    }
                    "downloads" => {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg("shell:Downloads")
                            .spawn();
                        return;
                    }
                    "restore" => open = closed.pop(),
                    "split" => {
                        split = if split != 0 {
                            0
                        } else {
                            tabs.keys().copied().find(|&k| k != active).unwrap_or(0)
                        };
                    }
                    "next" | "prev" | "number" if !tabs.is_empty() => {
                        let keys = tabs.keys().copied().collect::<Vec<_>>();
                        let n = keys.len();
                        let pos = keys.iter().position(|&k| k == active);
                        active = match cmd {
                            "number" => {
                                let i = arg.parse().unwrap_or(0usize);
                                if i == 8 {
                                    keys[n - 1]
                                } else {
                                    *keys.get(i).unwrap_or(&active)
                                }
                            }
                            "prev" => keys[(pos.unwrap_or(0) + n - 1) % n],
                            _ => keys[pos.map_or(0, |p| (p + 1) % n)],
                        };
                    }
                    "print" => {
                        if let Some(t) = tab {
                            let _ = t.print();
                        }
                        return;
                    }
                    "zoom" => {
                        scale = match arg {
                            "+" => scale + 0.1,
                            "-" => scale - 0.1,
                            _ => 1.0,
                        }
                        .clamp(0.3, 3.0);
                        for t in tabs.values() {
                            let _ = t.zoom(scale);
                        }
                        let _ = ui.evaluate_script(&format!("percent({scale})"));
                        return;
                    }
                    "full" => {
                        win.set_fullscreen(if win.fullscreen().is_some() {
                            None
                        } else {
                            Some(tao::window::Fullscreen::Borderless(None))
                        });
                        return;
                    }
                    "clear" => {
                        history.clear();
                        closed.clear();
                        if !private {
                            let _ = fs::write(&hist, "[]");
                        }
                        if let Some(t) = tabs.values().next() {
                            let _ = t.clear_all_browsing_data();
                        }
                        return;
                    }
                    "quit" => {
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    "min" => {
                        win.set_minimized(true);
                        return;
                    }
                    "max" => {
                        win.set_maximized(!win.is_maximized());
                        return;
                    }
                    "drag" => {
                        let _ = win.drag_window();
                        return;
                    }
                    "go" => {
                        let mut u = address(arg);
                        if u.starts_with("https://duckduckgo.com/?q=") && !http(arg) {
                            if let Some(engine) = prefs["engine"].as_str() {
                                let dest = match engine {
                                    "Google" => "https://www.google.com/search?q=",
                                    "Bing" => "https://www.bing.com/search?q=",
                                    _ => "https://duckduckgo.com/?q=",
                                };
                                u = u.replacen("https://duckduckgo.com/?q=", dest, 1);
                            }
                        }
                        if let Some(t) = tab {
                            let _ = t.load_url(&u);
                        } else {
                            open = Some(u)
                        }
                    }
                    "home" => {
                        active = 0;
                        let _ = ui.focus();
                        let _ = ui.evaluate_script("query.focus();query.select()");
                    }
                    "switch" => {
                        let id = arg.parse().unwrap_or(0);
                        if tabs.contains_key(&id) {
                            active = id;
                        }
                    }
                    "close" => {
                        let id = arg.parse().unwrap_or(active);
                        if let Some(u) =
                            tabs.get(&id).and_then(|t| t.url().ok()).filter(|u| http(u))
                        {
                            closed.push(u);
                            if closed.len() > 25 {
                                closed.remove(0);
                            }
                        }
                        tabs.remove(&id);
                        if active == id {
                            let _ = ui.focus();
                            active = tabs
                                .range(id..)
                                .next()
                                .or_else(|| tabs.last_key_value())
                                .map_or(0, |(&k, _)| k);
                        }
                    }
                    "back" | "forward" => {
                        if let Some(t) = tab {
                            unsafe {
                                let web = t.webview();
                                let _ = if cmd == "back" {
                                    web.GoBack()
                                } else {
                                    web.GoForward()
                                };
                            }
                        }
                        return;
                    }
                    "reload" => {
                        if let Some(t) = tab {
                            let _ = t.reload();
                        }
                        return;
                    }
                    "ext" => {
                        let _ = std::process::Command::new("explorer.exe").arg(&ext).spawn();
                        return;
                    }
                    "ready" | "save" | "import" | "remove" => {
                        let n = marks.len();
                        if cmd == "import" {
                            import(arg, &mut marks);
                        }
                        if cmd == "remove" {
                            marks.remove(arg);
                        }
                        if cmd == "save" {
                            if let Some(u) = tab.and_then(|t| t.url().ok()).filter(|u| http(u)) {
                                marks.insert(u.clone(), u);
                            }
                        }
                        let status = if cmd == "ready" {
                            String::new()
                        } else if !private && fs::write(&file, json!(marks).to_string()).is_err() {
                            "Ошибка записи".into()
                        } else if cmd == "import" {
                            format!("Добавлено ссылок — {}", marks.len() - n)
                        } else {
                            "Готово".into()
                        };
                        let _ = ui.evaluate_script(&format!(
                            "bookmarks({}, {})",
                            json!(marks),
                            json!(status)
                        ));
                    }
                    _ => return,
                }
            }
            _ => return,
        }
        if let Some(u) = open {
            seq += 1;
            let id = seq;
            let p = proxy.clone();
            let q = proxy.clone();
            let result = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_incognito(private)
                .with_general_autofill_enabled(!private && prefs["fill"].as_bool().unwrap_or(true))
                .with_browser_accelerator_keys(true)
                .with_browser_extensions_enabled(!private)
                .with_extensions_path(&ext)
                .with_navigation_handler(|s| http(&s) || s == "about:blank")
                .with_new_window_req_handler(move |s, _| {
                    let _ = q.send_event(Msg::Open(s));
                    NewWindowResponse::Deny
                })
                .with_on_page_load_handler(move |_, s| {
                    let _ = p.send_event(Msg::Page(id, s));
                })
                .with_url(&u)
                .build_as_child(&win);
            let Ok(t) = result else {
                let _ = ui.evaluate_script("alert('Не удалось открыть вкладку WebView2')");
                return;
            };
            shortcuts(&t, proxy.clone());
            let _ = t.zoom(scale);
            unsafe {
                if let Ok(settings) = t
                    .webview()
                    .Settings()
                    .and_then(|s| s.cast::<ICoreWebView2Settings4>())
                {
                    let _ = settings.SetIsPasswordAutosaveEnabled(
                        !private && prefs["password"].as_bool().unwrap_or(true),
                    );
                }
            }
            tabs.insert(id, t);
            overlay = false;
            let _ = ui.evaluate_script("hide()");
            active = id;
            let _ = ui.evaluate_script(&format!("page({id},{})", json!(u)));
        }
        let size = win.inner_size().to_logical::<f64>(win.scale_factor());
        let rect = |y: f64, h: f64| Rect {
            position: wry::dpi::LogicalPosition::new(0., y).into(),
            size: wry::dpi::LogicalSize::new(size.width, h.max(1.)).into(),
        };
        if !tabs.contains_key(&split) || active == split || active == 0 {
            split = 0;
        }
        let _ = ui.set_bounds(rect(0., size.height));
        for (&id, t) in &tabs {
            let _ = t.set_visible(!overlay && (id == active || id == split));
            if id == active || id == split {
                let mut bounds = rect(42., size.height - 42.);
                if split != 0 {
                    let w = size.width / 2.;
                    bounds.position =
                        wry::dpi::LogicalPosition::new(if id == active { 0. } else { w }, 42.)
                            .into();
                    bounds.size = wry::dpi::LogicalSize::new(w, (size.height - 42.).max(1.)).into();
                }
                if !win.is_maximized() && win.fullscreen().is_none() {
                    let w = if split == 0 {
                        size.width
                    } else {
                        size.width / 2.
                    };
                    bounds.position =
                        wry::dpi::LogicalPosition::new(if id == active { 4. } else { w + 4. }, 42.)
                            .into();
                    bounds.size =
                        wry::dpi::LogicalSize::new((w - 8.).max(1.), (size.height - 46.).max(1.))
                            .into();
                }
                let _ = t.set_bounds(bounds);
            }
        }
        let _ = ui.evaluate_script(&format!(
            "render({active},{},{split})",
            json!(tabs.keys().collect::<Vec<_>>())
        ));
        if previous != active && !overlay {
            if let Some(view) = tabs.get(&active) {
                let _ = view.focus();
            } else {
                let _ = ui.focus();
            }
        }
    });
}
#[test]
fn links() {
    let mut m = Marks::new();
    import(
        r#"<A HREF="https://a.org">A &amp; B</A><a href="javascript:x">bad</a>"#,
        &mut m,
    );
    assert_eq!(m.len(), 1);
    assert_eq!(m["https://a.org"], "A & B");
}
#[test]
fn routes() {
    assert_eq!(address("rust-lang.org"), "https://rust-lang.org");
    assert!(address("a & b").ends_with("a+%26+b"));
    assert!(!http("file:///C:/test"));
}
#[test]
fn json_bookmarks() {
    let mut m = Marks::new();
    import(
        r#"{"roots":{"bookmark_bar":{"children":[{"url":"https://example.com","name":"First"},{"url":"file:///local"}]}}}"#,
        &mut m,
    );
    import(
        r#"{"children":[{"uri":"https://example.com","title":"Duplicate"},{"uri":"https://example.org","title":"Second"}]}"#,
        &mut m,
    );
    assert_eq!(m.len(), 2);
    assert_eq!(m["https://example.com"], "First");
}
