use super::*;
use serde_json::Value;
use std::{
    cell::RefCell,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
        },
    },
    core::{BOOL, PWSTR},
};

type Proxy = tao::event_loop::EventLoopProxy<Msg>;
type Tabs = BTreeMap<usize, WebView>;
type Samples = BTreeMap<u32, (u64, Instant)>;
fn pw(f: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut value = PWSTR::null();
    if f(&mut value).is_err() || value.is_null() {
        return String::new();
    }
    webview2_com::take_pwstr(value)
}
fn proc_row(pid: u32, kind: &str, samples: &mut Samples) -> Value {
    let mut cpu = None;
    let mut ram = None;
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid) {
            let mut m = PROCESS_MEMORY_COUNTERS::default();
            let n = std::mem::size_of_val(&m) as u32;
            m.cb = n;
            if K32GetProcessMemoryInfo(handle, &mut m, n).as_bool() {
                ram = Some(m.WorkingSetSize);
            }
            let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
            if GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user).is_ok() {
                let ticks =
                    |t: FILETIME| ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64;
                let total = ticks(kernel) + ticks(user);
                let now = Instant::now();
                if let Some((before, at)) = samples.insert(pid, (total, now)) {
                    let time = now.duration_since(at).as_secs_f64();
                    if time > 0.1 && total >= before {
                        let cores = std::thread::available_parallelism().map_or(1, |c| c.get());
                        cpu = Some(
                            ((total - before) as f64 / (100000.0 * time * cores as f64)).min(100.0),
                        );
                    }
                }
            }
            let _ = CloseHandle(handle);
        }
    }
    json!({"pid":pid,"kind":kind,"cpu":cpu,"ram":ram})
}
fn processes(view: Option<&WebView>, samples: &mut Samples) -> Vec<Value> {
    let mut out = vec![proc_row(std::process::id(), "Swagabrowser", samples)];
    unsafe {
        if let Some(list) = view
            .and_then(|v| v.environment().cast::<ICoreWebView2Environment8>().ok())
            .and_then(|env| env.GetProcessInfos().ok())
        {
            let mut n = 0;
            let _ = list.Count(&mut n);
            for i in 0..n {
                if let Ok(p) = list.GetValueAtIndex(i) {
                    let mut id = 0;
                    let mut k = COREWEBVIEW2_PROCESS_KIND_BROWSER;
                    if p.ProcessId(&mut id).is_ok() && id > 0 && p.Kind(&mut k).is_ok() {
                        out.push(proc_row(
                            id as u32,
                            match k {
                                COREWEBVIEW2_PROCESS_KIND_BROWSER => "WebView2",
                                COREWEBVIEW2_PROCESS_KIND_RENDERER => "Страница",
                                COREWEBVIEW2_PROCESS_KIND_GPU => "GPU",
                                _ => "Служба",
                            },
                            samples,
                        ));
                    }
                }
            }
        }
    }
    out
}
struct Transfer {
    op: ICoreWebView2DownloadOperation,
    at: Instant,
    bytes: i64,
    paused: bool,
}
impl Transfer {
    fn snapshot(&mut self) -> Value {
        unsafe {
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            let mut bytes = 0;
            let mut total = -1;
            let mut resume = BOOL::default();
            let _ = self.op.BytesReceived(&mut bytes);
            let _ = self.op.TotalBytesToReceive(&mut total);
            let _ = self.op.CanResume(&mut resume);
            let _ = self.op.State(&mut state);
            let path = pw(|p| self.op.ResultFilePath(p));
            let url = pw(|p| self.op.Uri(p));
            let dt = self.at.elapsed().as_secs_f64();
            let rate = if dt > 0.05 && bytes > self.bytes && !self.paused {
                (bytes - self.bytes) as f64 / dt
            } else {
                0.
            };
            self.bytes = bytes;
            self.at = Instant::now();
            let status = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                "done"
            } else if self.paused && resume.as_bool() {
                "paused"
            } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                "stopped"
            } else {
                "running"
            };
            json!({"bytes":bytes,"total":total,"path":path,"url":url,"rate":rate,"resume":resume.as_bool(),"status":status})
        }
    }
}
fn coffee_deadline(minutes: &str) -> Option<Option<Instant>> {
    match minutes {
        "15" | "60" => Some(Some(
            Instant::now() + Duration::from_secs(if minutes == "15" { 900 } else { 3600 }),
        )),
        "always" => Some(None),
        _ => None,
    }
}
fn suggestible(q: &str) -> bool {
    (2..=90).contains(&q.chars().count())
        && q.chars()
            .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '…' | '?'))
}
fn suggest(q: &str) -> Vec<String> {
    if !suggestible(q) {
        return vec![];
    }
    let mut url =
        Url::parse("https://ru.wikipedia.org/w/api.php?action=opensearch&limit=5&format=json")
            .unwrap();
    url.query_pairs_mut().append_pair("search", q);
    let Some(root) = std::env::var_os("SystemRoot") else {
        return vec![];
    };
    let Ok(res) = Command::new(PathBuf::from(root).join("System32/curl.exe"))
        .creation_flags(0x08000000)
        .args([
            "-q",
            "-fsS",
            "--max-filesize",
            "65536",
            "--max-time",
            "4",
            "-A",
            "Swagabrowser/0.3 (https://github.com/neeustt/swagabrowser)",
            url.as_str(),
        ])
        .output()
    else {
        return vec![];
    };
    if !res.status.success() {
        return vec![];
    }
    let data: Value = serde_json::from_slice(&res.stdout).unwrap_or_default();
    data[1]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(5)
        .map(str::to_owned)
        .collect()
}
pub struct Extras {
    manual: std::collections::BTreeSet<usize>,
    coffee: BTreeMap<usize, Option<Instant>>,
    samples: Samples,
    proxy: Proxy,
    private: bool,
    transfers: Rc<RefCell<Vec<Transfer>>>,
    archive: Vec<Value>,
    file: PathBuf,
    written: String,
    network: bool,
    last: Option<Instant>,
}
impl Extras {
    pub fn new(root: &Path, private: bool, proxy: Proxy) -> Self {
        let file = root.join("downloads.json");
        let archive = if private {
            vec![]
        } else {
            fs::read(&file)
                .ok()
                .and_then(|x| serde_json::from_slice(&x).ok())
                .unwrap_or_default()
        };
        let network = !private
            && fs::read(root.join("preferences.json"))
                .ok()
                .and_then(|x| serde_json::from_slice::<Value>(&x).ok())
                .is_some_and(|p| p["webHints"] == true);
        Self {
            manual: Default::default(),
            coffee: BTreeMap::new(),
            samples: BTreeMap::new(),
            proxy,
            private,
            transfers: Default::default(),
            archive,
            file,
            written: String::new(),
            network,
            last: None,
        }
    }
    pub fn sleeping(&self, id: usize) -> bool {
        self.manual.contains(&id)
    }
    pub fn wake(&mut self, id: usize) {
        self.manual.remove(&id);
    }
    pub fn protected(&self, id: usize) -> bool {
        self.coffee
            .get(&id)
            .is_some_and(|v| v.is_none_or(|at| at > Instant::now()))
    }
    pub fn attach(&mut self, _id: usize, view: &WebView) {
        let fav_proxy = self.proxy.clone();
        unsafe {
            if let Ok(web) = view.webview().cast::<ICoreWebView2_15>() {
                let callback =
                    webview2_com::FaviconChangedEventHandler::create(Box::new(move |source, _| {
                        if let Some(page) = source {
                            let url = pw(|p| page.Source(p));
                            let Some(host) = Url::parse(&url)
                                .ok()
                                .and_then(|u| u.host_str().map(str::to_owned))
                            else {
                                return Ok(());
                            };
                            let proxy = fav_proxy.clone();
                            let result = webview2_com::GetFaviconCompletedHandler::create(
                                Box::new(move |_, stream| {
                                    if let Some(data) = stream {
                                        let mut buf = vec![0u8; 65536];
                                        let mut len = 0;
                                        if data
                                            .Read(
                                                buf.as_mut_ptr().cast(),
                                                buf.len() as u32,
                                                Some(&mut len),
                                            )
                                            .is_ok()
                                            && len > 8
                                            && len < 65536
                                            && buf.starts_with(b"\x89PNG")
                                        {
                                            use base64::Engine;
                                            let png = base64::engine::general_purpose::STANDARD
                                                .encode(&buf[..len as usize]);
                                            let _ = proxy.send_event(Msg::Command(format!(
                                                "extraIcon {}",
                                                json!([host, png])
                                            )));
                                        }
                                    }
                                    Ok(())
                                }),
                            );
                            page.cast::<ICoreWebView2_15>()?
                                .GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &result)?;
                        }
                        Ok(())
                    }));
                let mut token = 0;
                let _ = web.add_FaviconChanged(&callback, &mut token);
            }
        }
        let list = self.transfers.clone();
        let proxy = self.proxy.clone();
        let cb = webview2_com::DownloadStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                unsafe {
                    let op = args.DownloadOperation()?;
                    list.borrow_mut().push(Transfer {
                        op,
                        at: Instant::now(),
                        bytes: 0,
                        paused: false,
                    });
                    let _ = proxy.send_event(Msg::Command("dropTick".into()));
                }
            }
            Ok(())
        }));
        unsafe {
            if let Ok(web) = view.webview().cast::<ICoreWebView2_4>() {
                let mut tok = 0;
                let _ = web.add_DownloadStarting(&cb, &mut tok);
            }
        }
    }
    fn drop_tick(&mut self, ui: &WebView) {
        let mut rows = self.archive.clone();
        for t in self.transfers.borrow_mut().iter_mut() {
            rows.push(t.snapshot())
        }
        let _ = ui.evaluate_script(&format!("dropUpdate({})", json!(rows)));
        if !self.private {
            let persisted: Vec<_> = rows
                .iter()
                .rev()
                .filter(|r| r["status"] == "done" || r["status"] == "stopped")
                .take(150)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|r| {
                    let mut v = (*r).clone();
                    v["resume"] = json!(false);
                    v["rate"] = json!(0);
                    v
                })
                .collect();
            let txt = json!(persisted).to_string();
            if txt != self.written && fs::write(&self.file, &txt).is_ok() {
                self.written = txt;
            }
        }
    }
    pub fn command(
        &mut self,
        cmd: &str,
        arg: &str,
        tabs: &Tabs,
        active: usize,
        ui: &WebView,
        history: &[String],
        marks: &Marks,
    ) -> bool {
        let (number, action) = arg.split_once(' ').unwrap_or((arg, ""));
        let id = number.parse::<usize>().unwrap_or(usize::MAX);
        match cmd {
            "prefs" => {
                self.network = !self.private
                    && serde_json::from_str::<Value>(arg)
                        .ok()
                        .is_some_and(|v| v["webHints"] == true);
                return false;
            }
            "coffee" if tabs.contains_key(&id) => {
                if let Some(until) = coffee_deadline(action) {
                    self.coffee.insert(id, until);
                    self.wake(id);
                    unsafe {
                        if let Ok(v) = tabs[&id].webview().cast::<ICoreWebView2_3>() {
                            let _ = v.Resume();
                        }
                    }
                } else {
                    self.coffee.remove(&id);
                }
                let _ = self.proxy.send_event(Msg::Command("extraRefresh".into()));
            }
            "coffeeTick" => {
                let n = self.coffee.len();
                self.coffee.retain(|i, until| {
                    tabs.contains_key(i) && until.is_none_or(|at| at > Instant::now())
                });
                if self.coffee.len() != n {
                    let _ = self.proxy.send_event(Msg::Command("extraRefresh".into()));
                }
                let state = self
                    .coffee
                    .iter()
                    .map(|(i, t)| {
                        (
                            *i,
                            t.map(|x| x.saturating_duration_since(Instant::now()).as_secs()),
                        )
                    })
                    .collect::<BTreeMap<_, _>>();
                let _ = ui.evaluate_script(&format!("coffeeUpdate({})", json!(state)));
            }
            "managerTick" => {
                let rows=tabs.iter().map(|(i,v)|unsafe{
 let mut sleep=BOOL::default();let valid=v.webview().cast::<ICoreWebView2_3>().and_then(|t|t.IsSuspended(&mut sleep)).is_ok();
 let state=if *i==active{"Активна"}else if !valid{"Недоступно"}else if sleep.as_bool(){"Спит"}else{"Открыта"};
 json!({"id":i,"title":pw(|p|v.webview().DocumentTitle(p)),"url":v.url().unwrap_or_default(),"state":state})
 }).collect::<Vec<_>>();
                let stats = processes(tabs.values().next(), &mut self.samples);
                let _ =
                    ui.evaluate_script(&format!("managerUpdate({},{})", json!(rows), json!(stats)));
            }
            "tabSleep" if id != active => {
                self.manual.insert(id);
                if let Some(view) = tabs.get(&id) {
                    unsafe {
                        if let Ok(v) = view.webview().cast::<ICoreWebView2_3>() {
                            let cb = webview2_com::TrySuspendCompletedHandler::create(Box::new(
                                |_, _| Ok(()),
                            ));
                            let _ = v.TrySuspend(&cb);
                        }
                    }
                }
            }
            "extraIcon" => {
                if let Ok(data) = serde_json::from_str::<Value>(arg) {
                    let _ = ui.evaluate_script(&format!("extraFavicon({data})"));
                }
            }
            "dropTick" => self.drop_tick(ui),
            "dropAction" => {
                let index = id.checked_sub(self.archive.len());
                let mut transfers = self.transfers.borrow_mut();
                let mut live = index.and_then(|i| transfers.get_mut(i));
                let row = if let Some(t) = live.as_mut() {
                    t.snapshot()
                } else if let Some(row) = self.archive.get(id) {
                    row.clone()
                } else {
                    return true;
                };
                match action {
                    "pause" | "resume" | "cancel" => {
                        if let Some(t) = live {
                            unsafe {
                                match action {
                                    "pause" => {
                                        t.paused = t.op.Pause().is_ok();
                                    }
                                    "resume" => {
                                        if row["resume"] == true && t.op.Resume().is_ok() {
                                            t.paused = false;
                                            t.at = Instant::now()
                                        }
                                    }
                                    _ => {
                                        t.paused = false;
                                        let _ = t.op.Cancel();
                                    }
                                }
                            }
                        }
                    }
                    "retry" => {
                        if let Some(url) = row["url"].as_str().filter(|s| http(s)) {
                            let _ = self.proxy.send_event(Msg::Open(url.to_owned()));
                        }
                    }
                    "folder" | "open" => {
                        if let Some(path) = row["path"]
                            .as_str()
                            .map(PathBuf::from)
                            .filter(|p| p.is_absolute() && p.is_file())
                        {
                            let mut cmd = Command::new("explorer.exe");
                            if action == "folder" {
                                if let Some(dir) = path.parent() {
                                    let _ = cmd.arg(dir).spawn();
                                }
                            } else if row["status"] == "done" {
                                let _ = cmd.arg(path).spawn();
                            }
                        }
                    }
                    _ => {}
                }
            }
            "localHints" => {
                let titles = tabs
                    .iter()
                    .map(|(i, v)| (*i, unsafe { pw(|p| v.webview().DocumentTitle(p)) }))
                    .collect::<BTreeMap<_, _>>();
                let _ = ui.evaluate_script(&format!(
                    "localHints({},{},{})",
                    json!(history),
                    json!(marks),
                    json!(titles)
                ));
            }
            "webHints"
                if self.network && !self.private && id != usize::MAX && suggestible(action) =>
            {
                if self
                    .last
                    .is_none_or(|last| last.elapsed() > Duration::from_millis(300))
                {
                    self.last = Some(Instant::now());
                    let q = action.to_owned();
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let _ = proxy.send_event(Msg::Command(format!(
                            "hintResult {}",
                            json!([id, suggest(&q)])
                        )));
                    });
                }
            }
            "hintResult" if self.network && !self.private => {
                if let Ok(data) = serde_json::from_str::<Value>(arg) {
                    let _ = ui.evaluate_script(&format!("webHintResult({data})"));
                }
            }
            _ => return false,
        }
        true
    }
}
#[test]
fn coffee_and_privacy() {
    assert!(coffee_deadline("always").unwrap().is_none());
    assert!(coffee_deadline("15").unwrap().unwrap() > Instant::now());
    assert!(coffee_deadline("60").unwrap().unwrap() > Instant::now());
    assert!(coffee_deadline("off").is_none());
    assert!(suggestible("что если"));
    assert!(!suggestible("http://site.ru"));
    assert!(!suggestible("a@b.ru"));
}
#[test]
fn process_samples() {
    let mut samples = Samples::new();
    let rows = processes(None, &mut samples);
    assert!(rows[0]["ram"].as_u64().unwrap() > 0);
    std::thread::sleep(Duration::from_millis(125));
    assert!(processes(None, &mut samples)[0]["cpu"].is_number());
}
