#![windows_subsystem = "windows"]
mod extras;
mod features;
mod store;
mod vault;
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
                        (true, false, false, 75) => "panel palette",
                        (true, true, false, 84) => "restore",
                        (true, true, false, 78) => "private",
                        (true, true, false, 46) => "panel data",
                        (true, false, false, 84) => "home",
                        (true, false, false, 87 | 115) => "close",
                        (true, false, false, 78) => "window",
                        (true, false, false, 76) => "address",
                        (true, false, false, 68) => "save",
                        (true, false, false, 72) => "panel history",
                        (true, false, false, 74) => "panel downloads",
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
    Package(Result<store::Package, String>),
    Notice(String),
    Installed(serde_json::Value),
    Command(String),
    Page(usize, String),
    Open(String),
}
fn main() {
    let private = std::env::args().any(|a| a == "--private");
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("swagabrowser");
    let profile = std::env::args()
        .find_map(|s| {
            s.strip_prefix("--profile=")
                .filter(|s| features::profile(s))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "Default".into());
    let profile_dir = root.join("Profiles");
    let root = if profile == "Default" {
        root
    } else {
        root.join("Profiles").join(format!("p-{profile}"))
    };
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
    let initial = std::cell::Cell::new(true);
    let ui = WebViewBuilder::new_with_web_context(&mut shell)
        .with_bounds(Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(win.inner_size().width, win.inner_size().height)
                .into(),
        })
        .with_html(
            include_str!("ui.html")
                .replace(
                    "/*THEME*/",
                    concat!(include_str!("theme.css"), "\n", include_str!("extras.css")),
                )
                .replace(
                    "/*SETTINGS*/",
                    concat!(include_str!("settings.js"), "\n", include_str!("extras.js")),
                ),
        )
        .with_navigation_handler(move |s| {
            s == "about:blank" || (s.starts_with("data:text/html") && initial.replace(false))
        })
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
    let mut pending = None;
    let mut busy = false;
    let mut mini = None;
    let shield = std::rc::Rc::new(std::cell::Cell::new(
        prefs["shield"].as_bool().unwrap_or(true),
    ));
    let blocked = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let mut volumes = BTreeMap::<usize, u8>::new();
    let vault_path = root.join("vault.dpapi");
    let sessions = root.join("Sessions");
    let _ = fs::create_dir_all(&sessions);
    let mut recover = vec![];
    if !private {
        for entry in fs::read_dir(&sessions).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|s| s != "json") {
                continue;
            }
            if let Ok(lock) = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path.with_extension("lock"))
            {
                if lock.try_lock().is_ok() {
                    if let Ok(links) =
                        serde_json::from_slice::<Vec<String>>(&fs::read(&path).unwrap_or_default())
                    {
                        if links.iter().any(|u| http(u)) {
                            recover.push((path, links));
                        }
                    }
                }
            }
        }
    }
    let session = sessions.join(format!(
        "{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    ));
    let session_lock = fs::File::create(session.with_extension("lock")).ok();
    if let Some(lock) = &session_lock {
        let _ = lock.try_lock();
    }
    let mut extras = extras::Extras::new(&root, private, proxy.clone());
    let mut was_game = false;
    let mut last_snapshot = Vec::<String>::new();
    ev.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep=&session_lock;let previous = active;
        let mut open = None;
        match e {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let _=fs::remove_file(&session);let _=fs::remove_file(session.with_extension("lock"));*flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {}
            Event::UserEvent(Msg::Notice(msg))=>{let _=ui.evaluate_script(&format!("notifyUser({})",json!(msg)));return}
Event::UserEvent(Msg::Installed(data))=>{let _=ui.evaluate_script(&format!("installed({data})"));return}
Event::UserEvent(Msg::Package(result))=>{
 busy=false;
 match result{Ok(pkg)=>{let _=ui.evaluate_script(&format!("review({})",pkg.details));pending=Some(pkg);}
 Err(err)=>{let _=ui.evaluate_script(&format!("notifyUser({})",json!(err)));}}
 return
}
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
 if let (Some(t),Some(v))=(tabs.get(&id),volumes.get(&id)){let _=t.evaluate_script(&format!("document.querySelectorAll('video,audio').forEach(m=>m.volume={v}/100)"));}
            }
            Event::UserEvent(Msg::Open(u)) if http(&u) => open = Some(u),
            Event::UserEvent(Msg::Command(s)) => {
                let (cmd, arg) = s.split_once(' ').unwrap_or((&s, ""));
                if extras.command(cmd,arg,&tabs,active,&ui,&history,&marks){return}
let tab = tabs.get(&active);
let notify=|s:&str|{let _=ui.evaluate_script(&format!("notifyUser({})",json!(s)));};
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
                    "extraRefresh"=>{},
"overlay"=>{overlay=true;}
"downloadStore" if !private=>{
 if busy{notify("Пакет уже загружается");return}
 if tab.is_none(){notify("Сначала откройте любую страницу в обычной вкладке.");return}
 let Some(id)=(if arg.is_empty(){tab.and_then(|v|v.url().ok()).and_then(|u|store::listing(&u))}else{store::listing(arg)})else{notify("Откройте карточку расширения в Chrome Web Store");return};
 busy=true;pending=None;let dir=root.clone();let events=proxy.clone();
 std::thread::spawn(move||{let result=store::download(&dir,&id).map_err(|e|e.to_string());let _=events.send_event(Msg::Package(result));});return
}
"cancelStore"=>{pending=None;return}
"approveStore" if !private=>{
 if let (Some(t),Some(pkg))=(tab,pending.take()){
 if pkg.id!=arg{notify("Карточка изменилась. Повторите установку.");return}
 if let Err(e)=store::install(t,pkg,&root,proxy.clone()){notify(&e.to_string());}
 }return
}
"manageStore" if !private=>{
 if let Some(view)=tabs.values().next(){if store::manage(view,arg.into(),&root,proxy.clone()).is_err(){notify("WebView2 не поддерживает менеджер расширений")}}
 else{notify("Откройте сайт или магазин, чтобы загрузить профиль WebView2")}return
}
"vaultImport"|"vaultList"|"vaultShow" if !private=>{
 if let Ok(mut vault)=vault::Vault::open(&vault_path){
 if cmd=="vaultImport"{match vault.import(&vault_path,arg){Ok((n,m))=>notify(&format!("Добавлено: {n}. Пропущено: {m}")),Err(_)=>notify("Проверьте CSV: url, username, password. Изменения не сохранены.")}}
 else if cmd=="vaultShow"{if let Some(pass)=arg.parse().ok().and_then(|i|vault.entry(i)){let _=ui.evaluate_script(&format!("showEntry({})",json!(pass)));}return}
 let _=ui.evaluate_script(&format!("showAccounts({})",json!(vault.list())));
 }else{notify("Не удалось открыть хранилище этого пользователя Windows")}return
}
"profile" if !private&&features::profile(arg)=>{if let Ok(exe)=std::env::current_exe(){let _=std::process::Command::new(exe).arg(format!("--profile={arg}")).spawn();}return}
"resumeSession"|"forgetSession"=>{
 let mut plans=std::mem::take(&mut recover);
 if cmd=="resumeSession"{
 for (i,(_,links)) in plans.iter().enumerate(){if i>0{
 if let Ok(exe)=std::env::current_exe(){let _=std::process::Command::new(exe).arg(format!("--profile={profile}")).arg(format!("--recover={}",plans[i].0.file_stem().unwrap().to_string_lossy())).spawn();}continue}
 for url in links.iter().filter(|s|http(s)){let _=proxy.send_event(Msg::Open(url.clone()));}
 }plans.truncate(1);
 }
 for(path,_) in plans{let _=fs::remove_file(path);}return
}
"mini"=>{if let Some(size)=mini.take(){win.set_always_on_top(false);win.set_inner_size(size);win.set_min_inner_size(Some(LogicalSize::new(740.,420.)));}
 else{mini=Some(win.inner_size());win.set_maximized(false);win.set_min_inner_size(Some(LogicalSize::new(360.,240.)));win.set_inner_size(LogicalSize::new(480.,320.));win.set_always_on_top(true);}
 return}
"volume"=>{if let Some((id,v))=arg.split_once(' '){
 if let (Ok(id),Ok(v))=(id.parse::<usize>(),v.parse::<u8>()){if let Some(t)=tabs.get(&id){
 let v=v.min(100);volumes.insert(id,v);unsafe{if let Ok(media)=t.webview().cast::<ICoreWebView2_8>(){let _=media.SetIsMuted(v==0);}}
 let _=t.evaluate_script(&format!("document.querySelectorAll('video,audio').forEach(m=>m.volume={v}/100)"));
 }}
 }return}
"prefs" => {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) {
                            if v.is_object() {
                                prefs = v;shield.set(prefs["shield"].as_bool().unwrap_or(true));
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
                        let profiles=fs::read_dir(&profile_dir).into_iter().flatten().flatten().filter_map(|d|d.file_name().to_str()?.strip_prefix("p-").map(str::to_owned)).collect::<Vec<_>>();
let _=ui.evaluate_script(&format!("setProfile({},{})",json!(profile),json!(profiles)));
 let wanted=std::env::args().find_map(|a|a.strip_prefix("--recover=").map(str::to_owned));
 if let Some(wanted)=wanted{recover.retain(|(f,_)|f.file_stem().unwrap().to_string_lossy()==wanted);let _=proxy.send_event(Msg::Command("resumeSession".into()));}
 else if !recover.is_empty(){let _=ui.evaluate_script(&format!("recovery({})",recover.len()));}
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
 let _=ui.evaluate_script(&format!("stats({},{})",blocked.get(),json!(volumes)));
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
                            let mut c = std::process::Command::new(exe);c.arg(format!("--profile={profile}"));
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
                        let _=fs::remove_file(&session);let _=fs::remove_file(session.with_extension("lock"));*flow = ControlFlow::Exit;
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
let events=proxy.clone();
let changed=webview2_com::SourceChangedEventHandler::create(Box::new(move|web,_|{
 if let Some(web)=web{let mut value=windows::core::PWSTR::null();unsafe{web.Source(&mut value)?;}
 let _=events.send_event(Msg::Page(id,webview2_com::take_pwstr(value)));}
 Ok(())}));
unsafe{let mut token=0;let _=t.webview().add_SourceChanged(&changed,&mut token);}
extras.attach(id,&t);
let _=features::shield(&t,shield.clone(),blocked.clone());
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
extras.wake(active);if split!=0{extras.wake(split);}
let game=prefs["game"].as_bool().unwrap_or(false);
let left=if prefs["vertical"].as_bool().unwrap_or(false)&&size.width>=740.{190.}else{4.};
for (&id,t) in &tabs{
 let visible=id==active||id==split;
 let _=t.set_visible(!overlay&&visible);
 if visible||game||was_game{features::suspend(t,!visible&&(extras.sleeping(id)||(game&&!extras.protected(id))));}
 if visible{
 let w=(size.width-left-4.)/if split==0{1.}else{2.};
 let x=if id==active{left}else{w+left};
 let _=t.set_bounds(Rect{position:wry::dpi::LogicalPosition::new(x,42.).into(),size:wry::dpi::LogicalSize::new((w-2.).max(1.),(size.height-46.).max(1.)).into()});
 }
}
was_game=game;
if !private{
 let urls=tabs.values().filter_map(|t|t.url().ok()).filter(|u|http(u)).collect::<Vec<_>>();
 if urls!=last_snapshot{features::save(&session,&urls);last_snapshot=urls;}
}        let _ = ui.evaluate_script(&format!(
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
