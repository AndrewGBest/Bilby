//! Reading a store's video stream: the playlists that say where its pieces are, and
//! the pieces themselves, down to the pictures and sound a decoder is given.
//!
//! Stores publish trailers as HLS: a list of versions of the video at several sizes,
//! each a list of short pieces in the MP4 format (one opening piece that describes
//! the track, then the pieces of video or sound). This module reads those. It decodes
//! nothing: the pictures stay H.264 and the sound AAC, for the app's decoders.
//!
//! Only as much of each format is read as these streams use. Anything else gives
//! `None` or nothing, and the app then plays the video some other way.
//! [Tried against Steam's trailers.]

use std::ops::Range;

/// One size the video is offered at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

/// The first list: the sizes on offer, and the sound that goes with all of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Master {
    pub variants: Vec<Variant>,
    pub audio: Option<String>,
}

/// One version's list: its opening piece and the rest, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub init: String,
    pub segments: Vec<String>,
    /// How long each piece lasts, in seconds, as the list says. As many as `segments`.
    pub lengths: Vec<f32>,
}

impl Playlist {
    /// How long the whole of it lasts, in seconds.
    pub fn length(&self) -> f32 {
        self.lengths.iter().sum()
    }

    /// The piece that is playing `seconds` in, and how far in that piece starts.
    pub fn piece_at(&self, seconds: f32) -> (usize, f32) {
        let mut starts = 0.0;
        for (at, length) in self.lengths.iter().enumerate() {
            if seconds < starts + length || at + 1 == self.lengths.len() {
                return (at, starts);
            }
            starts += length;
        }
        (0, 0.0)
    }
}

/// An address in a list is usually given beside the list's own.
pub fn beside(list: &str, address: &str) -> String {
    if address.starts_with("https://") || address.starts_with("http://") {
        return address.to_string();
    }
    let folder = list.split('?').next().unwrap_or(list).rsplit_once('/').map_or("", |(folder, _)| folder);
    format!("{folder}/{address}")
}

fn quoted<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = &line[line.find(&format!("{name}=\""))? + name.len() + 2..];
    rest.split('"').next()
}

pub fn master(text: &str, list: &str) -> Master {
    let mut found = Master::default();
    let mut size = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with("#EXT-X-MEDIA:") && line.contains("TYPE=AUDIO") {
            found.audio = found.audio.or_else(|| quoted(line, "URI").map(|address| beside(list, address)));
        } else if let Some(about) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            // H.264 only: the one kind of picture the app can decode.
            let ours = quoted(about, "CODECS").is_none_or(|codecs| codecs.contains("avc1"));
            size = about
                .split("RESOLUTION=")
                .nth(1)
                .and_then(|rest| rest.split(',').next())
                .and_then(|size| size.split_once('x'))
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                .filter(|_| ours);
        } else if !line.is_empty() && !line.starts_with('#') {
            if let Some((width, height)) = size.take() {
                found.variants.push(Variant { url: beside(list, line), width, height });
            }
        }
    }
    found
}

pub fn playlist(text: &str, list: &str) -> Option<Playlist> {
    let mut init = None;
    let (mut segments, mut lengths) = (Vec::new(), Vec::new());
    // The line before each piece says how long it lasts: "#EXTINF:4.004,".
    let mut lasts = 0.0;
    for line in text.lines().map(str::trim) {
        if line.starts_with("#EXT-X-MAP:") {
            init = quoted(line, "URI").map(|address| beside(list, address));
        } else if let Some(said) = line.strip_prefix("#EXTINF:") {
            lasts =
                said.split(',').next().and_then(|n| n.trim().parse::<f32>().ok()).filter(|n| *n > 0.0).unwrap_or(0.0);
        } else if !line.is_empty() && !line.starts_with('#') {
            segments.push(beside(list, line));
            lengths.push(std::mem::take(&mut lasts));
        }
    }
    (!segments.is_empty()).then_some(Playlist { init: init?, segments, lengths })
}

/// The size to play in a view this tall: the largest that is not wasted on it, and
/// never more than 720 lines, which is as much as is decoded smoothly without help
/// from the graphics card.
pub fn pick(variants: &[Variant], view_height: u32) -> Option<&Variant> {
    let limit = view_height.clamp(360, 720);
    let fitting = variants.iter().filter(|v| v.height <= limit).max_by_key(|v| v.height);
    fitting.or_else(|| variants.iter().min_by_key(|v| v.height))
}

/// What a track holds, from its opening piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Codec {
    H264 {
        /// The settings a decoder needs before any picture, each a whole unit.
        sets: Vec<Vec<u8>>,
        /// How many bytes say how long each unit of a picture is.
        length_size: usize,
        width: u32,
        height: u32,
    },
    Aac {
        /// The decoder's settings, as the stream gives them.
        config: Vec<u8>,
        rate: u32,
        channels: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// How many ticks of this track's clock make a second.
    pub timescale: u32,
    pub codec: Codec,
    /// What a piece leaves unsaid about its samples.
    default_duration: u32,
    default_size: u32,
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as u32)
}

/// The boxes in a stretch of an MP4 file: each one's name, where it starts, and what
/// is in it. A box that says it is longer than the file ends the walk.
fn boxes(bytes: &[u8], within: Range<usize>) -> Vec<([u8; 4], usize, Range<usize>)> {
    let mut found = Vec::new();
    let mut at = within.start;
    while at + 8 <= within.end {
        let Some(size) = be32(bytes, at) else { break };
        let name: [u8; 4] = bytes[at + 4..at + 8].try_into().unwrap_or_default();
        let (header, size) = match size {
            0 => (8, within.end - at),
            1 => {
                let Some(long) = bytes.get(at + 8..at + 16) else { break };
                (16, u64::from_be_bytes(long.try_into().unwrap_or_default()) as usize)
            }
            size => (8, size as usize),
        };
        if size < header || at + size > within.end {
            break;
        }
        found.push((name, at, at + header..at + size));
        at += size;
    }
    found
}

fn inside(bytes: &[u8], within: Range<usize>, path: &[&[u8; 4]]) -> Option<Range<usize>> {
    let mut within = within;
    for name in path {
        within = boxes(bytes, within).into_iter().find(|(found, _, _)| found == *name)?.2;
    }
    Some(within)
}

/// Read a track's opening piece.
pub fn track(init: &[u8]) -> Option<Track> {
    let moov = inside(init, 0..init.len(), &[b"moov"])?;
    let media = inside(init, moov.clone(), &[b"trak", b"mdia"])?;
    let header = inside(init, media.clone(), &[b"mdhd"])?;
    // A longer header keeps its two dates in eight bytes each, not four.
    let timescale = be32(init, header.start + if init.get(header.start)? == &1 { 20 } else { 12 })?;
    let described = inside(init, media, &[b"minf", b"stbl", b"stsd"])?;
    let (name, _, entry) = boxes(init, described.start + 8..described.end).into_iter().next()?;
    let codec = match &name {
        b"avc1" | b"avc3" => {
            let (width, height) = (be16(init, entry.start + 24)?, be16(init, entry.start + 26)?);
            let settings = inside(init, entry.start + 78..entry.end, &[b"avcC"])?;
            let at = settings.start;
            let length_size = (*init.get(at + 4)? & 3) as usize + 1;
            let mut sets = Vec::new();
            let mut next = at + 5;
            // The sequence's settings, then the pictures': a count, then each with its length.
            for mask in [0x1f, 0xff] {
                let count = init.get(next)? & mask;
                next += 1;
                for _ in 0..count {
                    let length = be16(init, next)? as usize;
                    sets.push(init.get(next + 2..next + 2 + length)?.to_vec());
                    next += 2 + length;
                }
            }
            Codec::H264 { sets, length_size, width, height }
        }
        b"mp4a" => {
            let channels = be16(init, entry.start + 16)?;
            let rate = be32(init, entry.start + 24)? >> 16;
            let described = inside(init, entry.start + 28..entry.end, &[b"esds"])?;
            Codec::Aac { config: decoder_config(init.get(described.start + 4..described.end)?)?, rate, channels }
        }
        _ => return None,
    };
    let defaults = inside(init, moov, &[b"mvex", b"trex"]);
    let default = |at: usize| defaults.as_ref().and_then(|d| be32(init, d.start + at)).unwrap_or(0);
    Some(Track { timescale, codec, default_duration: default(12), default_size: default(16) })
}

/// The decoder's settings, three descriptions deep in the sound's "esds" box. Each
/// description is a tag, a length written in up to four bytes, and what it holds.
fn decoder_config(mut bytes: &[u8]) -> Option<Vec<u8>> {
    loop {
        let tag = *bytes.first()?;
        let mut length = 0usize;
        let mut at = 1;
        loop {
            let byte = *bytes.get(at)?;
            at += 1;
            length = (length << 7) | (byte & 0x7f) as usize;
            if byte & 0x80 == 0 || at > 4 {
                break;
            }
        }
        let held = bytes.get(at..at + length)?;
        bytes = match tag {
            // The stream's description: its number and a byte of flags, then the next.
            3 => held.get(3..)?,
            // The decoder's: thirteen bytes about the kind and rate, then the next.
            4 => held.get(13..)?,
            5 => return Some(held.to_vec()),
            _ => bytes.get(at + length..)?,
        };
    }
}

/// For a part of a box that is always there, flags or no flags.
const ALWAYS: u32 = 0;

/// The samples of one piece: where each one's bytes are, and how long it lasts in
/// the track's ticks. A picture's sample is one frame; a sound's, a short stretch.
pub fn samples(track: &Track, piece: &[u8]) -> Vec<(Range<usize>, u32)> {
    let mut found = Vec::new();
    for (name, start, body) in boxes(piece, 0..piece.len()) {
        if &name != b"moof" {
            continue;
        }
        for (name, _, fragment) in boxes(piece, body) {
            if &name != b"traf" {
                continue;
            }
            let (mut duration, mut size) = (track.default_duration, track.default_size);
            for (name, _, held) in boxes(piece, fragment) {
                let Some(flags) = be32(piece, held.start).map(|f| f & 0x00ff_ffff) else { continue };
                let mut at = held.start + 4;
                // Each thing is there only if its flag is set; `take` steps over it.
                let mut take = |flag: u32, bytes: usize| -> Option<u32> {
                    if flag != ALWAYS && flags & flag == 0 {
                        return None;
                    }
                    at += bytes;
                    be32(piece, at - 4)
                };
                match &name {
                    b"tfhd" => {
                        take(ALWAYS, 4);
                        take(0x1, 8);
                        take(0x2, 4);
                        duration = take(0x8, 4).unwrap_or(duration);
                        size = take(0x10, 4).unwrap_or(size);
                    }
                    b"trun" => {
                        let Some(count) = take(ALWAYS, 4) else { continue };
                        // Where the first sample is, counted from the start of this "moof".
                        let Some(offset) = take(0x1, 4) else { continue };
                        take(0x4, 4);
                        let mut data = start + offset as i32 as usize;
                        for _ in 0..count {
                            let lasts = take(0x100, 4).unwrap_or(duration);
                            let long = take(0x200, 4).unwrap_or(size) as usize;
                            take(0x400, 4);
                            take(0x800, 4);
                            if long == 0 || data + long > piece.len() {
                                return found;
                            }
                            found.push((data..data + long, lasts));
                            data += long;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    found
}

/// A picture's sample as an H.264 decoder reads it: each unit after a start mark in
/// place of its length.
pub fn with_start_marks(sample: &[u8], length_size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(sample.len() + 16);
    let mut at = 0;
    while at + length_size <= sample.len() {
        let length = sample[at..at + length_size].iter().fold(0usize, |n, byte| (n << 8) | *byte as usize);
        at += length_size;
        let Some(unit) = sample.get(at..at + length) else { break };
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
        at += length;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "https://video.example/trailers/1/master.m3u8?t=5";

    #[test]
    fn the_lists_are_read_and_a_size_is_picked() {
        let text = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"Default\",URI=\"sound.m3u8\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=5800000,CODECS=\"avc1.640029,mp4a.40.2\",RESOLUTION=1920x1080,AUDIO=\"audio\"\nbig.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=2600000,CODECS=\"avc1.640029,mp4a.40.2\",RESOLUTION=1280x720\nmiddle.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS=\"av01.0.05M.08\",RESOLUTION=1280x720\nother.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1000000,CODECS=\"avc1.640029\",RESOLUTION=640x360\nsmall.m3u8\n";
        let found = master(text, LIST);
        assert_eq!(found.audio.as_deref(), Some("https://video.example/trailers/1/sound.m3u8"));
        let sizes: Vec<u32> = found.variants.iter().map(|v| v.height).collect();
        assert_eq!(sizes, [1080, 720, 360], "the one that is not H.264 is left out");
        assert_eq!(pick(&found.variants, 2000).unwrap().height, 720, "never more than 720 lines");
        assert_eq!(pick(&found.variants, 500).unwrap().height, 360);
        assert_eq!(pick(&found.variants, 100).unwrap().height, 360);

        let one = playlist(
            "#EXTM3U\n#EXT-X-MAP:URI=\"v/init.m4s\"\n#EXTINF:3\nv/1.m4s\n#EXTINF:3\nhttps://other.example/2.m4s\n",
            LIST,
        )
        .unwrap();
        assert_eq!(one.init, "https://video.example/trailers/1/v/init.m4s");
        assert_eq!(one.segments, ["https://video.example/trailers/1/v/1.m4s", "https://other.example/2.m4s"]);
        assert_eq!(playlist("#EXTM3U\n#EXTINF:3\n1.ts\n", LIST), None, "no opening piece: not this kind of stream");
        // How long it is, and which piece is playing at a moment in it.
        let timed = playlist(
            "#EXTM3U\n#EXT-X-MAP:URI=\"i.m4s\"\n#EXTINF:4.0,\n1.m4s\n#EXTINF:4.0,\n2.m4s\n#EXTINF:2.5,\n3.m4s\n",
            LIST,
        )
        .unwrap();
        assert_eq!((timed.lengths.clone(), timed.length()), (vec![4.0, 4.0, 2.5], 10.5));
        assert_eq!(
            [timed.piece_at(0.0), timed.piece_at(3.9), timed.piece_at(4.0), timed.piece_at(9.0)],
            [(0, 0.0), (0, 0.0), (1, 4.0), (2, 8.0)]
        );
        assert_eq!(timed.piece_at(99.0), (2, 8.0), "past the end is the last piece");
    }

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(name);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn a_piece_gives_up_its_samples() {
        // Two samples, of 3 and 2 bytes, lasting 512 ticks each by the piece's own word.
        let mut header = vec![0, 2, 0, 0x08, 0, 0, 0, 1];
        header.extend(512u32.to_be_bytes());
        let mut run = vec![0, 0, 2, 0x01, 0, 0, 0, 2];
        // The samples start after this whole "moof" and the eight bytes that open "mdat".
        let moof = 8 + 8 + (8 + header.len()) + (8 + run.len() + 12);
        run.extend(((moof + 8) as u32).to_be_bytes());
        run.extend(3u32.to_be_bytes());
        run.extend(2u32.to_be_bytes());
        let fragment = boxed(b"traf", &[boxed(b"tfhd", &header), boxed(b"trun", &run)].concat());
        let piece = [boxed(b"moof", &fragment), boxed(b"mdat", b"abcde")].concat();
        let track = Track {
            timescale: 15360,
            codec: Codec::Aac { config: vec![], rate: 0, channels: 0 },
            default_duration: 0,
            default_size: 0,
        };
        let found = samples(&track, &piece);
        let read: Vec<(&[u8], u32)> = found.iter().map(|(range, lasts)| (&piece[range.clone()], *lasts)).collect();
        assert_eq!(read, [(&b"abc"[..], 512), (&b"de"[..], 512)]);
        // A piece cut short gives what it has and stops, without reading past the end.
        assert!(samples(&track, &piece[..piece.len() - 3]).len() <= 1);
        assert!(samples(&track, b"not a piece at all").is_empty());
    }

    #[test]
    fn units_get_start_marks() {
        let sample = [0, 0, 0, 2, 0x65, 0x88, 0, 0, 0, 1, 0x41];
        assert_eq!(with_start_marks(&sample, 4), [0, 0, 0, 1, 0x65, 0x88, 0, 0, 0, 1, 0x41]);
        assert_eq!(with_start_marks(&[0, 0, 0, 9, 1], 4), [] as [u8; 0], "a length past the end is not followed");
    }
}
