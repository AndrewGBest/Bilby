//! Driving the store with a game controller.
//!
//! The TV layout is made for arrows, OK and Back, which is what a remote sends as
//! key presses. A game controller sends none: on a console-like device (a Steam
//! Deck or a Steam Machine in its game mode, a living-room computer with a pad and
//! no keyboard) the store could be seen and not used. So the controller is read
//! here, and what it does is handed to the window as the same key presses a remote
//! would have made: the D-pad and the left stick are the arrows, the lower button
//! (A on most pads, the cross on a PlayStation's) is OK, the right one (B, circle)
//! is Back.
//!
//! Only while the store's window is the one in front. A controller is read wherever
//! the pointer or the keyboard is, and the person playing a game Crumpet Store started
//! must not be moving about in Crumpet Store behind it. A window that cannot be asked
//! whether it is in front is taken not to be: hidden in the system tray on Wayland
//! there is no window to ask, and "yes" there would be the store pressed blind.
//!
//! Something else may be turning the controller into key presses already (Steam
//! does, outside a game, and also shows one controller as two): the same press from
//! a second controller in the same moment is counted once, and Settings can switch
//! the reading off altogether.
//!
//! [Tried on Arch on 2026-12-05 with a made-up controller (a device the kernel
//! presents as an Xbox pad, played by a script): in the TV layout right, down and
//! the lower button opened an app's page and the right button went back; with the
//! window not in front, nothing moved. Not tried with a controller in a hand, nor
//! on Windows or macOS.]

use crate::AppWindow;
use slint::platform::Key;
use slint::ComponentHandle;
use std::time::{Duration, Instant};

/// What a controller can say to the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
}

impl Press {
    /// The key a remote would have sent for it.
    fn key(self) -> slint::SharedString {
        match self {
            Press::Up => Key::UpArrow.into(),
            Press::Down => Key::DownArrow.into(),
            Press::Left => Key::LeftArrow.into(),
            Press::Right => Key::RightArrow.into(),
            Press::Ok => Key::Return.into(),
            Press::Back => Key::Escape.into(),
        }
    }

    fn is_a_direction(self) -> bool {
        !matches!(self, Press::Ok | Press::Back)
    }
}

/// What a controller did, as far as the store cares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Did {
    /// A button went down or came up.
    Button(Press, bool),
    /// The stick (or a D-pad that reports itself as one) moved: across, and up.
    /// Each from -1 to 1; `None` for the one that did not change.
    Stick(Option<f32>, Option<f32>),
}

/// How far a stick must be pushed to count as a direction, and how far it must come
/// back before it counts as let go: apart, so that a stick held near the edge of
/// either does not flutter between the two.
const PUSHED: f32 = 0.6;
const LET_GO: f32 = 0.35;

/// Held, a direction repeats as a held key does: after a pause, then steadily.
const BEFORE_REPEATING: Duration = Duration::from_millis(420);
const BETWEEN_REPEATS: Duration = Duration::from_millis(110);

/// One controller's state: where its stick is, and what is being held.
#[derive(Debug, Default)]
pub(crate) struct Pad {
    stick: (f32, f32),
    /// The direction the stick is in now, if it is pushed far enough to be one.
    leaning: Option<Press>,
    /// The direction held (by button or stick), since when, and when it last counted.
    held: Option<(Press, Instant, Instant)>,
}

impl Pad {
    /// Take in what the controller did. What comes back is a press to act on now.
    pub(crate) fn take(&mut self, did: Did, now: Instant) -> Option<Press> {
        match did {
            Did::Button(press, true) => {
                if press.is_a_direction() {
                    self.held = Some((press, now, now));
                }
                Some(press)
            }
            Did::Button(press, false) => {
                if self.held.is_some_and(|(held, _, _)| held == press) {
                    self.held = None;
                }
                None
            }
            Did::Stick(across, up) => {
                // (A value that is no number is no movement.)
                let number = |value: Option<f32>, was: f32| value.filter(|v| v.is_finite()).unwrap_or(was);
                self.stick = (number(across, self.stick.0), number(up, self.stick.1));
                let (x, y) = self.stick;
                // The stronger of the two ways it leans is the direction: a stick is
                // never pushed exactly up.
                let (far, way) = match x.abs() >= y.abs() {
                    true => (x.abs(), if x > 0.0 { Press::Right } else { Press::Left }),
                    false => (y.abs(), if y > 0.0 { Press::Up } else { Press::Down }),
                };
                let was = self.leaning;
                self.leaning = match was {
                    // Still leaning, unless it came most of the way back (or swung
                    // right over to another side).
                    Some(_) if far < LET_GO => None,
                    Some(before) if far >= PUSHED && way != before => Some(way),
                    Some(before) => Some(before),
                    None if far >= PUSHED => Some(way),
                    None => None,
                };
                match (was, self.leaning) {
                    (before, Some(way)) if before != Some(way) => {
                        self.held = Some((way, now, now));
                        Some(way)
                    }
                    (Some(before), None) => {
                        if self.held.is_some_and(|(held, _, _)| held == before) {
                            self.held = None;
                        }
                        None
                    }
                    _ => None,
                }
            }
        }
    }

    /// Time has passed with nothing new from the controller: a direction still held
    /// counts again, as a held key does.
    pub(crate) fn tick(&mut self, now: Instant) -> Option<Press> {
        let (press, since, last) = self.held?;
        let due = now.duration_since(since) >= BEFORE_REPEATING && now.duration_since(last) >= BETWEEN_REPEATS;
        if due {
            self.held = Some((press, since, now));
        }
        due.then_some(press)
    }

    /// The window is no longer in front: nothing goes on being held. (Where the stick
    /// is, is kept: one still pushed over when the window comes back is not a new
    /// push.)
    pub(crate) fn let_go(&mut self) {
        self.held = None;
    }
}

/// One controller shown as two (Steam shows the real one and one of its own
/// making) presses everything twice in the same moment: a press that another
/// controller made this short a time ago is that press again, and dropped.
const SAME_MOMENT: Duration = Duration::from_millis(40);

/// Is this press, from this controller, one that another controller has just made?
/// Remembers it if not. (`from` is any number that tells controllers apart.)
pub(crate) fn said_twice(last: &mut Option<(Press, usize, Instant)>, press: Press, from: usize, now: Instant) -> bool {
    let twice = last.is_some_and(|(was, by, at)| was == press && by != from && now.duration_since(at) <= SAME_MOMENT);
    if !twice {
        *last = Some((press, from, now));
    }
    twice
}

/// What one of the library's events means here. Buttons the store has no use for
/// (the triggers, the other two of the four) mean nothing.
fn read(event: &gilrs::EventType) -> Option<Did> {
    use gilrs::{Axis, Button, EventType};
    let button = |button: &Button| -> Option<Press> {
        Some(match button {
            Button::DPadUp => Press::Up,
            Button::DPadDown => Press::Down,
            Button::DPadLeft => Press::Left,
            Button::DPadRight => Press::Right,
            Button::South => Press::Ok,
            Button::East => Press::Back,
            _ => return None,
        })
    };
    match event {
        EventType::ButtonPressed(which, _) => Some(Did::Button(button(which)?, true)),
        EventType::ButtonReleased(which, _) => Some(Did::Button(button(which)?, false)),
        EventType::AxisChanged(Axis::LeftStickX | Axis::DPadX, value, _) => Some(Did::Stick(Some(*value), None)),
        EventType::AxisChanged(Axis::LeftStickY | Axis::DPadY, value, _) => Some(Did::Stick(None, Some(*value))),
        _ => None,
    }
}

/// What the thread that reads controllers is called, for whoever looks at threads.
const THREAD: &str = "gamepad"; // (not shown)

/// Read controllers for as long as the store runs, on a thread of its own, and hand
/// what they do to the window as key presses. Where controllers cannot be read at
/// all (no such thing on this system, or it is not allowed), nothing happens.
pub(crate) fn listen(ui: &AppWindow) {
    let weak = ui.as_weak();
    let started = std::thread::Builder::new().name(THREAD.into()).spawn(move || {
        let Ok(mut pads) = gilrs::Gilrs::new() else { return };
        let mut each: std::collections::HashMap<gilrs::GamepadId, Pad> = std::collections::HashMap::new();
        let mut last: Option<(Press, usize, Instant)> = None;
        loop {
            let event = pads.next_event_blocking(Some(Duration::from_millis(40)));
            let now = Instant::now();
            let mut pressed: Vec<Press> = Vec::new();
            match event {
                Some(event) if event.event == gilrs::EventType::Disconnected => {
                    each.remove(&event.id);
                }
                Some(event) => {
                    if let Some(did) = read(&event.event) {
                        let press = each.entry(event.id).or_default().take(did, now);
                        pressed.extend(press.filter(|press| !said_twice(&mut last, *press, event.id.into(), now)));
                    }
                }
                None => {}
            }
            // (Of several controllers holding a direction, one repeat a turn is enough.)
            let repeats: Vec<Press> = each.values_mut().filter_map(|pad| pad.tick(now)).collect();
            pressed.extend(repeats.first());
            if pressed.is_empty() {
                continue;
            }
            let (tell, sent) = std::sync::mpsc::channel::<bool>();
            let handed = weak.upgrade_in_event_loop(move |ui| {
                use slint::platform::WindowEvent;
                use slint::winit_030::WinitWindowAccessor;
                // Only while this window is the one in front, and the person has not
                // switched the controller off. Where the window cannot be asked (in
                // the tray on Wayland it is gone), it is not in front.
                let wanted = ui.global::<crate::Store>().get_gamepad();
                let in_front = wanted
                    && ui.window().is_visible()
                    && ui.window().with_winit_window(|window| window.has_focus()).unwrap_or(false);
                if in_front {
                    for press in pressed {
                        ui.window().dispatch_event(WindowEvent::KeyPressed { text: press.key() });
                        ui.window().dispatch_event(WindowEvent::KeyReleased { text: press.key() });
                    }
                }
                let _ = tell.send(in_front);
            });
            // The window is gone: so is the reason to listen.
            if handed.is_err() {
                return;
            }
            // Behind another window, whatever is held is let go of: a direction held
            // while a game was started must not run on when the store comes back.
            if sent.recv_timeout(Duration::from_secs(2)) == Ok(false) {
                each.values_mut().for_each(Pad::let_go);
            }
        }
    });
    // (No thread to be had: the store works as it did without a controller.)
    let _ = started;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_arrows_ok_and_back() {
        let mut pad = Pad::default();
        let now = Instant::now();
        assert_eq!(pad.take(Did::Button(Press::Ok, true), now), Some(Press::Ok));
        assert_eq!(pad.take(Did::Button(Press::Ok, false), now), None);
        assert_eq!(pad.take(Did::Button(Press::Back, true), now), Some(Press::Back));
        // OK and Back do not repeat, however long they are held.
        assert_eq!(pad.tick(now + Duration::from_secs(5)), None);
        // A direction does: after a pause, then steadily, until it is let go.
        assert_eq!(pad.take(Did::Button(Press::Down, true), now), Some(Press::Down));
        assert_eq!(pad.tick(now + Duration::from_millis(200)), None);
        assert_eq!(pad.tick(now + Duration::from_millis(430)), Some(Press::Down));
        assert_eq!(pad.tick(now + Duration::from_millis(470)), None);
        assert_eq!(pad.tick(now + Duration::from_millis(545)), Some(Press::Down));
        assert_eq!(pad.take(Did::Button(Press::Down, false), now + Duration::from_millis(600)), None);
        assert_eq!(pad.tick(now + Duration::from_secs(2)), None);
        // What a remote would have sent for each.
        assert_eq!(Press::Up.key(), slint::SharedString::from(Key::UpArrow));
        assert_eq!(Press::Ok.key(), slint::SharedString::from(Key::Return));
        assert_eq!(Press::Back.key(), slint::SharedString::from(Key::Escape));
    }

    #[test]
    fn a_stick_is_a_direction_once_pushed_and_until_it_comes_back() {
        let mut pad = Pad::default();
        let now = Instant::now();
        // A nudge is nothing; a push is one press, not one for every step of the way.
        assert_eq!(pad.take(Did::Stick(Some(0.3), None), now), None);
        assert_eq!(pad.take(Did::Stick(Some(0.7), None), now), Some(Press::Right));
        assert_eq!(pad.take(Did::Stick(Some(0.9), None), now), None);
        assert_eq!(pad.take(Did::Stick(Some(1.0), None), now), None);
        // Wavering near where it began to count does not make it count again.
        assert_eq!(pad.take(Did::Stick(Some(0.5), None), now), None);
        assert_eq!(pad.take(Did::Stick(Some(0.65), None), now), None);
        // Held there it repeats; let go, it stops, and the next push counts anew.
        assert_eq!(pad.tick(now + Duration::from_millis(500)), Some(Press::Right));
        assert_eq!(pad.take(Did::Stick(Some(0.1), None), now + Duration::from_millis(520)), None);
        assert_eq!(pad.tick(now + Duration::from_secs(3)), None);
        assert_eq!(pad.take(Did::Stick(Some(-0.8), None), now), Some(Press::Left));
        assert_eq!(pad.take(Did::Stick(Some(0.0), None), now), None);
        // Up is up (the library's "up" is the positive way), and the stronger lean wins.
        assert_eq!(pad.take(Did::Stick(None, Some(0.9)), now), Some(Press::Up));
        assert_eq!(pad.take(Did::Stick(Some(0.4), None), now), None, "a little sideways is still up");
        // Swung right over to another side without coming back: that side, at once.
        assert_eq!(pad.take(Did::Stick(Some(1.0), Some(0.2)), now), Some(Press::Right));
        assert_eq!(pad.take(Did::Stick(Some(0.0), Some(-1.0)), now), Some(Press::Down));
        // Behind another window, nothing goes on being held; and the stick, still
        // pushed over when the window comes back, is not a new push.
        pad.let_go();
        assert_eq!(pad.tick(now + Duration::from_secs(3)), None);
        assert_eq!(pad.take(Did::Stick(Some(0.05), Some(-0.95)), now), None);
        // A value that is no number moves nothing.
        assert_eq!(pad.take(Did::Stick(Some(f32::NAN), Some(f32::NAN)), now), None);
        assert_eq!(pad.take(Did::Stick(Some(0.0), Some(0.0)), now), None);
        assert_eq!(pad.take(Did::Stick(Some(f32::NAN), None), now), None);
        assert_eq!(pad.take(Did::Stick(Some(-1.0), None), now), Some(Press::Left));
    }

    #[test]
    fn one_controller_shown_as_two_presses_once() {
        let now = Instant::now();
        let mut last = None;
        assert!(!said_twice(&mut last, Press::Ok, 0, now));
        // The same press from the other one, in the same moment: that press again.
        assert!(said_twice(&mut last, Press::Ok, 1, now + Duration::from_millis(5)));
        // The same controller pressing again quickly is a second press.
        assert!(!said_twice(&mut last, Press::Ok, 0, now + Duration::from_millis(20)));
        // Another press, or the same one later, from the other controller is its own.
        assert!(!said_twice(&mut last, Press::Down, 1, now + Duration::from_millis(25)));
        assert!(!said_twice(&mut last, Press::Down, 0, now + Duration::from_millis(400)));
    }

    /// (An event of a button or a stick carries the device's own number for it, which
    /// the library gives no way to make up: those are read by `read` and tried
    /// through `Pad` above. What needs no such number is tried here.)
    #[test]
    fn events_that_are_not_a_press_mean_nothing() {
        use gilrs::EventType;
        for event in [EventType::Connected, EventType::Disconnected, EventType::Dropped] {
            assert_eq!(read(&event), None, "{event:?}");
        }
    }
}
