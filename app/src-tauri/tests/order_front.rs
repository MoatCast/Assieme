//! A window raised by `order_front` from a command's thread is freed once it closes. It used to stay alive, hidden and
//! off screen, after an agent's window was dragged out a second time and then closed. Runs a real window, so it needs
//! the main thread: `harness = false`.
use std::cell::RefCell;
use std::time::Duration;

use objc2::rc::Weak;
use objc2::runtime::AnyObject;
use tauri::{RunEvent, WebviewUrl, WebviewWindowBuilder};

thread_local! {
    // The NSWindow, without keeping it alive; main thread only.
    static WINDOW: RefCell<Option<Weak<AnyObject>>> = const { RefCell::new(None) };
}

fn main() {
    let app = tauri::Builder::default()
        .build(tauri::generate_context!())
        .expect("the app builds");
    app.run(|handle, event| {
        let RunEvent::Ready = event else { return };
        let w = WebviewWindowBuilder::new(handle, "probe", WebviewUrl::App("about:blank".into()))
            .visible(false)
            .build()
            .expect("the window builds");
        let ns = w.ns_window().expect("an NSWindow") as *const AnyObject;
        WINDOW.set(Some(Weak::new(unsafe { &*ns })));
        let handle = handle.clone();
        // As `agent_drag` does: on an async worker, which lives on and never drains an autorelease pool of its own.
        tauri::async_runtime::spawn(async move {
            app_lib::order_front(&w);
            std::thread::sleep(Duration::from_millis(500));
            w.destroy().expect("the window closes");
            std::thread::sleep(Duration::from_secs(1));
            let _ = handle.run_on_main_thread(|| {
                let alive = WINDOW.with_borrow(|w| w.as_ref().and_then(Weak::load).is_some());
                if alive {
                    eprintln!("FAILED: the closed window is still alive");
                    std::process::exit(1);
                }
                println!("ok: the closed window is freed");
                std::process::exit(0);
            });
            std::thread::sleep(Duration::from_secs(5));
            eprintln!("FAILED: no answer from the main thread");
            std::process::exit(2);
        });
    });
}
