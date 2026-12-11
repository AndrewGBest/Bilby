//! The icon in the system tray, where Crumpet Store waits when its window is closed.

#[cfg(not(target_os = "android"))]
use crate::pictures::own_icon;
use crate::{instance, App, AppWindow, Store, StoreTray};
use slint::ComponentHandle;
use std::sync::Arc;

thread_local! {
    /// The store's icon in the system tray, where there is a tray to put it in.
    pub(crate) static TRAY: std::cell::RefCell<Option<StoreTray>> = const { std::cell::RefCell::new(None) };
}

/// Show the tray icon, or take it away. With it showing, closing the window leaves
/// the store running there.
pub(crate) fn show_tray(on: bool) {
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            tray.set_kept(on);
        }
    });
}

/// Is the store's icon in the system tray right now?
pub(crate) fn tray_showing() -> bool {
    TRAY.with(|tray| tray.borrow().as_ref().is_some_and(|tray| tray.get_kept()))
}

/// Open the window again, from the tray or because the store was started a second time.
/// `token` is what the launcher gave a second start (see `instance::with_token`):
/// with it the window may come to the front, and the launcher knows it has.
pub(crate) fn bring_back(ui: &AppWindow, app: &Arc<App>, token: Option<&str>) {
    let hidden = !ui.window().is_visible();
    if let (true, Some(token)) = (hidden, token) {
        // Closed to the tray, there is no window: the one made now presents the
        // token itself, read from where a first start finds its own.
        std::env::set_var("XDG_ACTIVATION_TOKEN", token); // (not shown)
    }
    let _ = ui.show();
    ui.window().set_minimized(false);
    if let (false, Some(token)) = (hidden, token) {
        // Still open, behind something else (a TV's home screen).
        #[cfg(target_os = "linux")]
        crate::activation::wayland_activation(ui, |activation| activation.activate(token));
    }
    app.window_opened(ui);
}

#[cfg(not(target_os = "android"))]
pub(crate) fn set_up_tray(ui: &AppWindow, app: &Arc<App>) {
    if !instance::has_a_tray() {
        return;
    }
    let Ok(tray) = StoreTray::new() else { return };
    tray.set_picture(own_icon());
    let (opened, weak) = (app.clone(), ui.as_weak());
    tray.on_open(move || {
        if let Some(ui) = weak.upgrade() {
            bring_back(&ui, &opened, None);
        }
    });
    let (checking, weak) = (app.clone(), ui.as_weak());
    tray.on_check(move || {
        if let Some(ui) = weak.upgrade() {
            checking.check_everything(&ui);
        }
    });
    let (leaving, weak) = (app.clone(), ui.as_weak());
    tray.on_quit(move || {
        // Not while something is being installed: quitting would cut it off. The
        // window comes back and says so instead.
        if let Some(ui) = weak.upgrade().filter(|ui| leaving.working(ui)) {
            bring_back(&ui, &leaving, None);
            leaving.toast(&ui, "Something is still being installed. Quit Crumpet Store when it has finished.", true);
            return;
        }
        show_tray(false);
        let _ = slint::quit_event_loop();
    });
    tray.set_kept(!app.state().settings.quit_on_close);
    TRAY.with(|kept| *kept.borrow_mut() = Some(tray));
    ui.global::<Store>().set_tray_available(true);
    // Closing the window hides it either way. With the icon in the tray the store
    // goes on running there; without it, nothing is left and the program ends.
    let (closing, weak) = (app.clone(), ui.as_weak());
    ui.window().on_close_requested(move || {
        // The first time: which is it to be? The window stays for the answer.
        if weak.upgrade().is_some_and(|ui| closing.ask_about_closing(&ui)) {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        if tray_showing() {
            closing.window_closed_to_tray();
            return slint::CloseRequestResponse::HideWindow;
        }
        // With no icon in the tray, closing ends the program: not while something
        // is being installed, which that would cut off.
        if let Some(ui) = weak.upgrade().filter(|ui| closing.working(ui)) {
            closing.toast(&ui, "Something is still being installed. Close Crumpet Store when it has finished.", true);
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        slint::CloseRequestResponse::HideWindow
    });
}
