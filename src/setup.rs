//! The small window that installs or removes the app. It has no admin rights. install.rs does the work in a second process that has them.
use crate::client::{NoStart, elevate};
use crate::install::{self, Mode};
use crate::update;
use crate::{APP_NAME, Ask, HOME, color_edge, data_folder, icon, measure, page, reply, round_corners, run_in_page};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::time::Duration;
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::WindowExtWindows,
    window::WindowBuilder,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use wry::{NewWindowResponse, WebContext, WebViewBuilder, http::Response};

/// What the number means that the part with admin rights ended with.
fn told(code: Option<u32>) -> Value {
    // Another window was faster, so the new version is already there.
    let latest = install::trouble(update::Trouble::Latest).0;
    match code { Some(0) => json!({ "done": true }), Some(c) if c == latest => json!({ "done": true }), code => json!({ "problem": install::explain(code.unwrap_or(0)) }) }
}
/// Asks for admin rights, waits for the work to end, and says what became of it.
pub fn carry_out(what: &str, owner: isize) -> Value {
    match elevate(owner, &format!("{what} {}", std::process::id())).map(|p| p.ended()) {
        Ok(code) => told(code),
        Err(NoStart::Declined) => json!({ "declined": true }),
        Err(NoStart::Failed(why)) => json!({ "problem": format!("The part that needs permission could not start. {why}") }),
    }
}

pub fn run(mode: Mode) -> Result<(), String> {
    let install = mode == Mode::Install;
    let data = data_folder();
    // A browser folder of its own, so it is never in the way of the app or of removing the app's data. It goes when the window closes.
    let own = std::env::temp_dir().join(format!("services-setup-{}", std::process::id()));
    std::fs::create_dir_all(&own).map_err(|e| format!("The folder {} could not be made. {e}", own.display()))?;
    let setup = json!({ "remove": !install, "installed": install::program().is_some_and(|p| p.is_file()), "version": env!("CARGO_PKG_VERSION") });

    let events = EventLoopBuilder::<Ask>::with_user_event().build();
    let (from_page, to) = (events.create_proxy(), events.create_proxy());
    let (wide, tall) = (440.0, 380.0);
    let mut builder = WindowBuilder::new().with_title(APP_NAME).with_window_icon(icon()).with_inner_size(LogicalSize::new(wide, tall)).with_resizable(false).with_maximizable(false).with_decorations(false);
    if let Some(screen) = events.primary_monitor() {
        let (size, at) = (screen.size().to_logical::<f64>(screen.scale_factor()), screen.position().to_logical::<f64>(screen.scale_factor()));
        builder = builder.with_position(LogicalPosition::new(at.x + (size.width - wide) / 2.0, at.y + (size.height - tall) * 0.4));
    }
    let window = builder.build(&events).map_err(|e| e.to_string())?;
    round_corners(&window);
    let shade = page::SHELL;
    color_edge(&window, shade);

    let mut context = WebContext::new(Some(own.join("WebView2")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("services".into(), move |_, req| match req.uri().path() {
            "/" => { let nonce = measure::nonce(); reply("text/html; charset=utf-8", &page::rules(&nonce), page::setup(&setup, &nonce).into_bytes()) }
            "/inter.woff2" => reply("font/woff2", "default-src 'none'", &include_bytes!("../assets/inter.woff2")[..]),
            "/inter-ext.woff2" => reply("font/woff2", "default-src 'none'", &include_bytes!("../assets/inter-ext.woff2")[..]),
            _ => Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap(),
        })
        .with_ipc_handler(move |req| { let _ = from_page.send_event(Ask::Page(req.body().clone())); })
        .with_background_color((shade.0, shade.1, shade.2, 255))
        .with_navigation_handler(|url| url == HOME)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_devtools(cfg!(debug_assertions))
        .with_url(HOME)
        .build(&window)
        .map_err(|e| format!("Microsoft Edge WebView2 could not start. It comes with Windows 11 and can be reinstalled from Microsoft.\n\n{e}"))?;

    let owner = window.hwnd() as isize;
    let (mut working, mut erase) = (false, false);
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            // Once Windows was asked, the window stays until the answer is there.
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } if !working => *flow = ControlFlow::Exit,
            Event::UserEvent(Ask::Run(script)) => { let _ = webview.evaluate_script(&script); }
            Event::UserEvent(Ask::Page(message)) => {
                let message: Value = serde_json::from_str(&message).unwrap_or_default();
                match message["do"].as_str().unwrap_or("") {
                    "close" if !working => *flow = ControlFlow::Exit,
                    "go" if !working => {
                        working = true;
                        let (to, data) = (to.clone(), message["data"] == true);
                        std::thread::spawn(move || {
                            // Said before Windows asks, not after. The part with admin rights looks again.
                            let mut answer = if install::is_open() { json!({ "problem": install::explain(install::OPEN.0) }) } else { carry_out(if install { "--install-files" } else { "--remove-files" }, owner) };
                            let done = answer["done"] == true;
                            if done && install {
                                // The app gets the rights of this window. If someone started the setup as admin, it is better opened from the Start menu.
                                if unsafe { IsUserAnAdmin() }.as_bool() { answer["closed"] = json!(true); }
                                else if let Err(e) = install::open() { answer = json!({ "problem": format!("It is installed, but did not open. {e}") }); }
                            }
                            run_in_page(&to, "onSetup", &answer);
                            let _ = to.send_event(Ask::Page(json!({ "do": "worked", "done": done, "data": data }).to_string()));
                            if answer["done"] == true {
                                std::thread::sleep(Duration::from_millis(if install && answer["closed"].is_null() { 1500 } else { 3000 }));
                                let _ = to.send_event(Ask::Page(json!({ "do": "close" }).to_string()));
                            }
                        });
                    }
                    "worked" => {
                        working = false;
                        if message["done"] == true { erase = !install && message["data"] == true; }
                    }
                    "frame" => if let Some(c) = message["color"].as_str().and_then(page::color) { color_edge(&window, c); },
                    _ => {}
                }
            }
            Event::LoopDestroyed => { install::erase_folder(&own); if erase { install::erase_folder(&data); } }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_update_that_another_window_already_made_counts_as_done() {
        assert_eq!(told(Some(install::trouble(update::Trouble::Latest).0)), json!({ "done": true }));
        assert_eq!(told(Some(0)), json!({ "done": true }));
        assert!(told(Some(install::trouble(update::Trouble::Offline).0))["problem"].as_str().unwrap().contains("internet"));
        assert!(told(None)["problem"].is_string());
    }
}
