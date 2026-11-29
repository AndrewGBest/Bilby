//! A search that found nothing because of a slip of the fingers.
//!
//! No source forgives a misspelt name the same way, and several forgive none. So
//! when a search comes back empty, the words typed are set against the names the
//! store already knows without asking anyone (the apps it lists itself, the apps
//! of a kind it keeps together, its categories), and the nearest one, if it is
//! near enough, is searched for instead. The person is told which word was used.

/// Letters and digits only, lower-cased.
fn squash(text: &str) -> Vec<char> {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How many slips lie between two words: a letter wrong, missing or extra, or two
/// neighbours swapped, each counting as one.
pub fn slips(a: &[char], b: &[char]) -> usize {
    let (n, m) = (a.len(), b.len());
    let mut rows = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1).min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[n][m]
}

/// The known name nearest to what was typed, when it is near enough to be what
/// was meant: one slip in a word of four to six letters, two in a longer one. A
/// shorter word is never guessed at, and neither is one that is a known name.
pub fn nearest<'a>(query: &str, known: impl Iterator<Item = &'a str>) -> Option<String> {
    let typed = squash(query);
    let allowed = match typed.len() {
        0..=3 => return None,
        4..=6 => 1,
        _ => 2,
    };
    let mut best: Option<(usize, &str)> = None;
    for name in known {
        let name_letters = squash(name);
        if name_letters.len().abs_diff(typed.len()) > allowed {
            continue;
        }
        let away = slips(&typed, &name_letters);
        if away == 0 {
            return None;
        }
        if away <= allowed && best.is_none_or(|(least, _)| away < least) {
            best = Some((away, name));
        }
    }
    best.map(|(_, name)| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slip_of_the_fingers_is_set_right_and_a_different_word_is_not() {
        let known = ["Firefox", "Thunderbird", "VLC", "Kestrel", "Krita"];
        let meant = |typed: &str| nearest(typed, known.iter().copied());
        assert_eq!(meant("fierfox").as_deref(), Some("Firefox"));
        assert_eq!(meant("thunderbrid").as_deref(), Some("Thunderbird"));
        assert_eq!(meant("kestral").as_deref(), Some("Kestrel"));
        assert_eq!(meant("krta").as_deref(), Some("Krita"));
        // Spelt right, too short to guess at, or simply another word.
        assert_eq!(meant("firefox"), None);
        assert_eq!(meant("vcl"), None);
        assert_eq!(meant("blender"), None);
    }
}
