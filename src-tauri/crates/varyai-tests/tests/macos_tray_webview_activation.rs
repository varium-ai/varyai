#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use objc2::{runtime::Bool, sel, ClassType};
    use objc2_app_kit::NSApplication;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tao::{event_loop::EventLoop, window::WindowBuilder};

    static ACTIVATIONS: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "C-unwind" fn activate(_: &NSApplication, _: objc2::runtime::Sel) {
        ACTIVATIONS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "C-unwind" fn activate_legacy(
        app: &NSApplication,
        cmd: objc2::runtime::Sel,
        _: Bool,
    ) {
        unsafe { activate(app, cmd) };
    }

    let event_loop = EventLoop::new();
    let host = WindowBuilder::new()
        .with_visible(false)
        .with_focused(false)
        .build(&event_loop)
        .expect("hidden fixture host");
    // Intercept activation in this isolated executable, never in the user's app.
    let modern = NSApplication::class().instance_method(sel!(activate));
    let legacy = NSApplication::class()
        .instance_method(sel!(activateIgnoringOtherApps:))
        .expect("legacy activation method");
    unsafe {
        if let Some(method) = modern {
            method.set_implementation(std::mem::transmute::<
                unsafe extern "C-unwind" fn(&NSApplication, objc2::runtime::Sel),
                objc2::runtime::Imp,
            >(activate));
        }
        legacy.set_implementation(std::mem::transmute::<
            unsafe extern "C-unwind" fn(&NSApplication, objc2::runtime::Sel, Bool),
            objc2::runtime::Imp,
        >(activate_legacy));
    }
    for (visible, focused) in [(true, false), (false, true), (true, true)] {
        ACTIVATIONS.store(0, Ordering::Relaxed);
        let _view = wry::WebViewBuilder::new()
            .with_visible(visible)
            .with_focused(focused)
            .build(&host)
            .expect("fixture webview");
        assert_eq!(
            ACTIVATIONS.load(Ordering::Relaxed) > 0,
            visible && focused,
            "visible={visible}, focused={focused}"
        );
    }
}
