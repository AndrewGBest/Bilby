//! How long each Steam game was played, as Steam itself has it.
//!
//! The Steam app writes down, for the account signed in to it on this computer, how
//! many minutes each game has run and when it was last started. It is in a file of
//! Steam's own (`userdata/<account>/config/localconfig.vdf`), read here as it is:
//! nothing is asked of Steam over the network, and no sign-in is needed. What it
//! holds is what this computer's Steam knew when it last wrote the file.
//!
//! \[Not run against a real Steam: there is none on the machine this was written on.
//! The file's place and the names in it (`Software/Valve/Steam/apps/<id>`, with
//! `Playtime` in minutes and `LastPlayed` in seconds since 1970) are as Playnite's
//! and SamRewritten's code read them, which also take the names in either case.\]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What Steam says of one game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Played {
    /// How long it has run, in seconds.
    pub seconds: u64,
    /// When it was last started, in seconds since the Unix epoch; 0 when never.
    pub last: u64,
}

/// The largest file read: Steam's is a few megabytes at most.
const MOST_BYTES: u64 = 64 * 1024 * 1024;

/// What a `localconfig.vdf` says of each game, by Steam's number for it. The file
/// is words in quotes and blocks in braces; only the block of games is looked at,
/// and anything that is not as expected is passed over.
pub fn read(text: &str) -> HashMap<u32, Played> {
    // The names of the blocks that lead to the games, in either case.
    const WAY: [&str; 4] = ["software", "valve", "steam", "apps"]; // (not shown)
    let mut found: HashMap<u32, Played> = HashMap::new();
    // The blocks we are inside of, by name (lower case).
    let mut inside: Vec<String> = Vec::new();
    // A word waiting to learn whether a value or a block follows it.
    let mut name: Option<String> = None;
    let mut words = Words { rest: text };
    while let Some(word) = words.next() {
        match word {
            Word::Open => inside.push(name.take().unwrap_or_default().to_lowercase()),
            Word::Close => {
                inside.pop();
                name = None;
            }
            Word::Said(said) => match name.take() {
                None => name = Some(said),
                Some(key) => {
                    // A value. Only a game's own, directly inside its block.
                    let Some((game, way)) = inside.split_last() else { continue };
                    // The games' block sits in the file's one outer block, and
                    // nowhere deeper: a block of the same names inside another is
                    // not it.
                    if way.len() != WAY.len() + 1 || way[1..] != WAY {
                        continue;
                    }
                    let (Ok(game), Ok(number)) = (game.parse::<u32>(), said.parse::<i64>()) else { continue };
                    // Steam has been seen to write a time below nothing: taken as none.
                    let number = number.max(0) as u64;
                    let entry = found.entry(game).or_default();
                    match key.to_lowercase().as_str() {
                        "playtime" => entry.seconds = number.saturating_mul(60),
                        "lastplayed" => entry.last = number,
                        _ => {}
                    }
                }
            },
        }
    }
    found.retain(|_, played| played.seconds > 0 || played.last > 0);
    found
}

enum Word {
    Open,
    Close,
    Said(String),
}

/// The words of such a file, one after another: `{`, `}`, and what stands in quotes
/// (with `\"` and `\\` inside them read as the sign itself). Lines after `//` and
/// anything else outside quotes are passed over.
struct Words<'a> {
    rest: &'a str,
}

impl Words<'_> {
    fn next(&mut self) -> Option<Word> {
        loop {
            let mut letters = self.rest.char_indices();
            let (_, first) = letters.next()?;
            match first {
                '{' | '}' => {
                    self.rest = &self.rest[1..];
                    return Some(if first == '{' { Word::Open } else { Word::Close });
                }
                '"' => {
                    let mut said = String::new();
                    let mut escaped = false;
                    for (at, letter) in letters {
                        match (escaped, letter) {
                            (true, _) => {
                                said.push(letter);
                                escaped = false;
                            }
                            (false, '\\') => escaped = true,
                            (false, '"') => {
                                self.rest = &self.rest[at + 1..];
                                return Some(Word::Said(said));
                            }
                            (false, _) => said.push(letter),
                        }
                    }
                    // A quote that is never closed: the file ends here.
                    self.rest = "";
                    return None;
                }
                '/' if self.rest.starts_with("//") => {
                    self.rest = self.rest.split_once('\n').map_or("", |(_, after)| after);
                }
                _ => self.rest = &self.rest[first.len_utf8()..],
            }
        }
    }
}

/// What a sign-in to Steam learnt of how long each game was played (see
/// `steam_account::Account::played`), kept in a file of the store's own on this
/// device: the store keeps no key to ask Steam again, so this is as of the sign-in.
pub fn keep(file: &Path, played: &[(u32, u64, u64)]) -> crate::error::Result<()> {
    // For the person alone to read, as the settings are: what someone plays and
    // when is theirs.
    crate::state::write_private(file, serde_json::to_string(played).unwrap_or_default().as_bytes())
}

/// What [`keep`] wrote, by game. Nothing where there is no such file, or it is not ours.
pub fn kept(file: &Path) -> HashMap<u32, Played> {
    let played: Vec<(u32, u64, u64)> =
        std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    played
        .into_iter()
        .take(crate::steam_account::MOST_PLAYED)
        // More than a lifetime of minutes is not a time.
        .map(|(game, minutes, last)| (game, Played { seconds: minutes.min(60_000_000).saturating_mul(60), last }))
        .filter(|(_, played)| played.seconds > 0 || played.last > 0)
        .collect()
}

/// The longer time and the later day of two sayings about the same games.
pub fn longer(mut one: HashMap<u32, Played>, other: HashMap<u32, Played>) -> HashMap<u32, Played> {
    for (game, played) in other {
        let entry = one.entry(game).or_default();
        entry.seconds = entry.seconds.max(played.seconds);
        entry.last = entry.last.max(played.last);
    }
    one
}

/// The folder Steam keeps an account's own files in, from the account's long
/// number (the one in its profile's address): the folder is named by its lower half.
pub fn folder_of(steamid: &str) -> Option<String> {
    let long: u64 = steamid.parse().ok()?;
    (long > 0xFFFF_FFFF).then(|| (long & 0xFFFF_FFFF).to_string())
}

/// What Steam on this computer says of each game, looked for under each of Steam's
/// folders (`roots`, each the one that holds `userdata`). With the account known,
/// only that account's file is read; otherwise the one written most recently, which
/// is the account that last used Steam here.
pub fn of(roots: &[PathBuf], steamid: Option<&str>) -> HashMap<u32, Played> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for root in roots {
        let accounts = root.join("userdata"); // (not shown)
        let wanted = steamid.and_then(folder_of);
        let Ok(entries) = std::fs::read_dir(&accounts) else { continue };
        for entry in entries.flatten() {
            let named = entry.file_name().to_string_lossy().to_string();
            if !named.bytes().all(|b| b.is_ascii_digit()) || wanted.as_ref().is_some_and(|wanted| *wanted != named) {
                continue;
            }
            let file = entry.path().join("config").join("localconfig.vdf"); // (not shown)
            if let Ok(written) = std::fs::metadata(&file).and_then(|meta| meta.modified()) {
                files.push((written, file));
            }
        }
    }
    files.sort();
    files.last().map(|(_, file)| read_file(file)).unwrap_or_default()
}

fn read_file(file: &Path) -> HashMap<u32, Played> {
    use std::io::Read;
    // A file and nothing else: something that only looks like one (a pipe) could
    // be waited on forever.
    if !std::fs::metadata(file).is_ok_and(|meta| meta.is_file()) {
        return HashMap::new();
    }
    let mut bytes = Vec::new();
    let Ok(opened) = std::fs::File::open(file) else { return HashMap::new() };
    match opened.take(MOST_BYTES).read_to_end(&mut bytes) {
        // A name written in letters that are not as they should be (a game's own
        // launch options, say) does not cost the rest of the file.
        Ok(_) => read(&String::from_utf8_lossy(&bytes)),
        Err(_) => HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
"UserLocalConfigStore"
{
	"friends"
	{
		"440" { "Playtime" "999" }
	}
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				// Steam's own note
				"apps"
				{
					"440"
					{
						"LastPlayed"		"1700000000"
						"Playtime"		"125"
						"cloud" { "last_sync_state" "synchronized" "Playtime" "7" }
					}
					"620"
					{
						"lastplayed"		"1600000000"
						"playtime"		"-5"
						"LaunchOptions"		"-novid \"quoted\" {not a block}"
					}
					"730" { "Playtime" "0" "LastPlayed" "0" }
					"1234_5" { "Playtime" "30" }
					"notagame" { "Playtime" "30" }
				}
				"Playtime" "55"
			}
		}
	}
	"apps" { "10" { "Playtime" "44" } }
	"Deeper" { "Software" { "Valve" { "Steam" { "apps" { "20" { "Playtime" "44" } } } } } }
}
"#;

    #[test]
    fn steams_own_file_says_how_long_each_game_was_played() {
        let found = read(FILE);
        // Minutes become seconds. Only a game's own values count, not a block inside
        // it, another block of the same name elsewhere, or a line beside the games.
        assert_eq!(found.get(&440), Some(&Played { seconds: 125 * 60, last: 1_700_000_000 }));
        // Names in small letters, a time below nothing, and words that hold braces
        // and quotes without being either.
        assert_eq!(found.get(&620), Some(&Played { seconds: 0, last: 1_600_000_000 }));
        // Never played, a mod of a game, something that is no game, a block elsewhere.
        assert_eq!(found.len(), 2, "{found:?}");
        // Anything else is passed over without harm.
        for odd in ["", "{", "}}}}", "\"never closed", "\"a\" \"b\" \"c\"", "{{{{\"440\"{\"Playtime\"\"1\"}}}}}"] {
            assert!(read(odd).is_empty(), "{odd}");
        }
        // Blocks named in capitals, as some copies of Steam write them.
        let capitals = FILE.replace("\"Software\"\n", "\"software\"\n").replace("\"apps\"\n", "\"Apps\"\n");
        assert_eq!(read(&capitals).get(&440).map(|played| played.seconds), Some(125 * 60));
    }

    #[test]
    fn what_a_sign_in_learnt_is_kept_and_read_back() {
        let folder = std::env::temp_dir().join(format!("bilby-steam-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let file = folder.join("config").join("steam-played.json");
        assert!(kept(&file).is_empty());
        keep(&file, &[(440, 125, 1_700_000_000), (620, 0, 1_600_000_000), (730, 0, 0), (10, u64::MAX, 5)]).unwrap();
        let read = kept(&file);
        assert_eq!(read.get(&440), Some(&Played { seconds: 125 * 60, last: 1_700_000_000 }));
        assert_eq!(read.get(&620), Some(&Played { seconds: 0, last: 1_600_000_000 }));
        assert_eq!(read.get(&730), None, "never played");
        assert_eq!(read.get(&10).map(|played| played.seconds), Some(60_000_000 * 60), "not more than a lifetime");
        // Put together with what Steam's own files say: the longer, and the later.
        let here =
            HashMap::from([(440, Played { seconds: 60, last: 1_800_000_000 }), (4, Played { seconds: 9, last: 0 })]);
        let both = longer(read, here);
        assert_eq!(both.get(&440), Some(&Played { seconds: 125 * 60, last: 1_800_000_000 }));
        assert_eq!(both.get(&4).map(|played| played.seconds), Some(9));
        std::fs::write(&file, "not ours").unwrap();
        assert!(kept(&file).is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_account_signed_in_to_steam_here_is_the_one_read() {
        assert_eq!(folder_of("76561197960265729").as_deref(), Some("1"));
        assert_eq!(folder_of("76561198000000000").as_deref(), Some("39734272"));
        assert_eq!((folder_of("12"), folder_of("x"), folder_of("")), (None, None, None));

        let root = std::env::temp_dir().join(format!("bilby-steam-played-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |account: &str, minutes: u32| {
            let config = root.join("userdata").join(account).join("config");
            std::fs::create_dir_all(&config).unwrap();
            let apps = format!("\"440\" {{ \"Playtime\" \"{minutes}\" }}");
            let text = format!("\"U\" {{ \"Software\" {{ \"Valve\" {{ \"Steam\" {{ \"apps\" {{ {apps} }} }} }} }} }}");
            // With a letter in it that is not as it should be, as real files have.
            let mut bytes = text.into_bytes();
            bytes.extend_from_slice(b"\n// \xff\n");
            std::fs::write(config.join("localconfig.vdf"), bytes).unwrap();
        };
        // No Steam here at all, or a folder that is not an account's.
        assert!(of(std::slice::from_ref(&root), None).is_empty());
        write("1", 10);
        std::fs::create_dir_all(root.join("userdata").join("anonymous").join("config")).unwrap();
        assert_eq!(of(std::slice::from_ref(&root), None).get(&440).map(|played| played.seconds), Some(600));
        // Two accounts: the one known to be the person's; with none known, the one
        // whose file was written last.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write("39734272", 20);
        let minutes = |steamid: Option<&str>| {
            of(std::slice::from_ref(&root), steamid).get(&440).map(|played| played.seconds / 60)
        };
        assert_eq!(minutes(Some("76561197960265729")), Some(10));
        assert_eq!(minutes(Some("76561198000000000")), Some(20));
        assert_eq!(minutes(None), Some(20));
        assert_eq!(minutes(Some("76561198000000001")), None, "an account that never used Steam here");
        let _ = std::fs::remove_dir_all(&root);
    }
}
