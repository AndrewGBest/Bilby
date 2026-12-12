//! Driving the app without a person: replaying a script, then a screenshot and a
//! report of what is on screen. How the screenshots are made and how the real program
//! is tested.

use crate::{AppWindow, Shell, Store};
use slint::{ComponentHandle, Model, SharedString};
use std::path::PathBuf;

/// Replays scripted input through the window exactly as real key presses and clicks
/// would arrive, one step every 250 ms, then saves a frame and quits. This is how the
/// interfaces are exercised headlessly (CI, documentation screenshots).
pub(crate) fn screenshot_after_script(
    ui: &AppWindow,
    app: std::sync::Arc<crate::App>,
    script: Vec<String>,
    settle_ms: u64,
    path: PathBuf,
    report: Option<PathBuf>,
) {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    let settle = std::time::Duration::from_millis(if settle_ms == 0 { 600 } else { settle_ms });
    let weak = ui.as_weak();
    let mut steps = script.into_iter().filter(|s| !s.is_empty());
    let timer = std::rc::Rc::new(slint::Timer::default());
    let timer_handle = timer.clone();
    // How long the window takes to draw itself after each press of the script, to
    // put a number on "it feels choppy": a whole frame drawn the moment a key has
    // been handled. Asked for with CRUMPET_TIME_STEPS, since drawing an extra frame
    // per step is not what a picture or a test wants. (Under `scripts/try.sh` the
    // drawing is done in software: the numbers compare one build with another on
    // one machine, and say nothing of a TV's own speed.)
    let timing = std::env::var_os("CRUMPET_TIME_STEPS").is_some(); // (not shown)
    let mut drawn: Vec<f64> = Vec::new();
    // And how long the step itself took: the key taken in and everything that
    // follows from it at once, before anything is drawn.
    let mut handled: Vec<f64> = Vec::new();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(250), move || {
        let Some(ui) = weak.upgrade() else { return };
        let window = ui.window();
        let key = |text: SharedString| {
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
        };
        let began = std::time::Instant::now();
        match steps.next() {
            Some(step) => match step.as_str() {
                "up" => key(Key::UpArrow.into()),
                "down" => key(Key::DownArrow.into()),
                "left" => key(Key::LeftArrow.into()),
                "right" => key(Key::RightArrow.into()),
                "ok" => key(Key::Return.into()),
                "back" => key(Key::Escape.into()),
                "tab" => key(Key::Tab.into()),
                "wait" => {}
                other => {
                    if let Some((x, y)) = other.strip_prefix("click:").and_then(|p| p.split_once(',')) {
                        let position = slint::LogicalPosition::new(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                        window.dispatch_event(WindowEvent::PointerMoved { position });
                        window
                            .dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
                        window.dispatch_event(WindowEvent::PointerReleased {
                            position,
                            button: PointerEventButton::Left,
                        });
                    } else if let Some((x, y)) = other.strip_prefix("wheel:").and_then(|p| p.split_once(',')) {
                        // The wheel turned down a good way, with the pointer here.
                        let position = slint::LogicalPosition::new(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                        window.dispatch_event(WindowEvent::PointerMoved { position });
                        window.dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -300.0 });
                    } else if let Some(index) = other.strip_prefix("video:") {
                        ui.global::<Store>().invoke_play_video(index.parse().unwrap_or(0));
                    } else if let Some(section) = other.strip_prefix("section:") {
                        // A section of Settings by its number, as its chips are in order.
                        ui.global::<Store>().set_settings_section(section.parse().unwrap_or(0));
                    } else if let Some(title) = other.strip_prefix("category:") {
                        // A category by its name, with `_` for the spaces in it.
                        let title: slint::SharedString = title.replace('_', " ").into();
                        ui.global::<Store>().set_category(title.clone());
                        ui.global::<Store>().invoke_browse_category(title);
                    } else if let Some(id) = other.strip_prefix("remove:") {
                        // Uninstall, as the Library's button does once it is confirmed.
                        ui.global::<Store>().invoke_remove_from_library(id.into());
                    } else if other == "find-apps" {
                        ui.global::<Store>().invoke_find_apps();
                    } else if let Some(id) = other.strip_prefix("update:") {
                        ui.global::<Store>().invoke_update_app(id.into());
                    } else if let Some(state) = other.strip_prefix("show:") {
                        // An app's page as it is at a moment that is hard to catch
                        // or to bring about for a picture: part way through an
                        // install, paused, waiting, failed, still being looked up,
                        // or with its source not answering. Only what the page
                        // shows is set; nothing is installed.
                        let store = ui.global::<Store>();
                        const GONE: &str = "Its source did not answer."; // (not shown)
                        let log = "Asked the source for its files\nOne file, 41.0 MB; 213 GB free here\nThis device stays on until it is done\nFetching tidewave-3.4.0-x86_64.AppImage"; // (not shown)
                        match state {
                            "installing" | "locked" => {
                                store.set_install_state(1);
                                store.set_install_progress(0.41);
                                store.set_install_live(log.into());
                                store.set_install_locked(state == "locked");
                                if state == "locked" {
                                    store.set_install_step(crate::text::l(
                                        "Installing it. Your system asks for your password…",
                                    ));
                                }
                            }
                            "paused" => {
                                store.set_install_state(4);
                                store.set_install_progress(0.41);
                                store.set_install_live(log.into());
                            }
                            "queued" => store.set_queued(true),
                            "failed" => {
                                store.set_install_state(3);
                                store.set_install_message("Not enough room: it needs 79 GB and 61 GB are free.".into()); // (not shown)
                                store.set_install_log(log.into());
                            }
                            "loading" => store.set_details_loading(true),
                            "error" => store.set_details_error(GONE.into()),
                            _ => eprintln!("unknown state \"{state}\""),
                        }
                        app.show_glance(&store);
                    } else if other == "pause" {
                        // Pause the install under way, as its Pause button does.
                        ui.global::<Store>().invoke_pause_install();
                    } else if let Some(id) = other.strip_prefix("resume:") {
                        ui.global::<Store>().invoke_resume_install(id.into());
                    } else if let Some(index) = other.strip_prefix("translate:") {
                        // The same callback a review's "Translate" calls.
                        ui.global::<Store>().invoke_translate_review(index.parse().unwrap_or(0));
                    } else if let Some(how) = other.strip_prefix("cloud-saves:") {
                        // The open GOG game's saves: "look", or "sync" (asking where both changed).
                        match how {
                            "look" => ui.global::<Store>().invoke_cloud_saves_look(),
                            _ => ui.global::<Store>().invoke_cloud_saves_sync(0),
                        }
                    } else if other == "launch" {
                        // Start the app on the page, as its "Open" button does.
                        ui.global::<Store>().invoke_launch();
                    } else if other == "gog-phone" {
                        // The TV's "sign in to GOG with your phone", as its row does.
                        ui.global::<Store>().invoke_gog_signin_phone();
                    } else if other == "yes" || other == "no" {
                        // The answer to the question on screen, as its buttons give it.
                        ui.global::<Store>().invoke_gate_answer(other == "yes");
                    } else if let Some(index) = other.strip_prefix("install:") {
                        // The same callback the Install button calls; independent of layout.
                        ui.global::<Store>().invoke_install(index.parse().unwrap_or(0));
                    } else if let Some(text) = other.strip_prefix("text:") {
                        for c in text.chars() {
                            key(c.to_string().into());
                        }
                    } else {
                        eprintln!("unknown script step \"{other}\"");
                    }
                }
            },
            None => {
                timer_handle.stop();
                let weak = ui.as_weak();
                let path = path.clone();
                let report = report.clone();
                let timings = timings(&drawn, &handled);
                // The picture is taken once the page has had its moment to settle
                // and nothing it is waiting for is still out: a look for updates, a
                // search, an app's page loading. A fixed wait alone took the picture
                // before the start-up's look for updates had answered, on a slow
                // machine (CI's, once: "0 updates" where there was one). Not for
                // ever: after twenty seconds it is taken as it is.
                let began = std::time::Instant::now();
                let waiting = std::rc::Rc::new(slint::Timer::default());
                let stop = waiting.clone();
                waiting.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), move || {
                    let Some(ui) = weak.upgrade() else { return };
                    let store = ui.global::<Store>();
                    let out = store.get_checking_updates() || store.get_searching() || store.get_details_loading();
                    let waited = began.elapsed();
                    if waited < settle || (out && waited < std::time::Duration::from_secs(20)) {
                        return;
                    }
                    stop.stop();
                    let result = ui.window().take_snapshot().map_err(|e| e.to_string()).and_then(|pixels| {
                        let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                        let mut encoder =
                            png::Encoder::new(std::io::BufWriter::new(file), pixels.width(), pixels.height());
                        encoder.set_color(png::ColorType::Rgba);
                        encoder.set_depth(png::BitDepth::Eight);
                        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
                        writer.write_image_data(pixels.as_bytes()).map_err(|e| e.to_string())
                    });
                    if let Err(e) = result {
                        eprintln!("screenshot failed: {e}");
                    }
                    if let Some(report) = &report {
                        if let Err(e) = std::fs::write(report, describe(&ui) + &timings) {
                            eprintln!("report failed: {e}");
                        }
                    }
                    let _ = slint::quit_event_loop();
                });
                return;
            }
        }
        if timing {
            handled.push(began.elapsed().as_secs_f64() * 1000.0);
            let began = std::time::Instant::now();
            let _ = window.take_snapshot();
            drawn.push(began.elapsed().as_secs_f64() * 1000.0);
        }
    });
}

/// The frames timed after each step, as lines for the report: how many, the usual
/// one, the slowest, and how often and for how long the pages were made again.
fn timings(drawn: &[f64], handled: &[f64]) -> String {
    if drawn.is_empty() {
        return String::new();
    }
    let mut sorted = drawn.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let (count, time) = crate::pages::refreshes();
    let mut steps = handled.to_vec();
    steps.sort_by(|a, b| a.total_cmp(b));
    let most = steps.last().copied().unwrap_or_default();
    format!(
        "step_ms_median={:.2}\nstep_ms_mean={:.2}\nstep_ms_max={most:.2}\ntimed_steps={}\nframe_ms_median={:.1}\nframe_ms_mean={:.1}\nframe_ms_max={:.1}\nrefreshes={count}\nrefresh_ms_total={:.1}\n",
        steps.get(steps.len() / 2).copied().unwrap_or_default(),
        steps.iter().sum::<f64>() / steps.len().max(1) as f64,
        sorted.len(),
        sorted[sorted.len() / 2],
        sorted.iter().sum::<f64>() / sorted.len() as f64,
        sorted[sorted.len() - 1],
        time,
    )
}

/// What the interface is showing, as `key=value` lines. Lets a script check the real,
/// threaded application from outside.
pub(crate) fn describe(ui: &AppWindow) -> String {
    let store = ui.global::<Store>();
    let shell = match ui.get_effective() {
        Shell::Desktop => "desktop",
        Shell::Mobile => "mobile",
        Shell::Tv => "tv",
    };
    let first_option = store.get_options().row_data(0).map(|o| o.label.to_string()).unwrap_or_default();
    [
        format!("shell={shell}"),
        format!("page={}", store.get_page()),
        format!("details_open={}", store.get_details_open()),
        format!("details_loading={}", store.get_details_loading()),
        format!("details_error={}", store.get_details_error()),
        format!("app={}", store.get_app().id),
        format!("options={}", store.get_options().row_count()),
        format!("first_option={first_option}"),
        format!("hidden={}", store.get_hidden().row_count()),
        format!("installed_version={}", store.get_installed_version()),
        format!("played={}", store.get_played()),
        format!("cloud_saves={}", store.get_cloud_saves()),
        format!("install_state={}", store.get_install_state()),
        format!("install_message={}", store.get_install_message()),
        format!("release_date={}", store.get_release_date()),
        format!("release_age={}", store.get_release_age()),
        format!("torrent_status={}", store.get_torrent_status()),
        format!("torrent_offer={}", store.get_torrent_offer()),
        format!("verdict={}", store.get_verdict().iter().map(|b| b.text.to_string()).collect::<Vec<_>>().join(" | ")),
        format!("safety_open={}", store.get_safety_open()),
        format!("health={}", store.get_health()),
        format!("news={}", store.get_news().iter().map(|n| n.title.to_string()).collect::<Vec<_>>().join(" | ")),
        format!("runs={} {}", store.get_runs_state(), store.get_runs()),
        format!("warning={}", store.get_warning().replace('\n', " / ")),
        format!("source_notes={}", store.get_source_notes()),
        // Each review's first words, with whether it can be and has been translated.
        format!(
            "reviews={}",
            store
                .get_reviews()
                .iter()
                .map(|r| {
                    let words: String = r.text.chars().take(60).collect();
                    let state = match (r.translated, r.translatable) {
                        (true, _) => "translated",      // (not shown)
                        (false, true) => "can be",      // (not shown)
                        (false, false) => "as written", // (not shown)
                    };
                    format!("[{state}] {}", words.replace('\n', " "))
                })
                .collect::<Vec<_>>()
                .join(" | ")
        ),
        format!("language_packs={}", store.get_language_packs()),
        format!("similar={}", store.get_similar().iter().map(|c| c.name.to_string()).collect::<Vec<_>>().join(" | ")),
        format!("similar_kind={}", store.get_similar_kind()),
        // The day's picks and Home's rows, for seeing what a layout offers.
        format!("picks={}", store.get_picks().iter().map(|c| c.name.to_string()).collect::<Vec<_>>().join(" | ")),
        format!(
            "sections={}",
            store.get_sections().iter().map(|s| s.title.to_string()).collect::<Vec<_>>().join(" | ")
        ),
        format!("tv_rows={}", store.get_tv_rows().iter().map(|s| s.title.to_string()).collect::<Vec<_>>().join(" | ")),
        format!("results={}", store.get_results().row_count()),
        format!("searching={}", store.get_searching()),
        format!("library={}", store.get_library().row_count()),
        format!("updates={}", store.get_updates_count()),
        format!("updates_waiting={}", store.get_updates_waiting()),
        format!("checking_updates={}", store.get_checking_updates()),
        format!("updating={}", store.get_updating_id()),
        format!("store_update={}", store.get_store_update()),
        format!("system={}", store.get_system_name()),
        format!("system_state={}", store.get_system_state()),
        format!("system_headline={}", store.get_system_headline()),
        format!("system_updates={}", store.get_system_updates().row_count()),
        format!("toast={}", store.get_toast()),
    ]
    .join("\n")
        + "\n"
}
