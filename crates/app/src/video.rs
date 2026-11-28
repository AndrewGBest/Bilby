//! Playing a store's trailer in the store's own window.
//!
//! The stream is fetched a piece at a time and decoded here, away from the
//! interface: the pictures by OpenH264, the sound by Symphonia's AAC decoder. Decoded
//! pictures wait in a short queue; a timer on the interface's side shows each one when
//! its moment comes, by a clock that starts with the first picture and the sound.
//!
//! This is a player for trailers, not a media player: it plays from the start to the
//! end, or until it is closed. There is no seeking and no pause. Pictures are decoded
//! on the processor, at 720 lines at most.
//!
//! [Tried against Steam's trailers on Linux. Not on Windows or macOS, and never where
//! there is a sound device: the machine it was written on has none.]
//!
//! Not part of the Android app, because no store shown there has videos: Steam's games
//! do not run on it. [It was built for Android once, to see what it takes: the sound
//! and decoder libraries moved out of the desktop-only part of Cargo.toml, and the
//! oldest Android raised from 7 to 8 (`min_sdk_version = 26`), which is where the
//! sound system they use begins. Never run there.]

use crate::{App, AppWindow, Store};
use bilby_core::http::Http;
use bilby_core::video::{self, Codec};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A decoded picture and the moment in the video it belongs to.
struct Frame {
    at: Duration,
    pixels: SharedPixelBuffer<Rgba8Pixel>,
}

/// What the interface's side holds while a video plays.
struct Player {
    /// Raised to stop the fetching and decoding.
    stop: Arc<AtomicBool>,
    frames: Receiver<Frame>,
    /// The next picture, taken from the queue and not yet due.
    waiting: Option<Frame>,
    /// When the first picture was shown: the clock everything else goes by.
    started: Option<Instant>,
    /// Why the pictures stopped, when they stopped for a fault.
    failed: Arc<Mutex<Option<String>>>,
    sound: Option<Sound>,
    /// Where the video is, to hand to another player if this one cannot play it.
    url: String,
    _timer: slint::Timer,
}

struct Sound {
    // Dropping the stream ends the sound.
    _stream: rodio::OutputStream,
    sink: Arc<rodio::Sink>,
}

thread_local! {
    // The timer and the sound's device belong to the interface's thread.
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
}

/// A number for each piece fetched, so that two never share a file.
static FETCHED: AtomicU64 = AtomicU64::new(0);

/// Fetch one piece of a stream. Pieces are small; each is kept only long enough to read.
fn fetch(http: &dyn Http, folder: &Path, url: &str, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let file = folder.join(format!("piece-{}-{}", std::process::id(), FETCHED.fetch_add(1, Ordering::SeqCst)));
    let fetched = http.download(url, &file, &mut |_, _| !stop.load(Ordering::SeqCst));
    let bytes = fetched.map_err(|e| e.to_string()).and_then(|_| std::fs::read(&file).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&file);
    bytes
}

/// Fetch and decode the pictures, one piece after another, into the queue. The queue
/// is short, so this waits whenever it is a few pictures ahead of what is on screen.
fn pictures(
    http: &dyn Http,
    folder: &Path,
    list: &video::Playlist,
    frames: &SyncSender<Frame>,
    stop: &AtomicBool,
) -> Result<(), String> {
    use openh264::formats::YUVSource;
    let track =
        video::track(&fetch(http, folder, &list.init, stop)?).ok_or("its video is of a kind Bilby cannot read")?;
    let Codec::H264 { sets, length_size, .. } = &track.codec else {
        return Err("its video is of a kind Bilby cannot decode".to_string());
    };
    // The decoder is left to hold pictures back until their turn: a stream stores some
    // of them ahead of when they are shown, and one made to give up each picture at
    // once loses its place after the first few.
    let unhurried = openh264::decoder::DecoderConfig::new().flush_after_decode(openh264::decoder::Flush::NoFlush);
    let mut decoder = openh264::decoder::Decoder::with_api_config(openh264::OpenH264API::from_source(), unhurried)
        .map_err(|e| e.to_string())?;
    // The decoder's settings go in ahead of the first picture of every piece: each
    // piece starts with a whole picture, so each can be decoded from there.
    let settings: Vec<u8> = sets.iter().flat_map(|set| [&[0, 0, 0, 1][..], set].concat()).collect();
    // Pictures come out in the order they are shown, each lasting as long as the
    // samples say: the clock is counted in the track's own ticks.
    let mut ticks = 0u64;
    let mut send = |yuv: &openh264::decoder::DecodedYUV<'_>, lasts: u32| -> bool {
        let (width, height) = yuv.dimensions();
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width as u32, height as u32);
        yuv.write_rgba8(pixels.make_mut_bytes());
        let at = Duration::from_micros(ticks * 1_000_000 / track.timescale.max(1) as u64);
        ticks += lasts as u64;
        frames.send(Frame { at, pixels }).is_ok()
    };
    let mut lasts = 0;
    for piece in &list.segments {
        let bytes = fetch(http, folder, piece, stop)?;
        let mut first = true;
        for (range, duration) in video::samples(&track, &bytes) {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            lasts = duration;
            let mut units = if std::mem::take(&mut first) { settings.clone() } else { Vec::new() };
            units.extend(video::with_start_marks(&bytes[range], *length_size));
            // A picture that cannot be decoded is passed over; the next whole one mends it.
            if let Ok(Some(yuv)) = decoder.decode(&units) {
                if !send(&yuv, duration) {
                    return Ok(());
                }
            }
        }
    }
    // The decoder holds a few pictures back to put them in order: these are the last.
    for yuv in decoder.flush_remaining().unwrap_or_default() {
        if !send(&yuv, lasts) {
            break;
        }
    }
    Ok(())
}

/// Fetch and decode the sound, and queue it with the sound device a piece at a time.
/// It stays a few pieces ahead of what is being heard, and no further.
fn sound(
    http: &dyn Http,
    folder: &Path,
    list: &video::Playlist,
    sink: &rodio::Sink,
    stop: &AtomicBool,
) -> Result<(), String> {
    use symphonia_core::audio::SampleBuffer;
    use symphonia_core::codecs::{CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_AAC};
    use symphonia_core::formats::Packet;
    let track =
        video::track(&fetch(http, folder, &list.init, stop)?).ok_or("its sound is of a kind Bilby cannot read")?;
    let Codec::Aac { config, .. } = &track.codec else {
        return Err("its sound is of a kind Bilby cannot decode".to_string());
    };
    let mut settings = CodecParameters::new();
    settings.for_codec(CODEC_TYPE_AAC).with_extra_data(config.clone().into_boxed_slice());
    let mut decoder =
        symphonia_codec_aac::AacDecoder::try_new(&settings, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    let mut ticks = 0u64;
    for piece in &list.segments {
        while sink.len() > 4 && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let bytes = fetch(http, folder, piece, stop)?;
        let mut heard: Vec<f32> = Vec::new();
        let (mut rate, mut channels) = (0, 0);
        for (range, duration) in video::samples(&track, &bytes) {
            let packet = Packet::new_from_slice(0, ticks, duration as u64, &bytes[range]);
            ticks += duration as u64;
            let Ok(decoded) = decoder.decode(&packet) else { continue };
            let spec = *decoded.spec();
            (rate, channels) = (spec.rate, spec.channels.count() as u16);
            let mut samples = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
            samples.copy_interleaved_ref(decoded);
            heard.extend_from_slice(samples.samples());
        }
        if rate > 0 && channels > 0 {
            sink.append(rodio::buffer::SamplesBuffer::new(channels, rate, heard));
        }
    }
    Ok(())
}

impl App {
    /// Play a video in the store's own window. Anything that stops it from starting
    /// (a stream of another kind, no connection) hands the video to a player outside.
    pub(crate) fn play_inside(self: &Arc<Self>, ui: &AppWindow, url: &str) {
        self.stop_video(ui);
        let store = ui.global::<Store>();
        store.set_video_frame(slint::Image::default());
        store.set_video_open(true);
        let (stop, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let (send, frames) = sync_channel::<Frame>(6);
        let http = self.catalog().http();
        let folder: PathBuf = self.dirs.cache.join("video");
        let view = ui.window().size().height;

        // The sound's device is opened here; a machine without one plays the pictures alone.
        let sound_out = rodio::OutputStreamBuilder::open_default_stream().ok().map(|mut stream| {
            stream.log_on_drop(false);
            let sink = Arc::new(rodio::Sink::connect_new(stream.mixer()));
            sink.pause();
            Sound { _stream: stream, sink }
        });
        let sink = sound_out.as_ref().map(|s| s.sink.clone());

        let (list, stop_too, failed_too) = (url.to_string(), stop.clone(), failed.clone());
        std::thread::spawn(move || {
            let outcome = (|| -> Result<(), String> {
                let text = http.get(&list).map_err(|e| e.to_string())?;
                let master = video::master(&text, &list);
                let size = video::pick(&master.variants, view).ok_or("it is not a stream Bilby can play")?;
                let read = |url: &str| -> Result<video::Playlist, String> {
                    let text = http.get(url).map_err(|e| e.to_string())?;
                    video::playlist(&text, url).ok_or_else(|| "it is not a stream Bilby can play".to_string())
                };
                let seen = read(&size.url)?;
                // The sound goes its own way: without it the video is silent, not stopped.
                if let (Some(sink), Some(heard)) = (sink, master.audio.as_deref().and_then(|url| read(url).ok())) {
                    let (http, folder, stop) = (http.clone(), folder.clone(), stop_too.clone());
                    std::thread::spawn(move || {
                        let _ = sound(http.as_ref(), &folder, &heard, &sink, &stop);
                    });
                }
                pictures(http.as_ref(), &folder, &seen, &send, &stop_too)
            })();
            if let Err(why) = outcome {
                *failed_too.lock().unwrap() = Some(why);
            }
        });

        // Sixty times a second: is the next picture due?
        let timer = slint::Timer::default();
        let (app, weak) = (self.clone(), ui.as_weak());
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
            let Some(ui) = weak.upgrade() else { return };
            app.show_due_picture(&ui);
        });
        let player = Player {
            stop,
            frames,
            waiting: None,
            started: None,
            failed,
            sound: sound_out,
            url: url.to_string(),
            _timer: timer,
        };
        PLAYER.with(|p| *p.borrow_mut() = Some(player));
    }

    /// Put the picture that is due on screen, and close the player when the video
    /// has ended or could not be played.
    fn show_due_picture(self: &Arc<Self>, ui: &AppWindow) {
        let mut due = None;
        let mut over = false;
        let mut failed = None;
        PLAYER.with(|p| {
            let mut player = p.borrow_mut();
            let Some(player) = player.as_mut() else { return };
            loop {
                if player.waiting.is_none() {
                    match player.frames.try_recv() {
                        Ok(frame) => player.waiting = Some(frame),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            over = true;
                            failed = player.failed.lock().unwrap().take().map(|why| (why, player.url.clone()));
                            break;
                        }
                    }
                }
                // The clock starts with the first picture, and the sound with it.
                let sound = player.sound.as_ref();
                let started = *player.started.get_or_insert_with(|| {
                    if let Some(sound) = sound {
                        sound.sink.play();
                    }
                    Instant::now()
                });
                if player.waiting.as_ref().is_some_and(|frame| frame.at <= started.elapsed()) {
                    due = player.waiting.take();
                } else {
                    break;
                }
            }
        });
        if let Some(frame) = due {
            ui.global::<Store>().set_video_frame(slint::Image::from_rgba8(frame.pixels));
        }
        if over {
            // Nothing was ever shown: another player may manage what this one could not.
            let never_started = PLAYER.with(|p| p.borrow().as_ref().is_some_and(|player| player.started.is_none()));
            self.stop_video(ui);
            if let (true, Some((why, url))) = (never_started, failed) {
                if self.play_outside(&url).is_err() {
                    self.toast(ui, &format!("Couldn't play the video: {why}"), true);
                }
            }
        }
    }

    /// Stop the video and put the player away.
    pub fn stop_video(&self, ui: &AppWindow) {
        if let Some(player) = PLAYER.with(|p| p.borrow_mut().take()) {
            player.stop.store(true, Ordering::SeqCst);
        }
        let store = ui.global::<Store>();
        store.set_video_open(false);
        store.set_video_frame(slint::Image::default());
    }
}
