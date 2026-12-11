//! Translating a short text on the device, with nothing sent anywhere.
//!
//! What people write about an app is often not in the language of whoever is reading
//! it. The translating is done here, on the device, by the open models Firefox's own
//! translator uses (Mozilla's, under the MPL-2.0), run by the `fxtranslate` crate in
//! its plain mode: no part of a review leaves the device to be translated.
//!
//! A model translates one way between English and one other language, and is a
//! "language pack": a folder of three or four files, some 20 to 50 MB on the device
//! (14 to 37 MB to fetch),
//!
//! ```text
//! <packs>/<from>-<to>/model.<…>.bin       the model
//! <packs>/<from>-<to>/vocab.<…>.spm       its words (or srcvocab.… and trgvocab.…)
//! <packs>/<from>-<to>/lex.<…>.bin         a short list that speeds it up, where it has one
//! ```
//!
//! German to Japanese is two packs, German to English and English to Japanese, one
//! after the other. A pack is fetched ([`fetch_pack`]) only when the person asks for
//! a translation that needs it, from Crumpet Store's own copies of Mozilla's files (the
//! repository `bilby-language-packs`: Mozilla's hosting is for Firefox, not for
//! other programs), and each file is checked twice against the list before it is
//! used: as it came, and as it unpacks.
//!
//! What those checks are worth, said plainly: the list and the files come from the
//! same repository, so they catch a file damaged or cut short on the way, and a
//! file swapped without the list. They do not catch the repository itself being
//! changed by someone who can write to it; a pack is trusted as far as that
//! repository is, which is Crumpet Store's maintainer's, as Crumpet Store's own releases are.
//!
//! [Tried for real on Arch on 2026-12-05 with Mozilla's packs for German, Japanese and
//! Arabic: a review of a few sentences is translated in about a second, readably.
//! That it builds for Windows, macOS and Android was checked; that it runs there
//! was not.]

use crumpet_fetch::error::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The language every pack has on one side.
const HUB: &str = "en"; // (not shown)

/// The most that is translated at once. A review is a few hundred letters; this is
/// several times the longest Crumpet Store shows. It is a bound on work, not on reading: the
/// engine takes its time by the word, and a text of thousands of rare signs with no
/// full stop in it would keep a processor busy for minutes.
const MOST_LETTERS: usize = 3000;

/// And the longest one translation may take before it is given up, looked at before
/// each piece of the text is translated.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(30);

/// The longest piece handed to the engine in one go. A sentence is a piece; a
/// "sentence" longer than this (a wall of letters with no full stop) is cut into
/// several. So no one piece is much work, and the time above is looked at often.
const LONGEST_PIECE: usize = 300;

/// The largest a pack's files are taken to be: several times what any is. One that
/// is larger is not a pack, and is not read into memory to find that out.
const LARGEST_MODEL: u64 = 400 * 1024 * 1024;
const LARGEST_WORDS: u64 = 40 * 1024 * 1024;

/// A language as packs name it: two or three small letters ("de"), or Chinese by its
/// writing ("zh-Hans"). Nothing that could be a path.
pub fn language_ok(code: &str) -> bool {
    let (base, script) = code.split_once('-').unwrap_or((code, "Latn")); // (not shown)
    (2..=3).contains(&base.len())
        && base.chars().all(|c| c.is_ascii_lowercase())
        && script.len() == 4
        && script.chars().all(|c| c.is_ascii_alphabetic())
}

/// The folder one pack is kept in. (Only ever asked with codes [`way`] has passed.)
fn pack_folder(packs: &Path, from: &str, to: &str) -> PathBuf {
    packs.join(format!("{from}-{to}"))
}

/// A pack's files, found by how each is named.
#[derive(Debug, Clone, PartialEq)]
pub struct PackFiles {
    pub model: PathBuf,
    pub words_from: PathBuf,
    pub words_to: PathBuf,
    /// The short list that spares the model weighing every word it knows at every
    /// step, where the pack has one.
    pub short_list: Option<PathBuf>,
}

/// The files of the pack in `folder`, when all it needs are there, each once. A
/// folder with two files that could be the model, or a half-written one beside the
/// whole, is not a pack: which of them would be read is chance, and a wrong
/// vocabulary is not noticed, it only translates into nonsense.
pub fn files_in(folder: &Path) -> Option<PackFiles> {
    // Each kind of file, by how Mozilla names it: where its name starts and ends, and
    // the largest it may be.
    const KINDS: [(&str, &str, u64); 5] = [
        ("model.", ".bin", LARGEST_MODEL),    // (not shown)
        ("vocab.", ".spm", LARGEST_WORDS),    // (not shown)
        ("srcvocab.", ".spm", LARGEST_WORDS), // (not shown)
        ("trgvocab.", ".spm", LARGEST_WORDS), // (not shown)
        ("lex.", ".bin", LARGEST_MODEL),      // (not shown)
    ];
    let mut found: [Option<PathBuf>; 5] = Default::default();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(kind) = KINDS.iter().position(|(start, end, _)| name.starts_with(start) && name.ends_with(end)) else {
            continue;
        };
        // A file of its own, not a link to one somewhere else, and of a pack's size.
        let is_one = std::fs::symlink_metadata(entry.path())
            .is_ok_and(|about| about.is_file() && about.len() > 0 && about.len() <= KINDS[kind].2);
        if !is_one || found[kind].is_some() {
            return None;
        }
        found[kind] = Some(entry.path());
    }
    let [model, both, from, to, short_list] = found;
    let (words_from, words_to) = match (both, from, to) {
        (Some(both), None, None) => (both.clone(), both),
        (None, Some(from), Some(to)) => (from, to),
        _ => return None,
    };
    Some(PackFiles { model: model?, words_from, words_to, short_list })
}

/// The packs a translation from one language to another goes through, in order:
/// one, where English is on either side; two, by way of English, otherwise. `None`
/// for a language to itself, or for something that is not a language's code.
pub fn way(from: &str, to: &str) -> Option<Vec<(String, String)>> {
    if from == to || !language_ok(from) || !language_ok(to) {
        return None;
    }
    let leg = |from: &str, to: &str| (from.to_string(), to.to_string());
    Some(match (from == HUB, to == HUB) {
        (true, _) | (_, true) => vec![leg(from, to)],
        _ => vec![leg(from, HUB), leg(HUB, to)],
    })
}

/// The packs still missing before a text can be translated from one language to
/// another: none when it can be done now. `None` where there is no such
/// translation at all (see [`way`]), which is not the same as "ready".
pub fn missing(packs: &Path, from: &str, to: &str) -> Option<Vec<(String, String)>> {
    Some(way(from, to)?.into_iter().filter(|(from, to)| files_in(&pack_folder(packs, from, to)).is_none()).collect())
}

/// A sentence as the pieces it is translated in: itself, unless it is longer than
/// [`LONGEST_PIECE`], when it is cut there, at a space where there is one near.
fn pieces_of(sentence: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = sentence;
    while rest.chars().count() > LONGEST_PIECE {
        let end = rest.char_indices().nth(LONGEST_PIECE).map_or(rest.len(), |(at, _)| at);
        // Back to the last space in the latter half, so that a word is not cut in two.
        let half = rest.char_indices().nth(LONGEST_PIECE / 2).map_or(0, |(at, _)| at);
        let cut = rest[half..end].rfind(char::is_whitespace).map_or(end, |at| half + at + 1);
        pieces.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

/// The list of packs there are to fetch: Crumpet Store's copies of Mozilla's models.
pub const PACKS_LIST: &str =
    "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Store-Language-Packs/published/index.json"; // (not shown)

/// The only place a pack's files are fetched from: that repository's releases, under
/// the name it had when Crumpet Store was Bilby (the published list still says so;
/// GitHub sends those addresses on to where it is now) ...
const PACKS_FROM: &str = "https://github.com/AndrewGBest/bilby-language-packs/releases/download/"; // (not shown)
/// ... or where it is now, under OnCrumpet (see `moved`).
const PACKS_FROM_MOVED: &str = "https://github.com/OnCrumpet/Crumpet-Store-Language-Packs/releases/download/"; // (not shown)

/// A language as the packs name it, for one of Crumpet Store's own codes: the same, but
/// that Chinese is named by its writing there, and Crumpet Store's is the simplified one.
pub fn as_packs_name(language: &str) -> &str {
    match language {
        "zh" => "zh-Hans", // (not shown)
        other => other,
    }
}

/// One file of a pack, as the list describes it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct OfferedFile {
    pub name: String,
    pub url: String,
    /// As fetched (compressed): how large, and its SHA-256.
    pub size: u64,
    pub sha256: String,
    /// As unpacked: the same two.
    pub unpacked_size: u64,
    pub unpacked_sha256: String,
}

/// A pack there is to fetch.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Offered {
    pub from: String,
    pub to: String,
    pub files: Vec<OfferedFile>,
}

impl Offered {
    /// How much there is to fetch for it, in bytes.
    pub fn to_fetch(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// Is this a pack as the list should describe one? Languages that are languages, to
/// or from English; files named as a pack's files are, each kind once; fetched from
/// the packs' own repository and nowhere else; of a pack's size; with checksums that
/// are checksums. Asked of every pack in the list, and again of the one handed to
/// [`fetch_pack`], since its names become paths.
fn described_properly(pack: &Offered) -> bool {
    let checksum =
        |text: &str| text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    let plain = |name: &str| {
        !name.is_empty()
            && name.len() <= 80
            && !name.starts_with('.')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    let kinds: [(&str, &str, u64); 5] = [
        ("model.", ".bin", LARGEST_MODEL),    // (not shown)
        ("vocab.", ".spm", LARGEST_WORDS),    // (not shown)
        ("srcvocab.", ".spm", LARGEST_WORDS), // (not shown)
        ("trgvocab.", ".spm", LARGEST_WORDS), // (not shown)
        ("lex.", ".bin", LARGEST_MODEL),      // (not shown)
    ];
    let languages = way(&pack.from, &pack.to).is_some_and(|way| way.len() == 1);
    let mut seen = [false; 5];
    let files = pack.files.iter().all(|file| {
        let kind = kinds.iter().position(|(start, end, _)| file.name.starts_with(start) && file.name.ends_with(end));
        let Some(kind) = kind.filter(|kind| !std::mem::replace(&mut seen[*kind], true)) else { return false };
        plain(&file.name)
            && file
                .url
                .strip_prefix(PACKS_FROM)
                .or_else(|| file.url.strip_prefix(PACKS_FROM_MOVED))
                .is_some_and(|rest| rest.split_once('/').is_some_and(|(release, name)| plain(release) && plain(name)))
            && (1..=kinds[kind].2).contains(&file.unpacked_size)
            && (1..=kinds[kind].2).contains(&file.size)
            && checksum(&file.sha256)
            && checksum(&file.unpacked_sha256)
    });
    // A model, and its words: one vocabulary, or one for each side.
    languages && files && seen[0] && (seen[1] != (seen[2] && seen[3])) && seen[2] == seen[3]
}

/// The packs the list offers, each checked: a pack the list describes in a way this
/// does not hold with is left out, not half believed. What is held with: languages
/// that are languages; files named as a pack's files are, each kind once; fetched
/// from the packs' own repository and nowhere else; of a pack's size; with
/// checksums that are checksums.
pub fn offered(list: &str) -> Result<Vec<Offered>> {
    #[derive(serde::Deserialize)]
    struct List {
        format: u32,
        #[serde(default)]
        packs: Vec<serde_json::Value>,
    }
    let list: List = serde_json::from_str(list)?;
    if list.format != 1 {
        return Err(Error::Unsupported(
            "The list of language packs is in a newer form than this Crumpet Store reads.".to_string(),
        ));
    }
    Ok(list
        .packs
        .into_iter()
        .filter_map(|pack| serde_json::from_value::<Offered>(pack).ok())
        .filter(described_properly)
        .collect())
}

/// Fetch one pack into the folder packs are kept in, and say so only when every file
/// of it is there and is what the list says: each is checked as it came (its size
/// and SHA-256) and as it unpacks (the same two), and the pack takes its place
/// whole or not at all. A pack that was there before is replaced.
pub fn fetch_pack(
    http: &dyn crumpet_fetch::http::Http,
    packs: &Path,
    pack: &Offered,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    use sha2::Digest;
    use std::io::{Read, Write};
    // (Asked again here, of whatever is handed in: this is what becomes paths.)
    if !described_properly(pack) {
        return Err(Error::Unsupported("There is no such language pack.".to_string()));
    }
    // What an earlier fetch left half done, of this pack or another (the program
    // was closed while it ran): nothing can use it, and nothing else shows it.
    tidy(packs);
    let wrong = |name: &str| {
        Error::Unsupported(format!("{name} did not arrive as the list of language packs says it should be."))
    };
    let into = pack_folder(packs, &pack.from, &pack.to);
    let coming = into.with_extension("coming");
    let _ = std::fs::remove_dir_all(&coming);
    std::fs::create_dir_all(&coming)?;
    let whole = pack.to_fetch().max(1);
    let mut before = 0u64;
    let done = (|| -> Result<()> {
        for file in &pack.files {
            let packed = coming.join(format!(".{}.zst", file.name));
            let sum = http.download(&file.url, &packed, &mut |so_far, _| progress(before + so_far, Some(whole)))?;
            if sum != file.sha256 || std::fs::metadata(&packed)?.len() != file.size {
                return Err(wrong(&file.name));
            }
            // Unpacked no further than the list says it goes: a file that unpacks to
            // more is not the file, and is not written out to find that out.
            let mut unpacking = ruzstd::decoding::StreamingDecoder::new(std::fs::File::open(&packed)?)
                .map_err(|_| wrong(&file.name))?
                .take(file.unpacked_size + 1);
            let dest = coming.join(&file.name);
            let mut out = std::fs::File::create(&dest)?;
            let mut hasher = sha2::Sha256::new();
            let mut piece = vec![0u8; 1024 * 1024];
            let mut written = 0u64;
            loop {
                let read = unpacking.read(&mut piece).map_err(|_| wrong(&file.name))?;
                if read == 0 {
                    break;
                }
                written += read as u64;
                hasher.update(&piece[..read]);
                out.write_all(&piece[..read])?;
            }
            if written != file.unpacked_size || crumpet_fetch::http::hex(&hasher.finalize()) != file.unpacked_sha256 {
                return Err(wrong(&file.name));
            }
            std::fs::remove_file(&packed)?;
            before += file.size;
        }
        // And together they are a pack.
        files_in(&coming)
            .map(|_| ())
            .ok_or_else(|| Error::Unsupported("The language pack that arrived is not whole.".to_string()))
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_dir_all(&coming);
        return Err(e);
    }
    let old = into.with_extension("replaced");
    let _ = std::fs::remove_dir_all(&old);
    let was_there = std::fs::symlink_metadata(&into).is_ok();
    if was_there {
        std::fs::rename(&into, &old)?;
    }
    if let Err(e) = std::fs::rename(&coming, &into) {
        if was_there {
            let _ = std::fs::rename(&old, &into);
        }
        let _ = std::fs::remove_dir_all(&coming);
        return Err(e.into());
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Remove what a fetch that never finished left in the packs' folder: folders named
/// `….coming` and `….replaced`. Not to be called while a fetch is running.
pub fn tidy(packs: &Path) {
    let Ok(entries) = std::fs::read_dir(packs) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".coming") || name.ends_with(".replaced") {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The packs on the device: each as the two languages it goes between, and how much
/// room it takes.
pub fn packs_here(packs: &Path) -> Vec<(String, String, u64)> {
    let Ok(entries) = std::fs::read_dir(packs) else { return Vec::new() };
    let mut found: Vec<(String, String, u64)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            // ("en-zh-Hans" is English to "zh-Hans": English is always one side.)
            let (from, to) = match name.strip_prefix("en-") {
                Some(to) => ("en", to),
                None => (name.strip_suffix("-en")?, "en"),
            };
            way(from, to).filter(|way| way.len() == 1)?;
            let files = files_in(&entry.path())?;
            let room = [Some(&files.model), Some(&files.words_from), Some(&files.words_to), files.short_list.as_ref()]
                .into_iter()
                .flatten()
                .collect::<std::collections::HashSet<_>>()
                .into_iter()
                .filter_map(|file| std::fs::metadata(file).ok())
                .map(|about| about.len())
                .sum();
            Some((from.to_string(), to.to_string(), room))
        })
        .collect();
    found.sort();
    found
}

/// Take a pack off the device. True when it was there.
pub fn remove_pack(packs: &Path, from: &str, to: &str) -> bool {
    way(from, to).is_some_and(|way| way.len() == 1) && std::fs::remove_dir_all(pack_folder(packs, from, to)).is_ok()
}

type Engine = std::sync::Arc<fxtranslate::engine::Engine>;

/// Translates with the packs in one folder.
///
/// A pack that has been used stays read in, since reading one takes most of a
/// second: but only the packs of the last translation, one or two. Each is some 50
/// to 100 MB in memory, and someone reading reviews in five languages should not
/// be holding five.
///
/// **Translating takes a second or more: never call it where the screen is drawn.**
/// Several may run at once; the list of packs is only held while one is looked up.
pub struct Translator {
    packs: PathBuf,
    read: Mutex<HashMap<(String, String), Engine>>,
}

impl Translator {
    pub fn new(packs: impl Into<PathBuf>) -> Translator {
        Translator { packs: packs.into(), read: Mutex::new(HashMap::new()) }
    }

    /// Where its packs are.
    pub fn packs(&self) -> &Path {
        &self.packs
    }

    /// The packs read in. (Whatever happened to someone else who held the list, the
    /// list itself is whole: nothing is done to it but putting in and taking out.)
    fn read(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Engine>> {
        self.read.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Let go of every pack read in: after one was removed, or to give the memory back.
    pub fn forget(&self) {
        self.read().clear();
    }

    /// One pack, read in now if it was not. The engine that reads a pack trusts the
    /// file more than a file fetched from somewhere should be trusted, and stops
    /// the whole thread where it finds one it cannot follow: that is caught here,
    /// and said as an error.
    fn pack(&self, from: &str, to: &str, keeping: &[(String, String)]) -> Result<Engine> {
        let key = (from.to_string(), to.to_string());
        if let Some(engine) = self.read().get(&key) {
            return Ok(engine.clone());
        }
        let files = files_in(&pack_folder(&self.packs, from, to)).ok_or_else(|| {
            Error::Unsupported(format!("The language pack from {from} to {to} is not on this device."))
        })?;
        let unreadable =
            |why: String| Error::Parse(format!("The language pack from {from} to {to} could not be read: {why}"));
        let loaded = std::panic::catch_unwind(|| -> std::result::Result<fxtranslate::engine::Engine, String> {
            let engine = fxtranslate::engine::Engine::load(&files.model, &files.words_from, &files.words_to)?;
            Ok(match &files.short_list {
                Some(list) => engine.with_shortlist_bytes(&std::fs::read(list).map_err(|e| e.to_string())?),
                None => engine,
            })
        });
        let engine = match loaded {
            Ok(Ok(engine)) => std::sync::Arc::new(engine),
            Ok(Err(why)) => return Err(unreadable(why)),
            Err(_) => return Err(unreadable("its files are not what a pack's are".to_string())), // (not shown)
        };
        let mut read = self.read();
        read.retain(|pair, _| keeping.contains(pair));
        read.insert(key, engine.clone());
        Ok(engine)
    }

    /// `text` in another language. An error names what is missing; nothing is fetched.
    pub fn translate(&self, text: &str, from: &str, to: &str) -> Result<String> {
        let way =
            way(from, to).ok_or_else(|| Error::Unsupported("There is nothing to translate between.".to_string()))?;
        let too_long = || Error::Unsupported("That is too long to translate here.".to_string());
        let started = std::time::Instant::now();
        let mut text = text.to_string();
        for (from, to) in &way {
            // (Asked of what the first pack made, too: a translation can come out
            // longer than what went in.)
            if text.chars().count() > MOST_LETTERS {
                return Err(too_long());
            }
            let engine = self.pack(from, to, &way)?;
            // Line by line: a review's paragraphs stay paragraphs. And each line
            // sentence by sentence, with what lay between them kept.
            let segmenter = fxtranslate::segment::IcuSegmenter::new();
            let mut lines = Vec::new();
            for line in text.split('\n') {
                if line.trim().is_empty() {
                    lines.push(String::new());
                    continue;
                }
                use fxtranslate::segment::Segmenter;
                let sentences = segmenter.sentences(line);
                let mut said = Vec::new();
                for sentence in &sentences {
                    let mut whole = String::new();
                    for piece in pieces_of(sentence.of(line)) {
                        if started.elapsed() > LONGEST {
                            return Err(too_long());
                        }
                        let engine = engine.clone();
                        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.translate(piece)));
                        match done {
                            Ok(translated) => whole.push_str(&translated),
                            // The pack led the engine somewhere it could not go on
                            // from: the pack is let go of, so that it is read
                            // afresh, or not used again.
                            Err(_) => {
                                self.read().remove(&(from.clone(), to.clone()));
                                return Err(Error::Parse(format!(
                                    "The language pack from {from} to {to} could not be read: {}",
                                    "it stopped while translating" // (not shown)
                                )));
                            }
                        }
                    }
                    said.push(whole);
                }
                lines.push(fxtranslate::segment::reassemble(line, &sentences, &said));
            }
            text = lines.join("\n");
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One translator is shared by whoever asks, from any thread.
    #[test]
    fn a_translator_can_be_shared() {
        fn shared<T: Send + Sync>() {}
        shared::<Translator>();
    }

    #[test]
    fn a_translation_goes_through_english_unless_english_is_one_side() {
        let said = |from: &str, to: &str| -> Vec<String> {
            way(from, to).unwrap_or_default().into_iter().map(|(from, to)| format!("{from}-{to}")).collect()
        };
        assert_eq!(said("en", "de"), ["en-de"]);
        assert_eq!(said("ja", "en"), ["ja-en"]);
        assert_eq!(said("de", "ja"), ["de-en", "en-ja"]);
        assert_eq!(said("en", "zh-Hans"), ["en-zh-Hans"]);
        for (from, to) in [("de", "de"), ("", "en"), ("en", "../x"), ("EN", "de"), ("en", "d"), ("en", "zh-Hans/..")] {
            assert!(way(from, to).is_none(), "{from} to {to}");
        }
    }

    #[test]
    fn a_wall_of_letters_is_translated_in_pieces() {
        assert_eq!(pieces_of("A short one."), ["A short one."]);
        assert!(pieces_of("").is_empty());
        let wall = "word ".repeat(200);
        let pieces = pieces_of(&wall);
        assert!(pieces.len() >= 4 && pieces.iter().all(|piece| piece.chars().count() <= LONGEST_PIECE));
        assert_eq!(pieces.concat(), wall, "nothing is lost or added");
        assert!(pieces.iter().all(|piece| piece.ends_with(' ')), "cut at spaces");
        // No space anywhere, and letters of several bytes: cut all the same, between letters.
        let signs = "字".repeat(700);
        let pieces = pieces_of(&signs);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces.concat(), signs);
    }

    #[test]
    fn a_pack_is_its_files_and_what_is_missing_is_named() {
        let packs = std::env::temp_dir().join(format!("bilby-packs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&packs);
        let put = |pair: &str, names: &[&str]| {
            let folder = packs.join(pair);
            std::fs::create_dir_all(&folder).unwrap();
            for name in names {
                std::fs::write(folder.join(name), b"x").unwrap();
            }
        };
        // One vocabulary for both sides; one for each (as Japanese has); one half only.
        put("de-en", &["model.deen.intgemm.alphas.bin", "vocab.deen.spm", "lex.50.50.deen.s2t.bin"]);
        put("en-ja", &["model.enja.intgemm.alphas.bin", "srcvocab.enja.spm", "trgvocab.enja.spm"]);
        put("en-ko", &["model.enko.intgemm.alphas.bin", "srcvocab.enko.spm"]);
        put("en-fr", &["vocab.enfr.spm"]);
        let files = files_in(&packs.join("de-en")).unwrap();
        assert_eq!(files.words_from, files.words_to);
        let files = files_in(&packs.join("en-ja")).unwrap();
        assert!(files.words_from != files.words_to);
        assert!(files_in(&packs.join("en-ko")).is_none() && files_in(&packs.join("en-fr")).is_none());
        assert!(files_in(&packs.join("en-xx")).is_none());
        assert_eq!(files.short_list, None);
        assert!(files_in(&packs.join("de-en")).unwrap().short_list.is_some());
        assert_eq!(missing(&packs, "de", "ja"), Some(vec![]));
        assert_eq!(missing(&packs, "de", "ko"), Some(vec![("en".to_string(), "ko".to_string())]));
        assert_eq!(missing(&packs, "fr", "ja"), Some(vec![("fr".to_string(), "en".to_string())]));
        // No such translation at all is not "nothing missing".
        assert_eq!(missing(&packs, "de", "de"), None);
        assert_eq!(missing(&packs, "de", "../x"), None);
        // Two files that could be the vocabulary (one half written beside the whole
        // one would be named otherwise; a second whole one is not told apart), an
        // empty file, and a link to a file elsewhere: none of them a pack.
        put("en-es", &["model.enes.intgemm.alphas.bin", "vocab.enes.spm", "vocab.enes.v2.spm"]);
        assert!(files_in(&packs.join("en-es")).is_none());
        put("en-it", &["model.enit.intgemm.alphas.bin", "vocab.enit.spm", "vocab.enit.spm.part"]);
        assert!(files_in(&packs.join("en-it")).is_some(), "a file with another ending is not looked at");
        std::fs::write(packs.join("en-it").join("vocab.enit.spm"), b"").unwrap();
        assert!(files_in(&packs.join("en-it")).is_none());
        #[cfg(unix)]
        {
            put("en-pt", &["model.enpt.intgemm.alphas.bin"]);
            std::os::unix::fs::symlink(
                packs.join("de-en").join("vocab.deen.spm"),
                packs.join("en-pt").join("vocab.enpt.spm"),
            )
            .unwrap();
            assert!(files_in(&packs.join("en-pt")).is_none());
        }
        // Asked to translate without a pack, it says which is missing and reads nothing.
        let translator = Translator::new(&packs);
        let said = translator.translate("Bonjour", "fr", "ja").unwrap_err().to_string();
        assert!(said.contains("from fr to en"), "{said}");
        // Files that are not a model are said to be unreadable, not taken for one.
        // (However the engine takes it: by saying so, or by stopping, which is caught.)
        // And the translator is as usable afterwards as before.
        for _ in 0..2 {
            let said = translator.translate("Hallo", "de", "en").unwrap_err().to_string();
            assert!(said.contains("could not be read"), "{said}");
        }
        translator.forget();
        assert!(translator.translate(&"a".repeat(MOST_LETTERS + 1), "de", "en").is_err());
        assert!(translator.translate("Hallo", "de", "de").is_err());
        let _ = std::fs::remove_dir_all(&packs);
    }

    /// A stand-in for the packs' repository: a list, and the files it names.
    struct Packs {
        list: String,
        files: std::collections::HashMap<String, Vec<u8>>,
    }

    impl crumpet_fetch::http::Http for Packs {
        fn get(&self, url: &str) -> Result<String> {
            match url == PACKS_LIST {
                true => Ok(self.list.clone()),
                false => Err(Error::NotFound(url.to_string())),
            }
        }
        fn download(
            &self,
            url: &str,
            dest: &Path,
            progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            use sha2::Digest;
            let bytes = self.files.get(url).ok_or_else(|| Error::NotFound(url.to_string()))?;
            std::fs::write(dest, bytes)?;
            if !progress(bytes.len() as u64, Some(bytes.len() as u64)) {
                return Err(Error::Cancelled);
            }
            Ok(crumpet_fetch::http::hex(&sha2::Sha256::digest(bytes)))
        }
    }

    /// A pack as the list would describe it, made of these files, and the stand-in
    /// that serves it.
    fn a_pack(from: &str, to: &str, contents: &[(&str, &[u8])]) -> (Packs, String) {
        use sha2::Digest;
        let sum = |bytes: &[u8]| crumpet_fetch::http::hex(&sha2::Sha256::digest(bytes));
        let mut files = std::collections::HashMap::new();
        let mut described = Vec::new();
        for (name, plain) in contents {
            let packed = ruzstd::encoding::compress_to_vec(*plain, ruzstd::encoding::CompressionLevel::Fastest);
            let url = format!("{PACKS_FROM}packs-1/{from}-{to}.{name}.zst");
            described.push(serde_json::json!({
                "name": name, "url": url, "size": packed.len(), "sha256": sum(&packed),
                "unpacked_size": plain.len(), "unpacked_sha256": sum(plain),
            }));
            files.insert(url, packed);
        }
        let list = serde_json::json!({ "format": 1, "packs": [{ "from": from, "to": to, "files": described }] });
        (Packs { list: list.to_string(), files }, list.to_string())
    }

    #[test]
    fn a_pack_is_fetched_checked_twice_and_put_in_place_whole() {
        let packs = std::env::temp_dir().join(format!("bilby-fetch-packs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&packs);
        let contents: [(&str, &[u8]); 3] = [
            ("model.deen.intgemm.alphas.bin", b"the model"),
            ("vocab.deen.spm", b"its words"),
            ("lex.50.50.deen.s2t.bin", b"a list"),
        ];
        let (http, list) = a_pack("de", "en", &contents);
        use crumpet_fetch::http::Http;
        let found = offered(&http.get(PACKS_LIST).unwrap()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].from.as_str(), found[0].to.as_str(), found[0].files.len()), ("de", "en", 3));
        assert!(found[0].to_fetch() > 0);
        assert_eq!(missing(&packs, "de", "en"), Some(vec![("de".to_string(), "en".to_string())]));
        // What a fetch that never finished left behind, of another pack: gone with
        // the next fetch.
        std::fs::create_dir_all(packs.join("fr-en.coming")).unwrap();
        std::fs::create_dir_all(packs.join("en-ja.replaced")).unwrap();
        let mut last = (0, None);
        fetch_pack(&http, &packs, &found[0], &mut |so_far, of| {
            last = (so_far, of);
            true
        })
        .unwrap();
        assert_eq!(last.1, Some(found[0].to_fetch()), "progress is of the whole pack");
        assert!(!packs.join("fr-en.coming").exists() && !packs.join("en-ja.replaced").exists());
        // A pack handed in with a file named as no pack's file is: refused before
        // anything is fetched or written.
        let mut odd = found[0].clone();
        odd.files[0].name = "../model.deen.bin".to_string();
        assert!(fetch_pack(&http, &packs, &odd, &mut |_, _| true).is_err());
        assert_eq!(std::fs::read(packs.join("de-en").join("model.deen.intgemm.alphas.bin")).unwrap(), b"the model");
        assert_eq!(missing(&packs, "de", "en"), Some(vec![]));
        // Nothing but the pack's own files is left: no packed copies, no folder half made.
        let mut names: Vec<String> = std::fs::read_dir(packs.join("de-en"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["lex.50.50.deen.s2t.bin", "model.deen.intgemm.alphas.bin", "vocab.deen.spm"]);
        assert!(!packs.join("de-en.coming").exists());
        assert_eq!(
            packs_here(&packs).iter().map(|(from, to, _)| format!("{from}-{to}")).collect::<Vec<_>>(),
            ["de-en"]
        );
        assert_eq!(packs_here(&packs)[0].2, 9 + 9 + 6);

        // A file that is not what the list says, as it came or as it unpacks: nothing
        // is put in place, and the pack that was there stays.
        let other = |change: &dyn Fn(&mut serde_json::Value)| -> Offered {
            let mut value: serde_json::Value = serde_json::from_str(&list).unwrap();
            change(&mut value["packs"][0]["files"][0]);
            serde_json::from_value(value["packs"][0].clone()).unwrap()
        };
        for wrong in [
            other(&|file| file["sha256"] = "0".repeat(64).into()),
            other(&|file| file["unpacked_sha256"] = "0".repeat(64).into()),
            other(&|file| file["unpacked_size"] = 3.into()),
            other(&|file| file["size"] = 3.into()),
        ] {
            let said = fetch_pack(&http, &packs, &wrong, &mut |_, _| true).unwrap_err().to_string();
            assert!(said.contains("did not arrive as the list"), "{said}");
            assert!(!packs.join("de-en.coming").exists());
            assert_eq!(std::fs::read(packs.join("de-en").join("vocab.deen.spm")).unwrap(), b"its words");
        }
        // Stopped by the person: the same.
        assert!(matches!(fetch_pack(&http, &packs, &found[0], &mut |_, _| false), Err(Error::Cancelled)));
        assert!(!packs.join("de-en.coming").exists() && packs.join("de-en").is_dir());
        // Taken off the device again.
        assert!(remove_pack(&packs, "de", "en") && !remove_pack(&packs, "de", "en"));
        assert!(packs_here(&packs).is_empty());
        assert!(!remove_pack(&packs, "..", "en"));
        let _ = std::fs::remove_dir_all(&packs);
    }

    #[test]
    fn only_a_pack_the_list_describes_properly_is_offered() {
        let (_, list) = a_pack("de", "en", &[("model.deen.bin", b"m"), ("vocab.deen.spm", b"v")]);
        let with = |change: &dyn Fn(&mut serde_json::Value)| -> usize {
            let mut value: serde_json::Value = serde_json::from_str(&list).unwrap();
            change(&mut value);
            offered(&value.to_string()).map(|packs| packs.len()).unwrap_or(99)
        };
        assert_eq!(with(&|_| {}), 1);
        // Fetched from anywhere but the packs' own repository; a name that is a path;
        // a language that is none, or not to or from English; a checksum that is not
        // one; no vocabulary, or two; a size no pack has.
        let file = |value: &mut serde_json::Value, n: usize| value["packs"][0]["files"][n].take();
        assert_eq!(with(&|v| v["packs"][0]["files"][0]["url"] = "https://example.org/model.deen.bin.zst".into()), 0);
        assert_eq!(with(&|v| v["packs"][0]["files"][0]["url"] = format!("{PACKS_FROM}../../x/y").into()), 0);
        assert_eq!(with(&|v| v["packs"][0]["files"][0]["name"] = "model.../../x.bin".into()), 0);
        assert_eq!(with(&|v| v["packs"][0]["from"] = "../de".into()), 0);
        assert_eq!(with(&|v| v["packs"][0]["to"] = "fr".into()), 0);
        assert_eq!(with(&|v| v["packs"][0]["files"][1]["sha256"] = "xyz".into()), 0);
        assert_eq!(with(&|v| v["packs"][0]["files"][1]["unpacked_size"] = (LARGEST_WORDS + 1).into()), 0);
        assert_eq!(
            with(&|v| {
                let model = file(v, 0);
                v["packs"][0]["files"] = serde_json::json!([model]);
            }),
            0
        );
        assert_eq!(
            with(&|v| {
                let mut second = v["packs"][0]["files"][1].clone();
                second["name"] = "vocab.other.spm".into();
                v["packs"][0]["files"].as_array_mut().unwrap().push(second);
            }),
            0
        );
        // A list in a form this does not read is said to be, not read as empty.
        assert_eq!(with(&|v| v["format"] = 2.into()), 99);
        assert!(offered("not a list").is_err());
        // One pack described wrongly does not cost the others.
        assert_eq!(
            with(&|v| {
                let mut bad = v["packs"][0].clone();
                bad["from"] = "xx/..".into();
                v["packs"].as_array_mut().unwrap().push(bad);
            }),
            1
        );
        assert_eq!(as_packs_name("zh"), "zh-Hans");
        assert_eq!(as_packs_name("de"), "de");
    }

    /// With real packs, and built as Crumpet Store is released (unoptimised, the engine is a
    /// hundred times slower and this takes longer than anyone waits):
    /// `CRUMPET_PACKS=<folder> cargo test --release -p crumpet-store translate -- --ignored`.
    #[test]
    #[ignore = "needs real language packs, which are not part of the repository"]
    fn a_review_is_translated_with_real_packs() {
        let Some(packs) = std::env::var_os("CRUMPET_PACKS") else { panic!("CRUMPET_PACKS is not set") };
        let translator = Translator::new(PathBuf::from(packs));
        let german = "Noch besser als Portal, länger und lustiger.\n\nHat ziemlich Spaß gemacht, aber war zu kurz.";
        let english = translator.translate(german, "de", "en").unwrap();
        assert!(english.to_lowercase().contains("portal") && english.contains("\n\n"), "{english}");
        assert!(english.to_lowercase().contains("fun") || english.to_lowercase().contains("short"), "{english}");
        // By way of English, with both packs.
        let japanese = translator.translate(german, "de", "ja").unwrap();
        assert!(japanese.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)), "{japanese}");
        // Text of the kind nobody writes and somebody might: it comes back, or is
        // refused, and the translator goes on working either way.
        for odd in ["", "   ", "🙂🙂🙂", "\u{0}\u{7}x", &"字".repeat(400), &"a".repeat(2900), "…!?。。。"] {
            let _ = translator.translate(odd, "de", "en");
        }
        assert!(translator.translate("Guten Morgen.", "de", "en").unwrap().to_lowercase().contains("morning"));
    }
}
