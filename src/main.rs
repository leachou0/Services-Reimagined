#![windows_subsystem = "windows"]
mod accounts;
mod actions;
mod client;
mod commands;
mod control;
mod errors;
mod export;
mod guard;
mod helper;
mod history;
mod install;
mod jobs;
mod measure;
mod page;
mod pipe;
mod reader;
mod setting;
mod setup;
mod trust;
mod update;
mod shell;
mod watch;

use measure::mark;
use reader::{Detail, Service};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, RecvTimeoutError, Sender, channel}};
use std::time::{Duration, Instant};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, ResizeDirection, Window, WindowBuilder},
};
use watch::{Job, Keeper};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
use windows::core::HSTRING;
use wry::{NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows, http::Response};

const APP_NAME: &str = "Services Reimagined";
const APP_FOLDER: &str = "ServicesApp";
const HOME: &str = "http://services.localhost/";

/// Read once, on a thread that starts before the window does.
static FIRST: LazyLock<Result<Vec<Service>, String>> = LazyLock::new(|| { let l = reader::list(); mark("list read"); l });
/// The slower part follows right behind it, so it is usually ready by the time the page asks.
static REST: LazyLock<HashMap<String, Detail>> = LazyLock::new(|| { let d = FIRST.as_deref().map(reader::details).unwrap_or_default(); mark("details read"); d });
/// What the page shows now. Menu and export look things up here, so they never use a path the page sends.
static NOW: LazyLock<Mutex<(Vec<Service>, HashMap<String, Detail>)>> = LazyLock::new(|| Mutex::new((FIRST.clone().unwrap_or_default(), HashMap::new())));
fn now() -> MutexGuard<'static, (Vec<Service>, HashMap<String, Detail>)> { NOW.lock().unwrap_or_else(|e| e.into_inner()) }

/// What other threads and the page ask of the window.
enum Ask { Page(String), Run(String) }
type Proxy = EventLoopProxy<Ask>;
/// Calls a function of the page with one JSON value.
fn run_in_page(to: &Proxy, function: &str, value: &Value) { let _ = to.send_event(Ask::Run(format!("{function}({value})"))); }
fn notify(to: &Proxy, text: &str) { run_in_page(to, "notify", &json!(text)); }

fn data_folder() -> PathBuf { std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join(APP_FOLDER) }

fn reply(mime: &str, rules: &str, data: impl Into<Cow<'static, [u8]>>) -> Response<Cow<'static, [u8]>> {
    Response::builder().header("Content-Type", mime).header("Content-Security-Policy", rules).header("X-Content-Type-Options", "nosniff").header("Cache-Control", "no-store").body(data.into()).unwrap()
}
/// The app's own icon, for the taskbar.
fn icon() -> Option<Icon> { Icon::from_resource(1, None).ok() }
fn round_corners(window: &Window) {
    let round = DWMWCP_ROUND;
    unsafe { let _ = DwmSetWindowAttribute(HWND(window.hwnd() as _), DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, size_of_val(&round) as u32); }
}
/// Windows 11 draws a thin grey line around the window. Giving it the page's own color makes it disappear.
fn color_edge(window: &Window, (r, g, b): (u8, u8, u8)) {
    let edge = COLORREF(u32::from_le_bytes([r, g, b, 0]));
    unsafe { let _ = DwmSetWindowAttribute(HWND(window.hwnd() as _), DWMWA_BORDER_COLOR, &edge as *const _ as _, size_of_val(&edge) as u32); }
}
fn resize(window: &Window, edge: &str) {
    let edge = match edge {
        "n" => ResizeDirection::North, "s" => ResizeDirection::South, "e" => ResizeDirection::East, "w" => ResizeDirection::West,
        "ne" => ResizeDirection::NorthEast, "nw" => ResizeDirection::NorthWest, "se" => ResizeDirection::SouthEast, "sw" => ResizeDirection::SouthWest,
        _ => return,
    };
    let _ = window.drag_resize_window(edge);
}

/// The page is up. Sends the details, then keeps it current. `jobs` asks for more than the look once a second.
/// This is the only thread that changes what the page shows, so nothing arrives out of order.
fn page_ready(to: Proxy, resting: Arc<AtomicBool>, jobs: Receiver<Job>) {
    std::thread::spawn(move || {
        // If the first read failed this starts empty, and the first look that works brings every service.
        let mut keeper = Keeper::new(watch::Windows, FIRST.clone().unwrap_or_default(), REST.clone());
        let publish = |keeper: &Keeper<watch::Windows>| *now() = (keeper.services.clone(), keeper.details.clone());
        publish(&keeper);
        run_in_page(&to, "onDetails", &watch::details_json(&keeper.details));
        let signatures = check_signatures(to.clone());
        let files = |keeper: &Keeper<watch::Windows>| keeper.details.values().map(|d| d.file.clone()).collect::<Vec<_>>();
        let _ = signatures.send((files(&keeper), false));
        loop {
            let messages = match jobs.recv_timeout(Duration::from_secs(1)) {
                Ok(first) => {
                    // Several at once become one: the largest of them.
                    let size = |j: &Job| match j { Job::Look => 0, Job::Reload { fully: false } => 1, Job::Details => 2, Job::Reload { fully: true } => 3 };
                    match std::iter::once(first).chain(jobs.try_iter()).max_by_key(size) {
                        Some(job @ (Job::Reload { .. } | Job::Details)) => match if let Job::Reload { fully } = job { keeper.reload(fully) } else { keeper.reread() } {
                            Ok(message) => vec![message],
                            Err(e) => { notify(&to, &format!("Windows did not return the services. {e}")); continue }
                        },
                        _ => keeper.tick(),
                    }
                }
                Err(RecvTimeoutError::Timeout) if resting.load(Ordering::Relaxed) => continue,
                Err(RecvTimeoutError::Timeout) => keeper.tick(),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if messages.is_empty() { continue; }
            publish(&keeper);
            if let Some((_, m)) = messages.iter().find(|(f, _)| matches!(*f, "onReload" | "onAdded")) { let _ = signatures.send((files(&keeper), m["fully"] == true)); }
            for (function, value) in messages { run_in_page(&to, function, &value); }
        }
    });
}
/// Takes the files to check, and whether to check all of them again. Takes a second or so, and never holds up the list.
fn check_signatures(to: Proxy) -> Sender<(Vec<String>, bool)> {
    let (send, asked) = channel::<(Vec<String>, bool)>();
    std::thread::spawn(move || {
        let mut checked = trust::Checked::default();
        while let Ok((mut files, mut again)) = asked.recv() {
            for (newer, all) in asked.try_iter() { files = newer; again |= all; }
            if let Some(answers) = checked.update(&files, again, trust::check) { run_in_page(&to, "onSignatures", &answers); }
        }
    });
    send
}
/// Takes the service whose errors the page wants to show. Someone holding an arrow key asks for many; only the last one is read.
fn read_errors(to: Proxy) -> Sender<String> {
    let (send, asked) = channel::<String>();
    std::thread::spawn(move || while let Ok(first) = asked.recv() {
        let id = asked.try_iter().last().unwrap_or(first);
        let Some(name) = now().0.iter().find(|s| s.id == id).map(|s| s.name.clone()) else { continue };
        run_in_page(&to, "onErrors", &match errors::recent(&id, &name) { Ok(found) => json!({ "id": id, "errors": found }), Err(why) => json!({ "id": id, "problem": why }) });
    });
    send
}
/// What actions.rs needs from the app.
struct Here { to: Mutex<Proxy>, jobs: Sender<Job> }
impl actions::World for Here {
    fn to_page(&self, function: &'static str, value: Value) { run_in_page(&self.to.lock().unwrap_or_else(|e| e.into_inner()), function, &value); }
    fn refresh(&self, job: Job) { let _ = self.jobs.send(job); }
    fn name_of(&self, id: &str) -> Option<String> { now().0.iter().find(|s| s.id == id).map(|s| s.name.clone()) }
}
fn copy(to: &Proxy, owner: isize, message: &Value) {
    let (id, what) = (message["id"].as_str().unwrap_or(""), message["what"].as_str().unwrap_or(""));
    let text = now().0.iter().find(|s| s.id == id).and_then(|s| match what { "name" => Some(s.name.clone()), "id" => Some(s.id.clone()), "path" => Some(s.path.clone()), _ => None });
    let Some(text) = text else { return };
    match shell::copy(owner, &text) { Ok(()) => notify(to, "Copied"), Err(e) => notify(to, &format!("Copying did not work. {}", e.message())) }
}
fn open_folder(to: Proxy, id: &str) {
    let file = { let now = now(); now.1.get(id).map(|d| d.file.clone()).or_else(|| now.0.iter().find(|s| s.id == id).map(|s| reader::program(&s.path))) };
    let Some(file) = file else { return };
    std::thread::spawn(move || if let Err(e) = shell::show_in_folder(&file) { notify(&to, &e); });
}
fn export(to: Proxy, owner: isize, message: &Value) {
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::Relaxed) { return notify(&to, "A save window is already open."); }
    let ids: Vec<String> = message["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_string)).collect();
    let csv = message["kind"] == "csv";
    std::thread::spawn(move || {
        let answer = export::ask(owner, csv);
        ASKING.store(false, Ordering::Relaxed);
        let path = match answer { Ok(Some(p)) => p, Ok(None) => return, Err(e) => return notify(&to, &format!("The save window could not open. {e}")) };
        let (services, details) = now().clone();
        match export::save(&path, csv, &ids, &services, &details) {
            Ok(count) => notify(&to, &format!("Saved {count} services to {}", path.display())),
            Err(e) => notify(&to, &format!("The file could not be saved. {e}")),
        }
    });
}

fn run(measure: Option<String>) -> Result<(), String> {
    std::thread::spawn(|| LazyLock::force(&REST));
    let folder = data_folder();
    std::fs::create_dir_all(&folder).map_err(|e| format!("The folder {} could not be made. {e}", folder.display()))?;
    let events = EventLoopBuilder::<Ask>::with_user_event().build();
    let (from_page, to) = (events.create_proxy(), events.create_proxy());

    let mut builder = WindowBuilder::new().with_title(APP_NAME).with_window_icon(icon()).with_min_inner_size(LogicalSize::new(900.0, 560.0)).with_decorations(false).with_undecorated_shadow(true);
    let (mut wide, mut tall) = (1280.0, 840.0);
    if let Some(screen) = events.primary_monitor() {
        // Smaller screens get a window that fits, in the middle.
        let (size, at) = (screen.size().to_logical::<f64>(screen.scale_factor()), screen.position().to_logical::<f64>(screen.scale_factor()));
        (wide, tall) = (f64::min(wide, size.width * 0.94), f64::min(tall, size.height * 0.88));
        builder = builder.with_position(LogicalPosition::new(at.x + (size.width - wide) / 2.0, at.y + (size.height - tall) * 0.4));
    }
    let window = builder.with_inner_size(LogicalSize::new(wide, tall)).build(&events).map_err(|e| e.to_string())?;
    round_corners(&window);
    // The last theme's background, so the window starts in the right color before the page is ready.
    let shade_file = folder.join("background.txt");
    let mut shade = std::fs::read_to_string(&shade_file).ok().and_then(|t| page::color(&t)).unwrap_or(page::SHELL);
    color_edge(&window, shade);
    mark("empty window");

    let mut context = WebContext::new(Some(folder.join("WebView2")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_asynchronous_custom_protocol("services".into(), move |_, req, responder| {
            let font = |data: &'static [u8]| reply("font/woff2", "default-src 'none'", data);
            match req.uri().path() {
                "/" => { mark("page asked for"); drop(std::thread::spawn(move || {
                    let nonce = measure::nonce();
                    responder.respond(reply("text/html; charset=utf-8", &page::rules(&nonce), page::page(&FIRST, &nonce).into_bytes()));
                })) }
                "/inter.woff2" => responder.respond(font(include_bytes!("../assets/inter.woff2"))),
                "/inter-ext.woff2" => responder.respond(font(include_bytes!("../assets/inter-ext.woff2"))),
                _ => responder.respond(Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap()),
            }
        })
        .with_ipc_handler(move |req| { let _ = from_page.send_event(Ask::Page(req.body().clone())); })
        .with_background_color((shade.0, shade.1, shade.2, 255))
        .with_navigation_handler(|url| url == HOME)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_browser_accelerator_keys(false)
        .with_devtools(cfg!(debug_assertions))
        .with_url(HOME)
        .build(&window)
        .map_err(|e| format!("Microsoft Edge WebView2 could not start. It comes with Windows 11 and can be reinstalled from Microsoft.\n\n{e}"))?;
    mark("browser engine up");
    if measure.is_some() { measure::give_up_later(); }

    let owner = window.hwnd() as isize;
    let resting = Arc::new(AtomicBool::new(false));
    let (reload, jobs) = channel::<Job>();
    let actions = actions::Actions::new(folder.clone(), Arc::new(Here { to: Mutex::new(to.clone()), jobs: reload.clone() }), move || client::start_helper(owner));
    let errors = read_errors(to.clone());
    let (mut waiting, mut looked) = (Some(jobs), Instant::now());
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                resting.store(window.is_minimized(), Ordering::Relaxed);
                let _ = webview.evaluate_script(&format!("document.documentElement.classList.toggle('maximized', {})", window.is_maximized()));
            }
            // Settings may have been changed in another program meanwhile.
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } if waiting.is_none() && looked.elapsed() > Duration::from_secs(5) => { looked = Instant::now(); let _ = reload.send(Job::Reload { fully: false }); }
            Event::UserEvent(Ask::Run(script)) => { let _ = webview.evaluate_script(&script); }
            Event::UserEvent(Ask::Page(message)) => {
                let message: Value = serde_json::from_str(&message).unwrap_or_default();
                match message["do"].as_str().unwrap_or("") {
                    "close" => *flow = ControlFlow::Exit,
                    "minimize" => window.set_minimized(true),
                    "maximize" => window.set_maximized(!window.is_maximized()),
                    "resize" => resize(&window, message["edge"].as_str().unwrap_or("")),
                    "ready" => if let Some(jobs) = waiting.take() { looked = Instant::now(); page_ready(to.clone(), resting.clone(), jobs); },
                    "reload" => { let _ = reload.send(Job::Reload { fully: true }); }
                    "start" | "stop" | "pause" | "resume" | "restart" | "startup" | "account" | "recovery" | "accounts" | "changes" | "snapshots" | "save_snapshot" | "open_snapshot" | "delete_snapshot" => actions.ask(message),
                    "errors" => { let _ = errors.send(message["id"].as_str().unwrap_or("").into()); }
                    "copy" => copy(&to, owner, &message),
                    "folder" => open_folder(to.clone(), message["id"].as_str().unwrap_or("")),
                    "open" => { let (to, name) = (to.clone(), message["what"].as_str().unwrap_or("").to_string()); std::thread::spawn(move || if let Err(e) = shell::open_link(&name) { notify(&to, &e); }); }
                    "commands" | "set_commands" => { let (to, on) = (to.clone(), message["on"].as_bool()); std::thread::spawn(move || run_in_page(&to, "onCommands", &commands::answer(on))); }
                    "check_update" => { let to = to.clone(); std::thread::spawn(move || run_in_page(&to, "onUpdate", &match update::check() {
                        Ok(version) => json!({ "version": version, "installed": install::is_installed() }),
                        Err(e) => json!({ "problem": install::explain(install::trouble(e).0) }),
                    })); }
                    "update" => { let to = to.clone(); std::thread::spawn(move || run_in_page(&to, "onUpdated", &setup::carry_out("--update-files", owner))); }
                    "reopen" => match install::open() { Ok(()) => *flow = ControlFlow::Exit, Err(e) => notify(&to, &format!("The new version is installed, but did not open. {e}")) },
                    "export" => export(to.clone(), owner, &message),
                    "frame" => if let Some(new) = message["color"].as_str().and_then(page::color).filter(|c| *c != shade) {
                        shade = new;
                        color_edge(&window, shade);
                        let _ = webview.set_background_color((shade.0, shade.1, shade.2, 255));
                        let _ = std::fs::write(&shade_file, message["color"].as_str().unwrap_or(""));
                    },
                    "mark" => mark(message["name"].as_str().unwrap_or("")),
                    "measure" if measure.is_some() => { let _ = webview.evaluate_script("timeSearch()"); }
                    "result" => if let Some(file) = &measure { measure::save(file, &message["page"]); *flow = ControlFlow::Exit; },
                    _ => {}
                }
            }
            _ => {}
        }
    })
}
fn main() {
    // The setup usually runs from Downloads, where any website can leave a file. So libraries come from System32 only.
    // The linker flag in .cargo/config.toml covers those that load before this line, this one those that Windows loads later.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_err() { return; }
    let args: Vec<String> = std::env::args().collect();
    // First of all, so that nothing else ever runs with admin rights.
    if args.get(1).is_some_and(|a| a == "--helper") { return if let [_, _, name, window] = &args[..] { helper::main(name, window) }; }
    // The setup's part with admin rights. The number says how it went.
    if let [_, what, window] = &args[..] && let Some(job) = match what.as_str() { "--install-files" => Some(install::Job::Install), "--remove-files" => Some(install::Job::Remove), "--update-files" => Some(install::Job::Update), _ => None } {
        std::process::exit(install::work(job, window.parse().unwrap_or(0)) as i32);
    }
    let mode = std::env::current_exe().map_or(install::Mode::App, |exe| install::mode(&exe, args.get(1).map(String::as_str)));
    if mode != install::Mode::App { return fail(setup::run(mode)); }
    mark("program started");
    if args.iter().any(|a| a == "--dump") { return measure::dump(); }
    let measure = args.iter().position(|a| a == "--measure").and_then(|i| args.get(i + 1)).cloned();
    fail(run(measure));
}
fn fail(result: Result<(), String>) {
    if let Err(e) = result { unsafe { MessageBoxW(None, &HSTRING::from(e), &HSTRING::from(APP_NAME), MB_ICONERROR); } }
}

#[cfg(test)]
mod tests {
    #[test]
    fn services_are_known_before_their_details_are() {
        assert!(!super::now().0.is_empty());
    }
}
