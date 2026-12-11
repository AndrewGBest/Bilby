//! Playing a store's trailer in the store's own window.
//!
//! The stream is fetched a piece at a time and decoded here, away from the
//! interface: the pictures by Cisco's OpenH264 (fetched from Cisco the first time, see
//! `crumpet_fetch_install::openh264`), the sound by Symphonia's AAC decoder. Decoded
//! pictures wait in a short queue; a timer on the interface's side shows each one when
//! its moment comes, by a clock that starts with the first picture and the sound.
//!
//! It can be paused, moved about in (a stream comes in pieces a few seconds long, and
//! playing starts again from the piece that holds the moment asked for) and made
//! louder or quieter. Pictures are decoded on the processor, at 720 lines at most.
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
use crumpet_fetch::http::Http;
use crumpet_fetch::video::{self, Codec};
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
    /// Has a picture been shown since playing started, or started again from
    /// somewhere else?
    started: bool,
    /// The clock everything goes by: where in the video it stood when it was last
    /// set going, and when that was. Not going while paused.
    stood: Duration,
    going: Option<Instant>,
    paused: bool,
    /// How long the whole video is, in thousandths of a second, once its list is read.
    length: Arc<AtomicU64>,
    volume: f32,
    /// Why the pictures stopped, when they stopped for a fault.
    failed: Arc<Mutex<Option<String>>>,
    sound: Option<Sound>,
    /// Where the video is, to hand to another player if this one cannot play it.
    url: String,
    _timer: slint::Timer,
}

struct Sound {
    // Dropping the stream ends the sound.
    _stream: rodio::MixerDeviceSink,
    sink: Arc<rodio::Player>,
}

impl Player {
    /// Where in the video it is now.
    fn at(&self) -> Duration {
        self.stood + self.going.map(|since| since.elapsed()).unwrap_or_default()
    }
}

/// "1:05" for sixty-five seconds.
fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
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

/// How many pieces are fetched ahead of the one being played. A piece lasts a few
/// seconds, so this is that many times a few seconds for the network to be slow in.
const AHEAD: usize = 2;

/// The pieces of a stream, fetched one after another ahead of whoever plays them, each
/// handed over whole and in order. Fetched only when its turn came, the next piece
/// held the pictures up at every join for as long as it took to arrive: the few
/// pictures kept ready were used up in a fifth of a second, the picture stood still,
/// and then jumped on to catch up with the sound.
fn ahead(
    http: Arc<dyn Http>,
    folder: PathBuf,
    pieces: Vec<String>,
    stop: Arc<AtomicBool>,
) -> Receiver<Result<Vec<u8>, String>> {
    // (One more than this is under way while these wait to be taken.)
    let (fetched, coming) = sync_channel(AHEAD);
    std::thread::spawn(move || {
        for piece in pieces {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let got = fetch(http.as_ref(), &folder, &piece, &stop);
            // A piece that could not be had ends it: what comes after cannot be played
            // without it. So does nobody being left to take them.
            let lost = got.is_err();
            if fetched.send(got).is_err() || lost {
                return;
            }
        }
    });
    coming
}

/// Fetch and decode the pictures, one piece after another, into the queue. The queue
/// is short, so this waits whenever it is a few pictures ahead of what is on screen.
fn pictures(
    http: &dyn Http,
    folder: &Path,
    list: &video::Playlist,
    (pieces, starts): (Receiver<Result<Vec<u8>, String>>, Duration),
    frames: &SyncSender<Frame>,
    stop: &AtomicBool,
    cisco: &Path,
) -> Result<(), String> {
    use openh264::formats::YUVSource;
    let track = video::track(&fetch(http, folder, &list.init, stop)?)
        .ok_or("its video is of a kind Crumpet Store cannot read")?;
    let Codec::H264 { sets, length_size, .. } = &track.codec else {
        return Err("its video is of a kind Crumpet Store cannot decode".to_string());
    };
    // The decoder is left to hold pictures back until their turn: a stream stores some
    // of them ahead of when they are shown, and one made to give up each picture at
    // once loses its place after the first few.
    let unhurried = openh264::decoder::DecoderConfig::new().flush_after_decode(openh264::decoder::Flush::NoFlush);
    // Loaded only when it is the file Cisco published (the crate checks it again).
    let api = openh264::OpenH264API::from_blob_path(cisco).map_err(|e| e.to_string())?;
    let mut decoder = openh264::decoder::Decoder::with_api_config(api, unhurried).map_err(|e| e.to_string())?;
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
        let at = starts + Duration::from_micros(ticks * 1_000_000 / track.timescale.max(1) as u64);
        ticks += lasts as u64;
        frames.send(Frame { at, pixels }).is_ok()
    };
    let mut lasts = 0;
    for bytes in pieces {
        let bytes = bytes?;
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
    pieces: Receiver<Result<Vec<u8>, String>>,
    sink: &rodio::Player,
    stop: &AtomicBool,
) -> Result<(), String> {
    use symphonia_core::codecs::audio::well_known::CODEC_ID_AAC;
    use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
    use symphonia_core::packet::PacketRef;
    use symphonia_core::units::{Duration as Ticks, Timestamp};
    let track = video::track(&fetch(http, folder, &list.init, stop)?)
        .ok_or("its sound is of a kind Crumpet Store cannot read")?;
    let Codec::Aac { config, .. } = &track.codec else {
        return Err("its sound is of a kind Crumpet Store cannot decode".to_string());
    };
    let mut settings = AudioCodecParameters::new();
    settings.for_codec(CODEC_ID_AAC).with_extra_data(config.clone().into_boxed_slice());
    let mut decoder = symphonia_codec_aac::AacDecoder::try_new(&settings, &AudioDecoderOptions::default())
        .or_else(|refused| {
            // "High efficiency" AAC is refused whole; the plain sound under it plays.
            let plain = crate::sound::plain_aac(config).ok_or(refused)?;
            let mut settings = AudioCodecParameters::new();
            settings.for_codec(CODEC_ID_AAC).with_extra_data(plain.into_boxed_slice());
            symphonia_codec_aac::AacDecoder::try_new(&settings, &AudioDecoderOptions::default())
        })
        .map_err(|e| e.to_string())?;
    let mut ticks = 0u64;
    for bytes in pieces {
        while sink.len() > 4 && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let bytes = bytes?;
        let mut heard: Vec<f32> = Vec::new();
        let (mut rate, mut channels) = (0, 0);
        for (range, duration) in video::samples(&track, &bytes) {
            let packet = PacketRef::new(0, Timestamp::new(ticks as i64), Ticks::new(duration as u64), &bytes[range]);
            ticks += duration as u64;
            let Ok(decoded) = decoder.decode_ref(&packet) else { continue };
            (rate, channels) = (decoded.spec().rate(), decoded.spec().channels().count() as u16);
            // Left and right in turn, as the player takes them.
            let mut samples: Vec<f32> = Vec::new();
            decoded.copy_to_vec_interleaved(&mut samples);
            heard.extend_from_slice(&samples);
        }
        if let (Some(rate), Some(channels)) = (std::num::NonZero::new(rate), std::num::NonZero::new(channels)) {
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
        self.play_from(ui, url, Duration::ZERO, false, 1.0);
    }

    /// Start playing `url` from `from` in it: at first, and again whenever the
    /// person moves to another moment. What was playing is stopped; the picture on
    /// screen stays until the new one arrives.
    fn play_from(self: &Arc<Self>, ui: &AppWindow, url: &str, from: Duration, paused: bool, volume: f32) {
        if let Some(old) = PLAYER.with(|p| p.borrow_mut().take()) {
            old.stop.store(true, Ordering::SeqCst);
        }
        let (stop, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let length = Arc::new(AtomicU64::new(0));
        let (send, frames) = sync_channel::<Frame>(6);
        let http = self.catalog().http();
        let folder: PathBuf = self.dirs.cache.join("video");
        let codecs: PathBuf = self.dirs.config.join("codecs");
        let view = ui.window().size().height;

        // The sound's device is opened here; a machine without one plays the pictures alone.
        let sound_out = crate::sound::device().map(|stream| {
            let sink = Arc::new(rodio::Player::connect_new(stream.mixer()));
            sink.pause();
            sink.set_volume(volume);
            Sound { _stream: stream, sink }
        });
        let sink = sound_out.as_ref().map(|s| s.sink.clone());

        let (list, stop_too, failed_too, length_too) = (url.to_string(), stop.clone(), failed.clone(), length.clone());
        std::thread::spawn(move || {
            let outcome = (|| -> Result<(), String> {
                let text = http.get(&list).map_err(|e| e.to_string())?;
                let master = video::master(&text, &list);
                let size = video::pick(&master.variants, view).ok_or("it is not a stream Crumpet Store can play")?;
                let read = |url: &str| -> Result<video::Playlist, String> {
                    let text = http.get(url).map_err(|e| e.to_string())?;
                    video::playlist(&text, url).ok_or_else(|| "it is not a stream Crumpet Store can play".to_string())
                };
                let seen = read(&size.url)?;
                length_too.store((seen.length() * 1000.0) as u64, Ordering::SeqCst);
                // From the piece that holds the moment asked for: each starts with a
                // whole picture, so playing can begin at any of them.
                let (piece, starts) = seen.piece_at(from.as_secs_f32());
                // The sound goes its own way: without it the video is silent, not stopped.
                if let (Some(sink), Some(heard)) = (sink, master.audio.as_deref().and_then(|url| read(url).ok())) {
                    let (http, folder, stop) = (http.clone(), folder.clone(), stop_too.clone());
                    let piece = heard.piece_at(starts + 0.01).0.min(heard.segments.len());
                    let coming = ahead(http.clone(), folder.clone(), heard.segments[piece..].to_vec(), stop.clone());
                    std::thread::spawn(move || {
                        let _ = sound(http.as_ref(), &folder, &heard, coming, &sink, &stop);
                    });
                }
                // The pictures' pieces start coming at once, while the decoder is made ready.
                let from_piece = piece.min(seen.segments.len());
                let coming =
                    ahead(http.clone(), folder.clone(), seen.segments[from_piece..].to_vec(), stop_too.clone());
                let cisco =
                    crumpet_fetch_install::openh264::fetch(http.as_ref(), &codecs).map_err(|e| e.to_string())?;
                pictures(
                    http.as_ref(),
                    &folder,
                    &seen,
                    (coming, Duration::from_secs_f32(starts)),
                    &send,
                    &stop_too,
                    &cisco,
                )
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
            started: false,
            stood: from,
            going: None,
            paused,
            length,
            volume,
            failed,
            sound: sound_out,
            url: url.to_string(),
            _timer: timer,
        };
        PLAYER.with(|p| *p.borrow_mut() = Some(player));
        let store = ui.global::<Store>();
        store.set_video_paused(paused);
        store.set_video_volume(volume);
    }

    /// Pause, or carry on.
    pub fn toggle_video(&self, ui: &AppWindow) {
        let paused = PLAYER.with(|p| {
            let mut player = p.borrow_mut();
            let player = player.as_mut()?;
            player.paused = !player.paused;
            match player.paused {
                true => {
                    player.stood = player.at();
                    player.going = None;
                }
                // (Before the first picture there is no clock to set going yet.)
                false if player.started => player.going = Some(Instant::now()),
                false => {}
            }
            if let Some(sound) = &player.sound {
                match player.paused || !player.started {
                    true => sound.sink.pause(),
                    false => sound.sink.play(),
                }
            }
            Some(player.paused)
        });
        if let Some(paused) = paused {
            ui.global::<Store>().set_video_paused(paused);
        }
    }

    /// Move to another moment: `to` is how far through, from 0 to 1.
    pub fn seek_video(self: &Arc<Self>, ui: &AppWindow, to: f32) {
        let length = PLAYER.with(|p| p.borrow().as_ref().map(|player| player.length.load(Ordering::SeqCst)));
        if let Some(length) = length.filter(|length| *length > 0) {
            self.move_video_to(ui, Duration::from_millis((length as f32 * to.clamp(0.0, 1.0)) as u64));
        }
    }

    /// Step back or forward by so many seconds.
    pub fn skip_video(self: &Arc<Self>, ui: &AppWindow, seconds: i32) {
        let now = PLAYER.with(|p| p.borrow().as_ref().map(|player| player.at()));
        if let Some(now) = now {
            let to = now.as_secs_f32() + seconds as f32;
            self.move_video_to(ui, Duration::from_secs_f32(to.max(0.0)));
        }
    }

    fn move_video_to(self: &Arc<Self>, ui: &AppWindow, to: Duration) {
        let kept = PLAYER.with(|p| {
            let player = p.borrow();
            let player = player.as_ref()?;
            let length = Duration::from_millis(player.length.load(Ordering::SeqCst));
            // Never past the end: the last second is as far as it goes.
            let to = to.min(length.saturating_sub(Duration::from_secs(1)));
            Some((player.url.clone(), to, player.paused, player.volume))
        });
        if let Some((url, to, paused, volume)) = kept {
            self.play_from(ui, &url, to, paused, volume);
        }
    }

    /// Louder or quieter: from 0, silent, to 1.
    pub fn set_video_volume(&self, ui: &AppWindow, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        PLAYER.with(|p| {
            if let Some(player) = p.borrow_mut().as_mut() {
                player.volume = volume;
                if let Some(sound) = &player.sound {
                    sound.sink.set_volume(volume);
                }
            }
        });
        ui.global::<Store>().set_video_volume(volume);
    }

    /// Put the picture that is due on screen, and close the player when the video
    /// has ended or could not be played.
    fn show_due_picture(self: &Arc<Self>, ui: &AppWindow) {
        let mut due = None;
        let mut over = false;
        let mut failed = None;
        let mut where_it_is = None;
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
                // The clock starts with the first picture, at that picture's own
                // moment, and the sound with it. Paused, the picture is still shown,
                // so that moving about while paused shows where one has got to.
                if !player.started {
                    player.started = true;
                    player.stood = player.waiting.as_ref().map_or(player.stood, |frame| frame.at);
                    if !player.paused {
                        player.going = Some(Instant::now());
                        if let Some(sound) = &player.sound {
                            sound.sink.play();
                        }
                    }
                    due = player.waiting.take();
                    continue;
                }
                if player.waiting.as_ref().is_some_and(|frame| frame.at <= player.at()) {
                    due = player.waiting.take();
                } else {
                    break;
                }
            }
            where_it_is = Some((player.at().as_secs_f32(), player.length.load(Ordering::SeqCst) as f32 / 1000.0));
        });
        let store = ui.global::<Store>();
        if let Some(frame) = due {
            store.set_video_frame(slint::Image::from_rgba8(frame.pixels));
        }
        if let Some((at, length)) = where_it_is {
            let at = if length > 0.0 { at.min(length) } else { at };
            // Only when the second changes: the words are not redrawn sixty times in each.
            let said = if length > 0.0 { format!("{} / {}", clock(at), clock(length)) } else { clock(at) };
            if store.get_video_time() != said.as_str() {
                store.set_video_time(said.into());
            }
            store.set_video_progress(if length > 0.0 { at / length } else { 0.0 });
        }
        if over {
            // Nothing was ever shown: another player may manage what this one could not.
            let never_started = PLAYER.with(|p| p.borrow().as_ref().is_some_and(|player| !player.started));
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
        store.set_video_time(slint::SharedString::new());
        store.set_video_progress(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crumpet_fetch::{Error, Result};

    /// A server whose every piece takes a while to arrive, and which notes when each
    /// was asked for.
    struct Slow {
        each: Duration,
        asked: Mutex<Vec<(String, Instant)>>,
    }

    impl Http for Slow {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.asked.lock().unwrap().push((url.to_string(), Instant::now()));
            std::thread::sleep(self.each);
            if url.ends_with("missing") {
                return Err(Error::NotFound(url.to_string()));
            }
            std::fs::write(dest, url.as_bytes())?;
            Ok(String::new())
        }
    }

    fn folder(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bilby-video-{tag}-{}", std::process::id()))
    }

    /// The fault this mends: the next pieces are asked for while one is being played,
    /// and the next is here to be taken at once when its turn comes.
    #[test]
    fn the_next_pieces_are_fetched_while_one_is_being_played() {
        let http = Arc::new(Slow { each: Duration::from_millis(20), asked: Mutex::default() });
        let pieces: Vec<String> = (0..6).map(|n| format!("https://example.org/piece-{n}")).collect();
        let stop = Arc::new(AtomicBool::new(false));
        let dir = folder("ahead");
        let coming = ahead(http.clone(), dir.clone(), pieces.clone(), stop);
        // The first piece is being "played": nothing more is asked of the fetcher.
        assert_eq!(coming.recv().unwrap().unwrap(), pieces[0].as_bytes());
        // Those ahead are asked for all the same, long before their turn: the two that
        // wait and the one under way. (Waited for, not timed: a slow machine is slow.)
        let asked = || http.asked.lock().unwrap().iter().map(|(url, _)| url.clone()).collect::<Vec<_>>();
        let until = Instant::now() + Duration::from_secs(20);
        while asked().len() < AHEAD + 2 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        // And no further: the fetcher stands still until a piece is taken.
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(asked(), pieces[..=AHEAD + 1], "the one played, the ones waiting, and one under way");
        // The next is here already: taken without waiting for the network at all.
        assert_eq!(coming.try_recv().unwrap().unwrap(), pieces[1].as_bytes());
        // The rest come whole and in order.
        let rest: Vec<Vec<u8>> = coming.iter().map(|piece| piece.unwrap()).collect();
        assert_eq!(rest, pieces[2..].iter().map(|url| url.as_bytes().to_vec()).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_piece_that_cannot_be_had_ends_the_stream_and_stopping_ends_the_fetching() {
        let http = Arc::new(Slow { each: Duration::from_millis(5), asked: Mutex::default() });
        let pieces =
            ["https://example.org/a", "https://example.org/missing", "https://example.org/c"].map(String::from);
        let dir = folder("lost");
        let coming = ahead(http.clone(), dir.clone(), pieces.to_vec(), Arc::new(AtomicBool::new(false)));
        assert!(coming.recv().unwrap().is_ok());
        assert!(coming.recv().unwrap().is_err(), "said to whoever is playing");
        assert!(coming.recv().is_err(), "and nothing after it");
        assert_eq!(http.asked.lock().unwrap().len(), 2, "what follows a lost piece is not asked for");
        let _ = std::fs::remove_dir_all(dir);

        // Stopped: of fifty pieces, only those already fetched or under way come, and
        // the fetcher ends (taking what is left would never return otherwise).
        let http = Arc::new(Slow { each: Duration::from_millis(10), asked: Mutex::default() });
        let many: Vec<String> = (0..50).map(|n| format!("https://example.org/{n}")).collect();
        let stop = Arc::new(AtomicBool::new(false));
        let dir = folder("stop");
        let coming = ahead(http.clone(), dir.clone(), many, stop.clone());
        assert!(coming.recv().unwrap().is_ok());
        stop.store(true, Ordering::SeqCst);
        let after = coming.iter().count();
        assert!(after <= AHEAD + 1, "{after} more came after stopping");
        assert!(http.asked.lock().unwrap().len() <= AHEAD + 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
