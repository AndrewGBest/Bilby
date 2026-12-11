//! What draws the window, and whether it has a graphics card to do it with.
//!
//! Crumpet Store is drawn by Skia, which uses the graphics card where it can and
//! otherwise draws everything itself, on the processor. On a small TV box or in a
//! virtual machine that second way is many times slower, and a page that glides on
//! one device stutters on another with nothing to say why. So what was chosen is
//! said when the store starts and on the device's own page, and where it is drawing
//! without a graphics card the costly things are left out: movement, and the wide
//! fades of colour (`Theme.plain`).
//!
//! Skia does not say which of its ways it took. With OpenGL the driver is asked
//! its name, which settles it ("llvmpipe" is Mesa drawing in software). Otherwise
//! there is no asking: a virtual machine has a graphics device and a Vulkan that
//! is drawn on the processor all the same (seen on this project's test machine,
//! which was first taken for having a graphics card). So it is measured: a moment
//! after the start one frame is drawn and timed, and a frame that takes long for
//! its size is slow drawing, whatever does it.
//!
//! [The measure that divides the two, `SLOW_MS_PER_MEGAPIXEL`, was set from that one
//! machine: 45 ms for a million pixels there, 125 with the plain software renderer.
//! No real graphics card was at hand to see how far under it one stays.]

use crate::{App, AppWindow, Store, Theme};
use slint::{ComponentHandle, Model};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// What is known of the drawing: the words for it, and whether it is done without a
/// graphics card though nobody asked for that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drawing {
    pub says: String,
    pub slow: bool,
}

/// A frame slower than this for each million pixels is drawn without the help of a
/// graphics card, or with one too weak to move a page smoothly.
const SLOW_MS_PER_MEGAPIXEL: f64 = 25.0;

/// From how long one frame of `pixels` took to draw.
pub(crate) fn measured(known: &Drawing, millis: f64, pixels: f64) -> Drawing {
    let slow = pixels > 0.0 && millis / (pixels / 1_000_000.0) > SLOW_MS_PER_MEGAPIXEL;
    if slow == known.slow {
        return known.clone();
    }
    let how = if slow { crate::l("Skia, without a graphics card") } else { crate::l("Skia, on the graphics card") };
    Drawing { says: how.to_string(), slow }
}

/// From what the person set (`SLINT_BACKEND`) and whether there is a graphics device.
pub(crate) fn guess(backend: Option<&str>, has_device: bool) -> Drawing {
    let backend = backend.unwrap_or_default().to_ascii_lowercase();
    if backend.contains("software") {
        // Asked for (the tests and the pictures in the docs do): drawn in full.
        return Drawing { says: crate::l("Slint's software renderer").to_string(), slow: false };
    }
    if backend.contains("femtovg") {
        return Drawing { says: "FemtoVG".to_string(), slow: false }; // (not shown)
    }
    if has_device {
        Drawing { says: crate::l("Skia, on the graphics card").to_string(), slow: false }
    } else {
        Drawing { says: crate::l("Skia, without a graphics card").to_string(), slow: true }
    }
}

/// From the name an OpenGL driver gives itself.
pub(crate) fn of_opengl(renderer: &str) -> Drawing {
    let name = renderer.to_ascii_lowercase();
    const SOFTWARE: [&str; 5] = ["llvmpipe", "softpipe", "swrast", "swiftshader", "software rasterizer"]; // (not shown)
    let slow = SOFTWARE.iter().any(|software| name.contains(software));
    let how = if slow { crate::l("Skia, without a graphics card") } else { crate::l("Skia, on the graphics card") };
    Drawing { says: format!("{how} (OpenGL: {renderer})"), slow }
}

fn has_graphics_device() -> bool {
    if !cfg!(target_os = "linux") {
        // Elsewhere there is one, as far as can be told from here.
        return true;
    }
    std::fs::read_dir("/dev/dri").is_ok_and(|mut nodes| {
        nodes.any(|node| node.is_ok_and(|node| node.file_name().to_string_lossy().starts_with("renderD")))
    })
}

impl App {
    /// Say what is drawing the window, and leave out what it cannot do smoothly.
    pub(crate) fn show_drawing(&self, ui: &AppWindow, drawing: &Drawing) {
        eprintln!("crumpet-store: drawn with {}", drawing.says);
        // `CRUMPET_PLAIN` tries the plain look on a machine that has a graphics card.
        let slow = drawing.slow || std::env::var_os("CRUMPET_PLAIN").is_some(); // (not shown)
        self.slow_drawing.store(slow, Ordering::SeqCst);
        ui.global::<Store>().set_drawn_by(drawing.says.as_str().into());
        ui.global::<Theme>().set_plain(slow);
        if slow {
            ui.global::<Theme>().set_reduce_motion(true);
        }
        // On the device's page, among what is known of the device: put there now,
        // and again whenever that page is filled in (`show_system`).
        let store = ui.global::<Store>();
        let name = crate::l("Drawn with");
        let mut facts: Vec<crate::Fact> = store.get_system_facts().iter().filter(|fact| fact.name != name).collect();
        facts.push(crate::Fact { name, value: drawing.says.as_str().into() });
        store.set_system_facts(slint::ModelRc::new(slint::VecModel::from(facts)));
    }

    /// At start: what can be told before the first frame, and, once the window has
    /// been set up for drawing, what the driver says of itself.
    pub(crate) fn watch_drawing(self: &Arc<Self>, ui: &AppWindow) {
        let backend = std::env::var("SLINT_BACKEND").ok(); // (not shown)
        let guessed = guess(backend.as_deref(), has_graphics_device());
        self.show_drawing(ui, &guessed);
        // Asked for by name, it is what it is; otherwise one frame is timed, once
        // the first page is up.
        let named =
            backend.as_deref().is_some_and(|backend| backend.contains("software") || backend.contains("femtovg"));
        if !named && !guessed.slow {
            let (app, weak) = (self.clone(), ui.as_weak());
            slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
                let Some(ui) = weak.upgrade() else { return };
                // (The first of two warms up whatever is made at a first drawing.)
                let _ = ui.window().take_snapshot();
                let began = std::time::Instant::now();
                let Ok(frame) = ui.window().take_snapshot() else { return };
                let millis = began.elapsed().as_secs_f64() * 1000.0;
                let found = measured(&guessed, millis, frame.width() as f64 * frame.height() as f64);
                if found != guessed {
                    app.show_drawing(&ui, &found);
                }
            });
        }
        let (app, weak) = (self.clone(), ui.as_weak());
        // (Refused where the renderer has no such thing to tell: the guess stands.)
        let _ = ui.window().set_rendering_notifier(move |state, api| {
            let (slint::RenderingState::RenderingSetup, slint::GraphicsAPI::NativeOpenGL { get_proc_address }) =
                (state, api)
            else {
                return;
            };
            let get_string = get_proc_address(c"glGetString");
            if get_string.is_null() {
                return;
            }
            const GL_RENDERER: u32 = 0x1F01;
            // SAFETY: `glGetString` of the OpenGL the window is drawn with, whose
            // context is current while this is called; it returns a string that
            // lives as long as the context, or null.
            let name = unsafe {
                let get_string: unsafe extern "system" fn(u32) -> *const std::ffi::c_char =
                    std::mem::transmute(get_string);
                let name = get_string(GL_RENDERER);
                if name.is_null() {
                    return;
                }
                std::ffi::CStr::from_ptr(name).to_string_lossy().into_owned()
            };
            let (app, weak) = (app.clone(), weak.clone());
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    app.show_drawing(&ui, &of_opengl(&name));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_without_a_graphics_card_is_known_for_what_it_is() {
        // Mesa drawing in software calls itself llvmpipe.
        assert!(of_opengl("llvmpipe (LLVM 21.1.6, 256 bits)").slow);
        let real = of_opengl("Mesa Intel(R) UHD Graphics 630 (CFL GT2)");
        assert!(!real.slow && real.says.contains("Mesa Intel(R) UHD Graphics 630"));
        // No graphics device at all: slow, whatever Skia turns to.
        assert!(guess(None, false).slow);
        assert!(!guess(None, true).slow);
        // Asked for by name (a test, a picture for the docs): drawn in full.
        assert!(!guess(Some("winit-software"), false).slow);
        // A graphics device that is there, and frames that take long all the same
        // (a virtual machine's Vulkan, drawn on the processor): 41 ms for 1280×720.
        let there = guess(None, true);
        assert!(measured(&there, 41.0, 1280.0 * 720.0).slow);
        assert_eq!(measured(&there, 6.0, 1920.0 * 1080.0), there);
    }
}
