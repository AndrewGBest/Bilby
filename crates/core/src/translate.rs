//! Translating a short text on the device, with nothing sent anywhere.
//!
//! What people write about an app is often not in the language of whoever is reading
//! it. The translating is done here, on the device, by the open models Firefox's own
//! translator uses (Mozilla's, under the MPL-2.0), run by the `fxtranslate` crate in
//! its plain mode: no part of a review leaves the device to be translated.
//!
//! A model translates one way between English and one other language, and is a
//! "language pack": a folder of three or four files, some 35 to 50 MB,
//!
//! ```text
//! <packs>/<from>-<to>/model.<…>.bin       the model
//! <packs>/<from>-<to>/vocab.<…>.spm       its words (or srcvocab.… and trgvocab.…)
//! <packs>/<from>-<to>/lex.<…>.bin         a short list that speeds it up, where it has one
//! ```
//!
//! German to Japanese is two packs, German to English and English to Japanese, one
//! after the other. This module only reads packs that are there: fetching one is
//! another's work, and none is fetched unless the person asks.
//!
//! [Tried for real on Arch on 2026-12-05 with Mozilla's packs for German, Japanese and
//! Arabic: a review of a few sentences is translated in about a second, readably.
//! That it builds for Windows, macOS and Android was checked; that it runs there
//! was not.]

use crate::error::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The language every pack has on one side.
const HUB: &str = "en"; // (not shown)

/// The most that is translated at once. A review is a few hundred letters; this is
/// several times the longest Bilby shows. It is a bound on work, not on reading: the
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
    let (base, script) = code.split_once('-').unwrap_or((code, "Latn"));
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

    /// With real packs, and built as Bilby is released (unoptimised, the engine is a
    /// hundred times slower and this takes longer than anyone waits):
    /// `BILBY_PACKS=<folder> cargo test --release -p bilby-core translate -- --ignored`.
    #[test]
    #[ignore = "needs real language packs, which are not part of the repository"]
    fn a_review_is_translated_with_real_packs() {
        let Some(packs) = std::env::var_os("BILBY_PACKS") else { panic!("BILBY_PACKS is not set") };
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
