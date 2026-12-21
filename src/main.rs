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
fn import(html: &str, m: &mut Marks) {
    let doc = scraper::Html::parse_document(html);
    for a in doc.select(&scraper::Selector::parse("a[href]").unwrap()) {
        let u = a.attr("href").unwrap();
        if http(u) {
            m.entry(u.into())
                .or_insert_with(|| a.text().collect::<String>());
        }
    }
}
enum Msg {
    Command(String),
    Page(usize, String),
    Open(String),
}
fn main() {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("swagabrowser");
    let ext = root.join("Extensions");
    fs::create_dir_all(&ext).unwrap();
    let file = root.join("bookmarks.json");
    let mut marks: Marks = fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let ev = EventLoopBuilder::<Msg>::with_user_event().build();
    use tao::platform::windows::IconExtWindows;
    let win = WindowBuilder::new()
        .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        .with_title("swagabrowser")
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
        .with_html(include_str!("ui.html"))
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
    let mut seq = 0usize;
    ev.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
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
                let _ = ui.evaluate_script(&format!("page({id},{})", json!(url)));
                return;
            }
            Event::UserEvent(Msg::Open(u)) if http(&u) => open = Some(u),
            Event::UserEvent(Msg::Command(s)) => {
                let (cmd, arg) = s.split_once(' ').unwrap_or((&s, ""));
                let tab = tabs.get(&active);
                match cmd {
                    "go" => {
                        let u = address(arg);
                        if let Some(t) = tab {
                            let _ = t.load_url(&u);
                        } else {
                            open = Some(u)
                        }
                    }
                    "home" => active = 0,
                    "switch" => active = arg.parse().unwrap_or(0),
                    "close" => {
                        let id = arg.parse().unwrap_or(0);
                        tabs.remove(&id);
                        if active == id {
                            active = tabs
                                .range(id..)
                                .next()
                                .or_else(|| tabs.last_key_value())
                                .map_or(0, |(&k, _)| k);
                        }
                    }
                    "back" | "forward" => {
                        if let Some(t) = tab {
                            let _ = t.evaluate_script(&format!("history.{cmd}()"));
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
                        } else if fs::write(&file, json!(marks).to_string()).is_err() {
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
            let t = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_browser_extensions_enabled(true)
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
                .build_as_child(&win)
                .unwrap();
            tabs.insert(id, t);
            active = id;
            let _ = ui.evaluate_script(&format!("page({id},{})", json!(u)));
        }
        let size = win.inner_size().to_logical::<f64>(win.scale_factor());
        let rect = |y: f64, h: f64| Rect {
            position: wry::dpi::LogicalPosition::new(0., y).into(),
            size: wry::dpi::LogicalSize::new(size.width, h.max(1.)).into(),
        };
        let _ = ui.set_bounds(rect(0., if active == 0 { size.height } else { 84. }));
        for (&id, t) in &tabs {
            let _ = t.set_visible(id == active);
            if id == active {
                let _ = t.set_bounds(rect(84., size.height - 84.));
            }
        }
        let _ = ui.evaluate_script(&format!(
            "render({active},{})",
            json!(tabs.keys().collect::<Vec<_>>())
        ));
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
