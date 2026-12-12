//! App pictures: fetched off the interface's thread, decoded once, and painted onto
//! the tiles that are waiting for them.

use crate::{App, AppCard, AppWindow, Shell, Store, ICON_PNG};
use crumpet_fetch::model::{AppId, SourceKind};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

thread_local! {
    /// How each of the day's picks is shown, by app id, once its pictures are fetched.
    /// `None` while they are being fetched.
    static PICK_LOOKS: RefCell<HashMap<String, Option<crate::PickLook>>> = RefCell::new(HashMap::new());
    /// What a big new version brings and a picture of it, by app id, once fetched.
    /// `None` while being fetched.
    static UPDATE_LOOKS: RefCell<HashMap<String, Option<(String, slint::Image)>>> = RefCell::new(HashMap::new());
    /// Decoded app pictures by owner. Images belong to the UI thread, so they live here
    /// rather than in `App`, which worker threads share.
    pub(crate) static PICTURES: RefCell<HashMap<String, Picture>> = RefCell::new(HashMap::new());
}

/// A picture as it is drawn in a tile, and where to find it again to draw it larger.
/// The larger ones are decoded only for what is shown large (the open app, the picks,
/// a banner): there are few of those, and hundreds of tiles.
#[derive(Clone)]
pub(crate) struct Picture {
    small: slint::Image,
    path: PathBuf,
    sizes: Sizes,
    /// How many pixels its shorter side was decoded at. A game's wide art is
    /// decoded at the size a tile draws it from the start (see [`first_edge`]).
    edge: u32,
    /// Whether that is as large as a tile draws it, or as large as the file is.
    whole: bool,
}

/// How many pixels across a picture is drawn, on this screen and in this layout: in a
/// tile; at the top of a page (and in a banner, a little smaller); and as a pick that
/// has no picture of its own, the largest anything draws. Each is decoded at its own
/// size because Slint draws a picture larger or smaller by blending the nearest few
/// pixels (Skia and FemtoVG alike, without mipmaps): a picture drawn at much less than
/// its size comes out grainy, and one drawn larger comes out soft.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Sizes {
    pub small: u32,
    pub top: u32,
    pub pick: u32,
    /// The shorter side of a game's wide art as a tile draws it, where a layout has
    /// tiles that are the art (a TV's); elsewhere the same as `small`.
    pub wide: u32,
}

thread_local! {
    /// Pictures decoded larger than a tile's, by the same key as `PICTURES` and size.
    static LARGE: RefCell<HashMap<(String, u32), slint::Image>> = RefCell::new(HashMap::new());
    /// Larger pictures something on screen has asked for and that are not decoded
    /// yet: which file, and how large. Decoding is the slow part of showing a
    /// picture (a 616-pixel capsule shrunk with care takes a few milliseconds, a
    /// project's own logo can take fifty), and done as it was asked for it held up
    /// the very frame the person was waiting on: moving along a row of games on a
    /// TV stuttered. So what is asked for is noted here, the tile's own picture
    /// stands in, and the lot is decoded off the interface's thread (`decode_wanted`).
    static WANTED: RefCell<Vec<(String, PathBuf, u32)>> = const { RefCell::new(Vec::new()) };
    /// What starts that decoding, once whatever asked has finished asking; and
    /// whether it has been told to already.
    static DECODER: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static DECODER_TOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The sizes the pictures in `PICTURES` were decoded for.
    static DECODED_FOR: std::cell::Cell<Option<Sizes>> = const { std::cell::Cell::new(None) };
}

/// How many larger pictures are kept decoded. A TV's preview of the app pointed at
/// asks for one for every app the person passes, each a megabyte or more on a
/// sharp screen: the ones not asked for longest make way. What is on screen is asked
/// for again at every repaint, so it is never among them.
const LARGE_KEPT: usize = 128;

thread_local! {
    /// The larger pictures kept, least recently asked for first.
    static LARGE_ORDER: RefCell<std::collections::VecDeque<(String, u32)>> = const { RefCell::new(std::collections::VecDeque::new()) };
}

/// A larger picture was asked for again: it is the last to go.
fn touch_large(at: &(String, u32)) {
    LARGE_ORDER.with(|order| {
        let mut order = order.borrow_mut();
        if order.back() != Some(at) {
            if let Some(index) = order.iter().position(|kept| kept == at) {
                order.remove(index);
            }
            order.push_back(at.clone());
        }
    });
}

/// Keep a larger picture, and let the ones asked for longest ago go past [`LARGE_KEPT`].
fn keep_large(at: (String, u32), image: slint::Image) {
    LARGE.with(|large| {
        let mut large = large.borrow_mut();
        large.insert(at.clone(), image);
        touch_large(&at);
        LARGE_ORDER.with(|order| {
            let mut order = order.borrow_mut();
            while order.len() > LARGE_KEPT {
                if let Some(oldest) = order.pop_front() {
                    large.remove(&oldest);
                }
            }
        });
    });
}

/// How many games' art is kept decoded at a tile's size at once. Each is some
/// hundreds of kilobytes (402 KB on a 1080p TV, 870 KB at most), and a home page
/// that goes on and on can pass thousands: past this many, the ones not on or near
/// the screen for longest are kept at an icon's size again ([`trim_wide`]), and
/// decoded afresh if the person comes back to them.
const WIDE_KEPT: usize = 320;

thread_local! {
    /// When each picture was last asked for or arrived, by a count that only grows.
    static USED: RefCell<HashMap<String, u64>> = RefCell::new(HashMap::new());
    static USED_NOW: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn used(key: &str) {
    let now = USED_NOW.with(|now| {
        now.set(now.get() + 1);
        now.get()
    });
    USED.with(|used| {
        used.borrow_mut().insert(key.to_string(), now);
    });
}

/// Past [`WIDE_KEPT`] pieces of wide art at a tile's size, shrink the ones longest
/// unused to an icon's size. Cheap (a few hundred pixels across, made smaller), so
/// done where it is noticed, on the interface's thread.
fn trim_wide() {
    PICTURES.with(|pictures| {
        let mut pictures = pictures.borrow_mut();
        let mut large: Vec<(u64, String)> = pictures
            .iter()
            .filter(|(_, picture)| picture.edge > picture.sizes.small)
            .map(|(key, _)| (USED.with(|used| used.borrow().get(key).copied().unwrap_or(0)), key.clone()))
            .collect();
        if large.len() <= WIDE_KEPT {
            return;
        }
        large.sort();
        let spare = large.len() - WIDE_KEPT;
        for (_, key) in large.into_iter().take(spare) {
            let Some(picture) = pictures.get_mut(&key) else { continue };
            let Some(pixels) = picture.small.to_rgba8() else { continue };
            let (width, height) = (pixels.width(), pixels.height());
            let shorter = width.min(height).max(1) as f32;
            let edge = picture.sizes.small;
            let (w, h) = (
                ((width as f32 * edge as f32 / shorter).round() as u32).max(1),
                ((height as f32 * edge as f32 / shorter).round() as u32).max(1),
            );
            let Some(whole) = image::RgbaImage::from_raw(width, height, pixels.as_bytes().to_vec()) else { continue };
            let sized = image::imageops::resize(&whole, w, h, image::imageops::FilterType::Triangle);
            picture.small = slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                sized.as_raw(),
                w,
                h,
            ));
            picture.edge = edge;
            picture.whole = false;
        }
    });
}

/// How many of these apps' pictures are, right now, drawn from fewer pixels than a
/// tile shows them at: a game's art standing in at an icon's size while its
/// tile-size copy is decoded, or shrunk again since ([`trim_wide`]). For a
/// scripted run's report: it should be none once a page has settled.
pub(crate) fn soft_count(ids: &[String]) -> usize {
    ids.iter()
        .filter(|id| {
            let Some(id) = AppId::parse(id) else { return false };
            let key = crumpet_fetch::icons::app_key(&id);
            PICTURES.with(|pictures| {
                pictures.borrow().get(&key).is_some_and(|picture| {
                    let size = picture.small.size();
                    let wide = is_wide(size.width, size.height) || !picture.whole;
                    let file_short = image::image_dimensions(&picture.path).map(|(w, h)| w.min(h)).unwrap_or(0);
                    let wanted = picture.sizes.wide.min(file_short);
                    wide && picture.sizes.wide > picture.sizes.small
                        && picture.edge < wanted
                        && !LARGE.with(|large| large.borrow().contains_key(&(key.clone(), wanted)))
                })
            })
        })
        .count()
}

/// Say what decodes the larger pictures asked for (see `WANTED`). `None` for a run
/// that has no second thread to do it on (a test): there they are decoded as asked.
pub(crate) fn decode_with(decoder: Option<Box<dyn Fn()>>) {
    DECODER.with(|kept| *kept.borrow_mut() = decoder);
}

thread_local! {
    /// The colour each icon was found to have, by app id and the picture's width (a
    /// larger copy of the same picture is not measured again). `None`: no colour of
    /// its own.
    static ICON_TINTS: RefCell<HashMap<(String, u32), Option<slint::Color>>> = RefCell::new(HashMap::new());
}

/// The colour an icon is known by, for a banner behind it: the hue most of its
/// coloured pixels share, averaged over those pixels. Black, white, grey and
/// see-through pixels do not count; an icon with little else has no colour of its
/// own. Kept to the brightness the made-up tints have, so a banner darkened from it
/// stays dark enough for white words and never turns to black.
pub(crate) fn icon_colour(pixels: &[slint::Rgba8Pixel]) -> Option<slint::Color> {
    const BINS: usize = 24;
    let mut weight = [0f32; BINS];
    let mut sums = [[0f32; 3]; BINS];
    let mut opaque = 0usize;
    // (A large picture is sampled: a few thousand pixels say as much as all.)
    let step = (pixels.len() / 4096).max(1);
    for pixel in pixels.iter().step_by(step) {
        if pixel.a < 200 {
            continue;
        }
        opaque += 1;
        let (r, g, b) = (pixel.r as f32 / 255.0, pixel.g as f32 / 255.0, pixel.b as f32 / 255.0);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let saturation = if high > 0.0 { (high - low) / high } else { 0.0 };
        if saturation < 0.25 || high < 0.2 {
            continue;
        }
        let hue = hue_of_rgb(r, g, b, high, low);
        let bin = ((hue / 360.0) * BINS as f32) as usize % BINS;
        let w = saturation * high;
        weight[bin] += w;
        sums[bin][0] += r * w;
        sums[bin][1] += g * w;
        sums[bin][2] += b * w;
    }
    let total: f32 = weight.iter().sum();
    // Less than a tenth of the icon in colour: a black-and-white icon with a dot.
    if opaque == 0 || total < opaque as f32 * 0.1 * 0.5 {
        return None;
    }
    // The heaviest hue, with its neighbours: a gradient across two bins is one colour.
    let best = (0..BINS).max_by(|a, b| {
        let around = |i: usize| weight[(i + BINS - 1) % BINS] + weight[i] * 2.0 + weight[(i + 1) % BINS];
        around(*a).total_cmp(&around(*b))
    })?;
    let mut sum = [0f32; 3];
    let mut w = 0f32;
    for i in [(best + BINS - 1) % BINS, best, (best + 1) % BINS] {
        w += weight[i];
        (0..3).for_each(|c| sum[c] += sums[i][c]);
    }
    let (r, g, b) = (sum[0] / w, sum[1] / w, sum[2] / w);
    // As bright and as strong as the made-up tints, whatever the icon's own shade.
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let hue = hue_of_rgb(r, g, b, high, low);
    let saturation = ((high - low) / high).clamp(0.35, 0.8);
    let mut value = high.clamp(0.6, 0.85);
    // Deeper still where white words over the banner (darkened from it, as a banner
    // is) would be hard to read: a yellow icon's banner is a deep gold.
    while value > 0.4 && !white_reads_on(rgb_of_hsv(hue, saturation, value / BANNER_SHADE)) {
        value -= 0.02;
    }
    let (r, g, b) = rgb_of_hsv(hue, saturation, value);
    Some(slint::Color::from_rgb_u8((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8))
}

/// How much a banner darkens its colour where its words are (`darker(55%)`, which
/// divides the brightness by 1.55).
const BANNER_SHADE: f32 = 1.55;

/// Whether white words can be read on this colour (WCAG's 4.5 to 1).
fn white_reads_on((r, g, b): (f32, f32, f32)) -> bool {
    let linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let luminance = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
    1.05 / (luminance + 0.05) >= 4.5
}

fn hue_of_rgb(r: f32, g: f32, b: f32, high: f32, low: f32) -> f32 {
    let span = high - low;
    if span <= 0.0 {
        return 0.0;
    }
    let hue = if high == r {
        60.0 * ((g - b) / span)
    } else if high == g {
        60.0 * ((b - r) / span + 2.0)
    } else {
        60.0 * ((r - g) / span + 4.0)
    };
    (hue + 360.0) % 360.0
}

fn rgb_of_hsv(hue: f32, saturation: f32, value: f32) -> (f32, f32, f32) {
    let chroma = value * saturation;
    let x = chroma * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = value - chroma;
    (r + m, g + m, b + m)
}

/// `card` with its icon's colour as its tint, where the icon is known and has one.
pub(crate) fn tinted(card: AppCard) -> AppCard {
    let width = card.icon.size().width;
    if width == 0 || card.adult {
        return card;
    }
    let key = (card.id.to_string(), width);
    let found = ICON_TINTS.with(|kept| kept.borrow().get(&key).copied());
    let colour = match found {
        Some(colour) => colour,
        None => {
            let colour = card.icon.to_rgba8().and_then(|buffer| icon_colour(buffer.as_slice()));
            ICON_TINTS.with(|kept| kept.borrow_mut().insert(key, colour));
            colour
        }
    };
    match colour {
        Some(tint) if card.tint != tint || !card.tinted => AppCard { tint, tinted: true, ..card },
        Some(_) => card,
        // An icon of no colour: the banner takes its source's.
        None if card.tinted => AppCard { tinted: false, ..card },
        None => card,
    }
}

pub(crate) fn picture_sizes(ui: &AppWindow) -> Sizes {
    let window = ui.window();
    let scale = window.scale_factor().max(1.0);
    let (small, top, pick, wide) = match ui.global::<Store>().get_shell() {
        // The TV layout is drawn in 540ths of the screen's height. A tile there is
        // about 120 of them high, and a game's art fills it.
        Shell::Tv => {
            let unit = window.size().height as f32 / 540.0;
            (32.0 * unit, 60.0 * unit, 150.0 * unit, 120.0 * unit)
        }
        Shell::Mobile => (48.0 * scale, 64.0 * scale, 96.0 * scale, 48.0 * scale),
        _ => (44.0 * scale, 88.0 * scale, 132.0 * scale, 44.0 * scale),
    };
    let edge = |size: f32, most: u32| (size.round() as u32).clamp(24, most);
    Sizes { small: edge(small, 256), top: edge(top, 512), pick: edge(pick, 1024), wide: edge(wide, 512) }
}

/// The largest picture decoded at all, across. A larger one is shrunk first: sources
/// now give pictures up to 616 across, and a project's own logo can be any size.
const LARGEST: u32 = 4096;

/// Decode a cached PNG or JPEG at `edge` pixels across, as it is drawn. The drawing code
/// scales a picture by picking pixels, which leaves a 128-pixel icon shown at 44 jagged;
/// scaled here, with care, it is drawn as it is. Absurd sizes are refused before they
/// are decoded: they would only cost memory. Pixels only, so that any thread can do
/// it: a picture as Slint holds one belongs to the interface's thread.
pub(crate) fn decode_pixels(path: &std::path::Path, edge: u32) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let (width, height) = image::image_dimensions(path).ok()?;
    if width == 0 || height == 0 || width > LARGEST || height > LARGEST {
        return None;
    }
    let decoded = image::open(path).ok()?.to_rgba8();
    // The shorter side fills the square it is shown in; the rest is cropped there.
    // (Wide art, a game's, keeps its shape: where it is drawn wide, all of it shows.)
    // Never enlarged: a picture of 128 across asked for at 256 was only made a blur
    // of, twice over (here, and then by whoever drew it). It is handed on at its own
    // size, and whoever draws it sets it on a plate (see `AppIcon`).
    let shorter = width.min(height) as f32;
    let edge = (edge as f32).min(shorter).round().max(1.0) as u32;
    let (w, h) = (
        ((width as f32 * edge as f32 / shorter).round() as u32).max(1),
        ((height as f32 * edge as f32 / shorter).round() as u32).max(1),
    );
    let sized = if (w, h) == (width, height) {
        decoded
    } else {
        let filter =
            if w < width { image::imageops::FilterType::Lanczos3 } else { image::imageops::FilterType::CatmullRom };
        image::imageops::resize(&decoded, w, h, filter)
    };
    Some(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(sized.as_raw(), w, h))
}

/// Is a picture of this shape a game's wide art (a store's capsule), which a TV's
/// tile shows whole, and not an icon?
fn is_wide(width: u32, height: u32) -> bool {
    height > 0 && width as f32 > height as f32 * 1.3
}

/// How large a picture is decoded the first time, by its shorter side: an icon at a
/// tile's icon size; a game's wide art at the size a tile draws it, though never
/// larger than the file is. (It used to be decoded at an icon's size like the rest
/// and stretched three and a half times across its tile until a larger copy had
/// been decoded: every game's tile came up as a blur first, and on a slow machine
/// stayed one for seconds.) Second: whether that is all a tile will ever need.
pub(crate) fn first_edge(path: &std::path::Path, sizes: Sizes) -> (u32, bool) {
    match image::image_dimensions(path) {
        Ok((width, height)) if is_wide(width, height) && sizes.wide > sizes.small => {
            let most = width.min(height);
            (sizes.wide.min(most).max(sizes.small.min(most)), true)
        }
        _ => (sizes.small, true),
    }
}

fn decode_at(path: &std::path::Path, edge: u32) -> Option<slint::Image> {
    decode_pixels(path, edge).map(slint::Image::from_rgba8)
}

/// Decode a cached picture at a tile's size, remembering where it is for the larger ones.
pub(crate) fn decode_picture(path: &std::path::Path, sizes: Sizes) -> Option<Picture> {
    let (edge, whole) = first_edge(path, sizes);
    Some(Picture { small: decode_at(path, edge)?, path: path.to_path_buf(), sizes, edge, whole })
}

/// The same from pixels decoded elsewhere (see `decode_pixels`).
pub(crate) fn picture_of(
    pixels: slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    path: &std::path::Path,
    sizes: Sizes,
) -> Picture {
    let (edge, whole) = first_edge(path, sizes);
    // (As it was in fact decoded: the file may have been replaced since.)
    let edge = edge.min(pixels.width().min(pixels.height()).max(1));
    Picture { small: slint::Image::from_rgba8(pixels), path: path.to_path_buf(), sizes, edge, whole }
}

/// Decode a cached screenshot, scaled down to what a page can use. Tiny images are
/// not screenshots, and absurd ones are refused before they cost memory.
pub(crate) fn decode_screenshot(path: &std::path::Path) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let (width, height) = image::image_dimensions(path).ok()?;
    if width < 200 || height < 120 || width > 8000 || height > 8000 {
        return None;
    }
    let decoded = image::open(path).ok()?;
    // Shrink what is larger than a screen can show; never enlarge. Kept at up to a
    // full 1080p screen, so a picture opened large is sharp and not stretched.
    let decoded = if width > 1920 || height > 1080 {
        decoded.resize(1920, 1080, image::imageops::FilterType::Triangle)
    } else {
        decoded
    }
    .into_rgba8();
    let (width, height) = decoded.dimensions();
    Some(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(decoded.as_raw(), width, height))
}

/// Which of a picture's sizes is wanted (see `Sizes`).
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Drawn {
    Tile,
    Top,
    Pick,
    /// A game's wide art filling a tile.
    Wide,
}

/// The app's own logo when one is known, else its owner's picture, at the size of a tile.
pub(crate) fn picture_for(id: &str) -> slint::Image {
    picture_at(id, Drawn::Tile)
}

/// The same, at the size it has at the top of a page.
pub(crate) fn large_picture_for(id: &str) -> slint::Image {
    picture_at(id, Drawn::Top)
}

pub(crate) fn picture_at(id: &str, drawn: Drawn) -> slint::Image {
    let Some(id) = AppId::parse(id) else { return slint::Image::default() };
    let own = crumpet_fetch::icons::app_key(&id);
    // The store's own picture is the one it carries, wherever it is shown: not its
    // owner's picture from GitHub, nor a logo that happens to arrive later.
    if let Some(picture) =
        OWN_PICTURE.with(|kept| kept.borrow().as_ref().filter(|(key, _)| *key == own).map(|(_, p)| p.clone()))
    {
        return picture;
    }
    let found = PICTURES.with(|p| {
        let pictures = p.borrow();
        pictures
            .get_key_value(&own)
            .or_else(|| crumpet_fetch::icons::icon_key(&id).and_then(|owner| pictures.get_key_value(&owner)))
            .map(|(key, picture)| (key.clone(), picture.clone()))
    });
    let Some((key, picture)) = found else { return slint::Image::default() };
    used(&key);
    let edge = match drawn {
        Drawn::Tile => return picture.small,
        Drawn::Top => picture.sizes.top,
        Drawn::Pick => picture.sizes.pick,
        Drawn::Wide => picture.sizes.wide,
    };
    // No larger than it was decoded at the first time: that one.
    if edge <= picture.edge {
        return picture.small;
    }
    // Nor larger than the file itself: a second decode would only be the same
    // pixels stretched here, not there.
    let file_short = image::image_dimensions(&picture.path).map(|(w, h)| w.min(h)).unwrap_or(u32::MAX);
    if picture.edge >= file_short {
        return picture.small;
    }
    let edge = edge.min(file_short);
    let at = (key, edge);
    if let Some(image) = LARGE.with(|kept| kept.borrow().get(&at).cloned()) {
        touch_large(&at);
        return image;
    }
    if DECODER.with(|decoder| decoder.borrow().is_none()) {
        // A file gone from the cache since leaves the tile's picture, drawn larger.
        let image = decode_at(&picture.path, edge).unwrap_or(picture.small);
        keep_large(at, image.clone());
        return image;
    }
    // Decoded elsewhere, and painted when it is: the tile's stands in until then.
    WANTED.with(|wanted| {
        let mut wanted = wanted.borrow_mut();
        if !wanted.iter().any(|(key, _, edge)| (key, *edge) == (&at.0, at.1)) {
            wanted.push((at.0, picture.path.clone(), edge));
        }
    });
    if !DECODER_TOLD.replace(true) {
        slint::Timer::single_shot(std::time::Duration::ZERO, || {
            DECODER_TOLD.set(false);
            DECODER.with(|decoder| {
                if let Some(decode) = decoder.borrow().as_ref() {
                    decode();
                }
            });
        });
    }
    picture.small
}

/// What a layout draws larger than a tile (a TV's preview of the app pointed at,
/// what is on sale, a review's app): the app's picture at that size, or the tile's
/// own, `given`, until that is decoded (and for what has no picture at all).
pub(crate) fn picture_drawn(id: &str, given: slint::Image, size: i32) -> slint::Image {
    // Something for adults keeps its logo covered, as its tile does.
    if given.size().width == 0 {
        return given;
    }
    let found = picture_at(
        id,
        match size {
            3 => Drawn::Wide,
            2 => Drawn::Pick,
            _ => Drawn::Top,
        },
    );
    if found.size().width > 0 {
        found
    } else {
        given
    }
}

/// Forget the larger pictures decoded earlier, when their key gets a new picture.
pub(crate) fn forget_large(key: &str) {
    LARGE.with(|kept| kept.borrow_mut().retain(|(kept, _), _| kept != key));
}

/// A website's picture. Its own, as the site offers it; but many sites offer only a
/// tiny one (Spotify's is 32 pixels across), so where the service has a program of
/// its own on Flathub, with a full-size icon published there, that one is used.
pub(crate) fn site_picture(
    http: &dyn crumpet_fetch::http::Http,
    dir: &std::path::Path,
    key: &str,
    id: &AppId,
) -> crumpet_fetch::Result<Option<PathBuf>> {
    let own = crumpet_fetch::icons::fetch_site(http, dir, key, &id.key);
    let small = |path: &PathBuf| image::image_dimensions(path).is_ok_and(|(width, _)| width < 96);
    if !matches!(&own, Ok(Some(path)) if !small(path)) {
        let families = crumpet_fetch::related::families();
        let programs_icon = crumpet_fetch::related::family_of(families, &id.to_string())
            .and_then(|family| {
                family
                    .members
                    .iter()
                    .find(|m| m.official && m.id.starts_with("flathub:"))
                    .and_then(|m| AppId::parse(&m.id))
            })
            .and_then(|program| crumpet_fetch::icons::own_logo_url(&program));
        if let Some(url) = programs_icon {
            let borrowed = format!("{key}-large");
            if let Ok(Some(path)) = crumpet_fetch::icons::fetch_picture(http, dir, &borrowed, &url, 2 * 1024 * 1024) {
                return Ok(Some(path));
            }
        }
    }
    own
}

/// A code for a phone's camera, as a picture: one dot per square with a clear margin
/// around it, to be drawn large without smoothing.
pub(crate) fn code_image(text: &str) -> slint::Image {
    let Some(code) = crumpet_fetch_accounts::steam_qr::code(text) else { return slint::Image::default() };
    const MARGIN: usize = 2;
    let side = code.size + 2 * MARGIN;
    let mut pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(side as u32, side as u32);
    for (at, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (at % side, at / side);
        let inside = (MARGIN..MARGIN + code.size).contains(&x) && (MARGIN..MARGIN + code.size).contains(&y);
        let dark = inside && code.dark[(y - MARGIN) * code.size + (x - MARGIN)];
        let shade = if dark { 0 } else { 255 };
        *pixel = slint::Rgba8Pixel { r: shade, g: shade, b: shade, a: 255 };
    }
    slint::Image::from_rgba8(pixels)
}

thread_local! {
    /// The store's own picture, decoded once, under the name its own app goes by.
    pub(crate) static OWN_PICTURE: RefCell<Option<(String, slint::Image)>> = const { RefCell::new(None) };
}

/// The store's own picture, for wherever the store itself is shown.
pub(crate) fn own_icon() -> slint::Image {
    if let Some(picture) = OWN_PICTURE.with(|kept| kept.borrow().as_ref().map(|(_, picture)| picture.clone())) {
        return picture;
    }
    let Ok(picture) = image::load_from_memory(ICON_PNG) else { return slint::Image::default() };
    let picture = picture.thumbnail(128, 128).to_rgba8();
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        picture.as_raw(),
        picture.width(),
        picture.height(),
    );
    slint::Image::from_rgba8(buffer)
}

pub(crate) const SITE_ICON: &str = "site:";

/// Stands for "ask the project itself for its logo" (a GitHub project's README).
pub(crate) const PROJECT_LOGO: &str = "project:";

/// What a pick is shown with: a game store's wide picture, else up to two of the
/// source's screenshots (or a GitHub README's), else nothing, which leaves its icon.
/// Runs off the interface's thread.
fn pick_pictures(app: &App, id: &AppId) -> (i32, Vec<slint::SharedPixelBuffer<slint::Rgba8Pixel>>, bool) {
    let catalog = app.catalog();
    let http = catalog.http();
    let wide = matches!(id.source, SourceKind::Steam | SourceKind::Gog);
    let mut urls = catalog.pictures(id);
    if urls.is_empty() && id.source == SourceKind::GitHub {
        let readme = catalog.about(id).ok().flatten().unwrap_or_default();
        urls = crumpet_fetch::screenshots::from_readme(&readme, id);
    }
    let dir = app.dirs.cache.join("screenshots");
    let shots: Vec<_> = urls
        .iter()
        .filter_map(|url| crumpet_fetch::screenshots::fetch(http.as_ref(), &dir, url).ok().flatten())
        .filter_map(|path| decode_screenshot(&path))
        .take(if wide { 1 } else { 2 })
        .collect();
    let trailer = wide && !shots.is_empty() && !catalog.videos(id).is_empty();
    let shape = match (shots.is_empty(), wide) {
        (true, _) => 0,
        (false, true) => 1,
        (false, false) => 2,
    };
    (shape, shots, trailer)
}

impl App {
    /// Fetch the pictures of the day's picks not yet asked for, and show each pick with
    /// what it has. Until they arrive, and where there are none, a pick shows its icon.
    pub(crate) fn load_pick_looks(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let picks: Vec<AppCard> = store.get_picks().iter().collect();
        let wanted: Vec<(AppId, bool)> = PICK_LOOKS.with(|looks| {
            let mut looks = looks.borrow_mut();
            picks
                .iter()
                .filter_map(|card| {
                    let id = card.id.to_string();
                    if looks.contains_key(&id) {
                        return None;
                    }
                    looks.insert(id.clone(), None);
                    // A pick from Crumpet Store's own list knows only its name and words; its
                    // source is asked for the rest (what it costs, what people think).
                    // ("Free" is said of such a pick before its source is asked.)
                    let bare = card.rating.is_empty() && card.headline.is_empty();
                    AppId::parse(&id).map(|id| (id, bare))
                })
                .collect()
        });
        self.show_pick_looks(ui);
        for (id, bare) in wanted {
            self.job(
                move |app| {
                    let found = pick_pictures(app, &id);
                    let listed = if bare { app.catalog().source_summary(&id).ok() } else { None };
                    (id, found, listed)
                },
                |app, ui, (id, (shape, shots, trailer), listed)| {
                    if let Some(listed) = listed {
                        let picks = ui.global::<Store>().get_picks();
                        for row in 0..picks.row_count() {
                            let Some(old) = picks.row_data(row) else { continue };
                            if old.id.as_str().eq_ignore_ascii_case(&id.to_string()) {
                                let fresh = crate::cards::at_the_top(app.card(&listed));
                                picks.set_row_data(
                                    row,
                                    AppCard {
                                        price: fresh.price,
                                        was: fresh.was,
                                        discount: fresh.discount,
                                        rating: fresh.rating,
                                        rating_count: fresh.rating_count,
                                        headline: fresh.headline,
                                        size: fresh.size,
                                        ..old
                                    },
                                );
                            }
                        }
                    }
                    let mut shots = shots.into_iter().map(slint::Image::from_rgba8);
                    let look = crate::PickLook {
                        shape,
                        first: shots.next().unwrap_or_default(),
                        second: shots.next().unwrap_or_default(),
                        trailer,
                        icon: slint::Image::default(),
                    };
                    PICK_LOOKS.with(|looks| looks.borrow_mut().insert(id.to_string(), Some(look)));
                    app.show_pick_looks(ui);
                },
            );
        }
    }

    /// The big new version's banner: what the new version brings, from its release
    /// notes (the GitHub release's text, the Mac App Store's "what's new"), and a
    /// picture, as a pick has. Asked for once for each app; nothing is said where the
    /// source has neither. [Flathub's release notes are not read: its listing gives
    /// none to Crumpet Store today.]
    fn load_update_look(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let big = store.get_sections().iter().find(|row| row.look == 2).and_then(|row| row.apps.row_data(0));
        let Some(card) = big else {
            store.set_update_brief(SharedString::new());
            store.set_update_shot(slint::Image::default());
            return;
        };
        let id = card.id.to_string();
        let known = UPDATE_LOOKS.with(|looks| {
            let mut looks = looks.borrow_mut();
            let known = looks.get(&id).cloned();
            if known.is_none() {
                looks.insert(id.clone(), None);
            }
            known
        });
        match known {
            Some(found) => {
                let (brief, shot) = found.unwrap_or_default();
                if store.get_update_brief() != brief.as_str() {
                    store.set_update_brief(brief.into());
                }
                if store.get_update_shot() != shot {
                    store.set_update_shot(shot);
                }
            }
            None => {
                let Some(app_id) = AppId::parse(&id) else { return };
                self.job(
                    move |app| {
                        let details = app.catalog().details(&app_id).ok();
                        let notes = details.and_then(|d| d.release).map(|r| r.notes).unwrap_or_default();
                        let (_, shots, _) = pick_pictures(app, &app_id);
                        (id, crate::text::brief_notes(&notes), shots.into_iter().next())
                    },
                    |app, ui, (id, brief, shot)| {
                        let shot = shot.map(slint::Image::from_rgba8).unwrap_or_default();
                        UPDATE_LOOKS.with(|looks| looks.borrow_mut().insert(id, Some((brief, shot))));
                        app.load_update_look(ui);
                    },
                );
            }
        }
    }

    /// Put each pick's look beside it, in the picks' order.
    fn show_pick_looks(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let looks: Vec<crate::PickLook> = PICK_LOOKS.with(|looks| {
            let looks = looks.borrow();
            store
                .get_picks()
                .iter()
                .map(|card| {
                    let look = looks.get(card.id.as_str()).cloned().flatten().unwrap_or_default();
                    // A pick with no picture of its own is drawn as its icon, large.
                    let icon = if look.shape == 0 && !card.adult {
                        picture_at(&card.id, Drawn::Pick)
                    } else {
                        slint::Image::default()
                    };
                    crate::PickLook { icon, ..look }
                })
                .collect()
        });
        let shown = store.get_pick_looks();
        let same = shown.row_count() == looks.len()
            && shown
                .iter()
                .zip(&looks)
                .all(|(a, b)| a.shape == b.shape && a.first == b.first && a.trailer == b.trailer && a.icon == b.icon);
        if !same {
            store.set_pick_looks(ModelRc::new(slint::VecModel::from(looks)));
        }
    }

    /// Fetch pictures for every app on screen that does not have one yet. Runs after
    /// each job, so whatever a job put on screen gets its pictures; owners already asked
    /// for are skipped, which is also what ends the chain.
    pub fn load_pictures(self: &Arc<Self>, ui: &AppWindow) {
        self.load_pick_looks(ui);
        self.load_update_look(ui);
        self.load_yours();
        self.load_side_by_side();
        self.load_home_news();
        self.load_home_review(ui);
        self.load_room();
        self.load_top_this_week();
        let store = ui.global::<Store>();
        // The window is another size than the pictures were decoded for (a TV's
        // window went full screen after the first of them arrived, or was moved to a
        // sharper screen): they are decoded again from the files kept, or every one
        // of them would be drawn stretched for as long as the store stays open.
        let sizes = picture_sizes(ui);
        if DECODED_FOR.replace(Some(sizes)).is_some_and(|before| before != sizes) {
            PICTURES.with(|pictures| pictures.borrow_mut().clear());
            LARGE.with(|large| large.borrow_mut().clear());
            self.pictures_requested.lock().unwrap().clear();
        }
        let mut shown: Vec<String> = Vec::new();
        // The home page's rows the person has had in view: a website's own icon is
        // fetched from the site, which learns of the visit, so not for rows never seen.
        let seen_rows = self.seen_rows.lock().unwrap().clone();
        let mut seen: HashSet<String> = HashSet::new();
        for section in store.get_sections().iter().chain(store.get_tv_rows().iter()) {
            shown.extend(section.apps.iter().map(|c| c.id.to_string()));
            if seen_rows.contains(section.title.as_str()) {
                seen.extend(section.apps.iter().map(|c| c.id.to_string()));
            }
        }
        shown.extend(store.get_everything().iter().map(|r| r.card.id.to_string()));
        for section in store.get_tv_library_rows().iter() {
            shown.extend(section.apps.iter().map(|c| c.id.to_string()));
        }
        shown.extend(store.get_owned().iter().map(|c| c.id.to_string()));
        // (These were never looked through: a favourite, a pick or an add-on showed
        // a picture only where another list happened to have fetched it.)
        for cards in [
            store.get_favourites(),
            store.get_picks(),
            store.get_add_ons(),
            store.get_also_installed(),
            store.get_updates_ready(),
        ] {
            shown.extend(cards.iter().map(|c| c.id.to_string()));
        }
        shown.push(store.get_app().id.to_string());
        shown.extend(store.get_similar().iter().map(|c| c.id.to_string()));
        // The home page, the library and the open app: few enough that a project's
        // own logo is looked for. A page of search results is not.
        let few: HashSet<String> = shown.iter().cloned().collect();
        // What is on a page of its own before the person: the open app, its like, the library.
        let mut on_a_page: HashSet<String> = HashSet::new();
        on_a_page.extend(store.get_everything().iter().map(|r| r.card.id.to_string()));
        for section in store.get_tv_library_rows().iter() {
            on_a_page.extend(section.apps.iter().map(|c| c.id.to_string()));
        }
        on_a_page.insert(store.get_app().id.to_string());
        on_a_page.extend(store.get_similar().iter().map(|c| c.id.to_string()));
        shown.extend(store.get_results().iter().map(|c| c.id.to_string()));

        // For each app: its own logo (an address the source gave, or one found earlier
        // and kept on disk), and its owner's picture to fall back on.
        // Steam games known by their number and name only (one installed, a
        // favourite, one in "Continue playing"): no list from Steam has said where
        // their picture is, and for most newer games that cannot be worked out.
        let mut unpictured: Vec<String> = Vec::new();
        let mut wanted: Vec<(String, AppId, Option<String>)> = {
            let mut requested = self.pictures_requested.lock().unwrap();
            let urls = self.icon_urls.lock().unwrap();
            let mut wanted = Vec::new();
            let icons = self.dirs.cache.join("icons");
            for id in shown.iter().filter_map(|id| AppId::parse(id)) {
                let own = crumpet_fetch::icons::app_key(&id);
                match urls.get(&id.to_string()) {
                    Some(url) => {
                        if requested.insert(own.clone()) {
                            wanted.push((own, id.clone(), Some(url.clone())));
                        }
                    }
                    // No address yet. A logo found on an earlier visit is used; otherwise
                    // the question stays open, because the address may still arrive.
                    // A website's picture comes from the site itself: only for one
                    // Crumpet Store lists, or one on a page the person has before them. Not
                    // for an address typed into a search: the site would learn of it.
                    None if id.source == SourceKind::Web => {
                        let before_them = seen.contains(&id.to_string()) || on_a_page.contains(&id.to_string());
                        if before_them && requested.insert(own.clone()) {
                            wanted.push((own, id.clone(), Some(SITE_ICON.to_string())));
                        }
                    }
                    None if requested.contains(&own) => {}
                    None => {
                        if id.source == SourceKind::Steam {
                            unpictured.push(id.key.clone());
                        }
                        let kept = crumpet_fetch::icons::cached(&icons, &own);
                        // Where the address follows from the app's name, or the project
                        // can be asked for its logo, a list shows it without the app's
                        // page having been opened first.
                        let how = if matches!(kept, Some(Some(_))) {
                            Some(String::new())
                        } else if let Some(url) = crumpet_fetch::icons::own_logo_url(&id) {
                            Some(url)
                        } else if id.source == SourceKind::GitHub && kept.is_none() && few.contains(&id.to_string()) {
                            Some(PROJECT_LOGO.to_string())
                        } else {
                            None
                        };
                        if let Some(how) = how {
                            requested.insert(own.clone());
                            wanted.push((own, id.clone(), Some(how)));
                        }
                    }
                }
                if let Some(owner) = crumpet_fetch::icons::icon_key(&id) {
                    if requested.insert(owner.clone()) {
                        wanted.push((owner, id, None));
                    }
                }
            }
            wanted
        };
        self.ask_for_art(unpictured);
        if wanted.is_empty() {
            return;
        }
        // No more than this many are fetched at once: a long list (everything an
        // account owns in a store) would otherwise start a hundred fetches together.
        // The rest are not forgotten: this runs again as each group arrives.
        const AT_ONCE: usize = 48;
        if wanted.len() > AT_ONCE {
            let mut requested = self.pictures_requested.lock().unwrap();
            for (key, _, _) in wanted.split_off(AT_ONCE) {
                requested.remove(&key);
            }
        }
        // A few at a time, each group on its own: a slow site holds up only its group,
        // and pictures appear as they arrive instead of all at the end.
        for group in wanted.chunks(4).map(<[_]>::to_vec) {
            let dir = self.dirs.cache.join("icons");
            self.job(
                move |app| {
                    let http = app.catalog().http();
                    group
                        .into_iter()
                        .filter_map(|(key, id, own)| {
                            let fetched = match own {
                                // No address: only what an earlier visit to its page left on disk.
                                Some(url) if url.is_empty() && id.source != SourceKind::Web => {
                                    Ok(crumpet_fetch::icons::cached(&dir, &key).flatten())
                                }
                                Some(url) if url.is_empty() || url == SITE_ICON => {
                                    site_picture(http.as_ref(), &dir, &key, &id)
                                }
                                Some(url) if url == PROJECT_LOGO => {
                                    crumpet_fetch::icons::fetch_project_logo(http.as_ref(), &dir, &key, &id)
                                }
                                Some(url) => crumpet_fetch::icons::fetch_picture(
                                    http.as_ref(),
                                    &dir,
                                    &key,
                                    &url,
                                    2 * 1024 * 1024,
                                ),
                                None => crumpet_fetch::icons::fetch(http.as_ref(), &dir, &id),
                            };
                            match fetched {
                                // Decoded here, off the interface's thread: a file
                                // that will not decode is simply not shown.
                                Ok(path) => {
                                    let path = path?;
                                    let pixels = decode_pixels(&path, first_edge(&path, sizes).0)?;
                                    Some((key, path, pixels))
                                }
                                // The network let it down, which says nothing about the
                                // picture: it is asked for again later, a couple of times.
                                Err(_) => {
                                    let mut failures = app.picture_failures.lock().unwrap();
                                    let count = failures.entry(key.clone()).or_insert(0);
                                    *count += 1;
                                    if *count <= 2 {
                                        app.pictures_requested.lock().unwrap().remove(&key);
                                    }
                                    None
                                }
                            }
                        })
                        .collect::<Vec<_>>()
                },
                move |app, ui, found| {
                    if found.is_empty() {
                        return;
                    }
                    // Decoded for a window that has changed size since: asked for
                    // again at the next look, not shown at the wrong size.
                    if DECODED_FOR.get() != Some(sizes) {
                        let mut requested = app.pictures_requested.lock().unwrap();
                        for (key, _, _) in &found {
                            requested.remove(key);
                        }
                        return;
                    }
                    PICTURES.with(|pictures| {
                        for (key, path, pixels) in found {
                            forget_large(&key);
                            used(&key);
                            pictures.borrow_mut().insert(key, picture_of(pixels, &path, sizes));
                        }
                    });
                    trim_wide();
                    app.repaint_pictures(ui);
                },
            );
        }
    }

    /// Ask Steam where the pictures of these games are, all in one go, once for each
    /// game while the store is open. What it says is kept as the address a list
    /// from Steam would have given, and the game's picture is then fetched like any
    /// other (and takes the place of a smaller one kept from before).
    fn ask_for_art(self: &Arc<Self>, keys: Vec<String>) {
        let keys: Vec<String> = {
            let mut asked = self.art_asked.lock().unwrap();
            keys.into_iter().filter(|key| asked.insert(key.clone())).collect()
        };
        if keys.is_empty() {
            return;
        }
        self.job(
            move |app| app.catalog().art(SourceKind::Steam, &keys),
            |app, _, found| {
                let mut urls = app.icon_urls.lock().unwrap();
                let mut requested = app.pictures_requested.lock().unwrap();
                for (key, url) in found {
                    let id = AppId::new(SourceKind::Steam, key);
                    // Looked for again, now that there is somewhere to look. (This
                    // runs before the look that follows every job.)
                    requested.remove(&crumpet_fetch::icons::app_key(&id));
                    urls.entry(id.to_string()).or_insert(url);
                }
            },
        );
    }

    /// Decode the larger pictures that were asked for while something was being
    /// shown (see `WANTED`), off the interface's thread, and paint them.
    pub(crate) fn decode_wanted(self: &Arc<Self>) {
        let wanted = WANTED.with(|wanted| std::mem::take(&mut *wanted.borrow_mut()));
        if wanted.is_empty() {
            return;
        }
        self.job(
            move |_| {
                wanted
                    .into_iter()
                    .map(|(key, path, edge)| {
                        let pixels = decode_pixels(&path, edge);
                        (key, edge, pixels)
                    })
                    .collect::<Vec<_>>()
            },
            |app, ui, decoded| {
                for (key, edge, pixels) in decoded {
                    // A file gone from the cache since: the tile's own stays.
                    let image = pixels
                        .map(slint::Image::from_rgba8)
                        .or_else(|| PICTURES.with(|pictures| pictures.borrow().get(&key).map(|p| p.small.clone())));
                    if let Some(image) = image {
                        keep_large((key, edge), image);
                    }
                }
                // What draws a picture by asking for it (`Store.picture-at`) asks again.
                let store = ui.global::<Store>();
                store.set_pictures_tick(store.get_pictures_tick().wrapping_add(1));
                app.repaint_pictures(ui);
            },
        );
    }

    /// Put pictures that have just arrived into the tiles already on screen. Only the
    /// tiles whose picture changed are touched: the lists stay as they are, where a
    /// full redraw would work every list out again and build every tile anew, once
    /// for each handful of pictures.
    pub(crate) fn repaint_pictures(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let own = self.store_app.as_ref().map(|id| id.to_string());
        // The store's own tile keeps the picture it was built with.
        let fresh = |card: &AppCard| -> Option<slint::Image> {
            if own.as_ref().is_some_and(|own| own.eq_ignore_ascii_case(card.id.as_str())) {
                return None;
            }
            // Something for adults keeps its logo covered in a list.
            if card.adult {
                return None;
            }
            let icon = picture_for(&card.id);
            (icon != card.icon).then_some(icon)
        };
        let repaint = |cards: ModelRc<AppCard>| {
            for row in 0..cards.row_count() {
                let Some(mut card) = cards.row_data(row) else { continue };
                if let Some(icon) = fresh(&card) {
                    card.icon = icon;
                    cards.set_row_data(row, card);
                }
            }
        };
        // The cards shown large: the open page's, the day's picks, and a row of one
        // app drawn as a banner (a big new version, a pick between the rows).
        let large = |card: &AppCard| {
            let own_card = own.as_ref().is_some_and(|own| own.eq_ignore_ascii_case(card.id.as_str()));
            let icon = large_picture_for(&card.id);
            (!own_card && icon.size().width > 0 && icon != card.icon).then_some(icon)
        };
        let repaint_large = |cards: ModelRc<AppCard>| {
            for row in 0..cards.row_count() {
                let Some(card) = cards.row_data(row) else { continue };
                if let Some(icon) = large(&card) {
                    cards.set_row_data(row, AppCard { icon, ..card });
                }
            }
        };
        for rows in [store.get_sections(), store.get_tv_rows(), store.get_tv_library_rows()] {
            for section in rows.iter() {
                if crate::cards::drawn_large(&section) {
                    repaint_large(section.apps);
                } else {
                    repaint(section.apps);
                }
            }
        }
        repaint(store.get_results());
        repaint(store.get_similar());
        repaint(store.get_owned());
        repaint(store.get_favourites());
        repaint(store.get_add_ons());
        repaint(store.get_also_installed());
        repaint(store.get_updates_ready());
        for library in [store.get_library(), store.get_everything()] {
            for row in 0..library.row_count() {
                let Some(mut entry) = library.row_data(row) else { continue };
                if let Some(icon) = fresh(&entry.card) {
                    entry.card.icon = icon;
                    library.set_row_data(row, entry);
                }
            }
        }
        let app = store.get_app();
        if let Some(icon) = large(&app) {
            store.set_app(AppCard { icon, ..app });
        }
        repaint_large(store.get_picks());
        self.show_pick_looks(ui);
        tint_banners(ui);
    }
}

/// Give the apps shown as banners (the day's picks, a big new version, what is on
/// sale) their icons' colours, once the icons are here.
pub(crate) fn tint_banners(ui: &AppWindow) {
    let store = ui.global::<Store>();
    let tint = |cards: ModelRc<AppCard>| {
        for row in 0..cards.row_count() {
            let Some(card) = cards.row_data(row) else { continue };
            let after = tinted(card.clone());
            if after.tint != card.tint || after.tinted != card.tinted {
                cards.set_row_data(row, after);
            }
        }
    };
    tint(store.get_picks());
    for rows in [store.get_sections(), store.get_tv_rows()] {
        for section in rows.iter().filter(|section| matches!(section.look, 1..=4)) {
            tint(section.apps);
        }
    }
    let app = store.get_app();
    let after = tinted(app.clone());
    if after.tint != app.tint || after.tinted != app.tinted {
        store.set_app(after);
    }
}

#[cfg(test)]
mod tests {
    use super::icon_colour;
    use slint::Rgba8Pixel;

    /// A pixel's red, green, blue and how opaque it is.
    type Rgba = (u8, u8, u8, u8);

    fn icon(parts: &[(Rgba, usize)]) -> Vec<Rgba8Pixel> {
        parts.iter().flat_map(|&((r, g, b, a), n)| std::iter::repeat_n(Rgba8Pixel { r, g, b, a }, n)).collect()
    }

    #[test]
    fn an_icon_is_known_by_the_colour_most_of_it_is() {
        // Hulu's: a green letter on black.
        let found = icon_colour(&icon(&[((0, 0, 0, 255), 700), ((28, 231, 131, 255), 300)])).unwrap();
        assert!(found.green() > found.red() && found.green() > found.blue(), "{found:?}");
        // Mostly blue with a little orange: blue.
        let found = icon_colour(&icon(&[((40, 110, 220, 255), 600), ((240, 120, 20, 255), 150)])).unwrap();
        assert!(found.blue() > found.red(), "{found:?}");
        // What cannot be seen does not count.
        let found = icon_colour(&icon(&[((240, 30, 30, 0), 900), ((30, 160, 60, 255), 100)])).unwrap();
        assert!(found.green() > found.red(), "{found:?}");
    }

    #[test]
    fn a_games_wide_art_is_decoded_at_its_tiles_size_the_first_time() {
        use super::{decode_pixels, first_edge, Sizes};
        let dir = std::env::temp_dir().join(format!("crumpet-wide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, w: u32, h: u32| {
            let path = dir.join(name);
            image::RgbaImage::from_pixel(w, h, image::Rgba([40, 90, 200, 255])).save(&path).unwrap();
            path
        };
        // A 1080p TV: an icon is 64 across, a tile's art 240 high.
        let tv = Sizes { small: 64, top: 120, pick: 300, wide: 240 };
        let capsule = save("capsule.png", 616, 353);
        assert_eq!(first_edge(&capsule, tv), (240, true));
        let pixels = decode_pixels(&capsule, first_edge(&capsule, tv).0).unwrap();
        // Whole, in its own shape, and as high as the tile: never an icon stretched.
        assert_eq!((pixels.width(), pixels.height()), (419, 240));
        // A small strip from an old cache is not blown up: it is as large as it is.
        let strip = save("strip.png", 231, 87);
        assert_eq!(first_edge(&strip, tv).0, 87);
        // An icon is an icon, and a layout with no such tiles treats art as one.
        let logo = save("logo.png", 256, 256);
        assert_eq!(first_edge(&logo, tv).0, 64);
        let desk = Sizes { small: 44, top: 88, pick: 132, wide: 44 };
        assert_eq!(first_edge(&capsule, desk).0, 44);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_black_and_white_icon_has_no_colour_of_its_own() {
        assert_eq!(icon_colour(&icon(&[((0, 0, 0, 255), 500), ((255, 255, 255, 255), 500)])), None);
        assert_eq!(icon_colour(&icon(&[((128, 128, 130, 255), 1000)])), None);
        assert_eq!(icon_colour(&[]), None);
    }

    #[test]
    fn a_banner_colour_is_never_too_bright_or_too_dark() {
        for pixel in [(255, 255, 0, 255), (10, 20, 90, 255), (255, 0, 200, 255), (30, 230, 130, 255)] {
            let found = icon_colour(&icon(&[(pixel, 100)])).unwrap();
            let high = found.red().max(found.green()).max(found.blue());
            assert!((100..=218).contains(&high), "{pixel:?} became {found:?}");
            // White words over it, darkened as a banner is, can be read.
            let shade = |c: u8| c as f32 / 255.0 / super::BANNER_SHADE;
            assert!(
                super::white_reads_on((shade(found.red()), shade(found.green()), shade(found.blue()))),
                "{found:?}"
            );
        }
    }
}
