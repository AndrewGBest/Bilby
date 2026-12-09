//! Just enough version understanding to answer "is this release newer than what I have?"
//!
//! Release tags are free text (`v1.2.3`, `1.2`, `2024.05.1`, `release-3.4`, `0.19.2-1`,
//! `v2.0.0-beta.1`). The numeric components are compared left to right; a pre-release
//! sorts before the plain version, and pre-releases of one version by their label
//! (alpha < beta < pre < rc), then their counters. When nothing numeric can be found the
//! answer is "don't know", and callers fall back to "different means newer".
//!
//! A system's own packages follow their package manager's rules instead, which differ
//! in the details (`~`, `+`, epochs): [`compare_deb`] as dpkg orders them, [`compare_rpm`]
//! as rpm does.

use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Parsed {
    /// "2:1.0": a packager's way of saying a version outranks every one without it.
    epoch: u64,
    numbers: Vec<u64>,
    /// How far along a pre-release is: `None` for a release; dev, nightly and snapshot
    /// builds first, then alpha, beta, pre (or preview) and rc.
    pre: Option<u8>,
    /// Numbers after the core version: `rc.2` -> `[2]`, an Arch `-3` package release -> `[3]`.
    suffix: Vec<u64>,
}

/// The words, digits and other marks a version is made of: "rc1" is "rc" then "1".
fn pieces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let kind = |c: char| {
        if c.is_ascii_digit() {
            0
        } else if c.is_alphabetic() {
            1
        } else {
            2
        }
    };
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (n, &(at, c)) in chars.iter().enumerate() {
        let next = chars.get(n + 1).map(|&(_, c)| kind(c));
        if next != Some(kind(c)) || kind(c) == 2 {
            out.push(&text[start..at + c.len_utf8()]);
            start = at + c.len_utf8();
        }
    }
    out
}

/// The rank of a pre-release word, matched as a whole word: "src" and "devuan" are no
/// pre-releases, though they hold "rc" and "dev".
fn pre_rank(word: &str) -> Option<u8> {
    match word.to_ascii_lowercase().as_str() {
        "dev" | "nightly" | "snapshot" => Some(0),
        "alpha" => Some(1),
        "beta" => Some(2),
        "pre" | "preview" => Some(3),
        "rc" => Some(4),
        _ => None,
    }
}

/// Is this tag a test build (a beta, a release candidate, a nightly)? Its words are
/// matched whole, so "1.2.3-source" is not. A source that marks test builds itself
/// says so too; this is for the tag alone.
pub fn is_prerelease(tag: &str) -> bool {
    pieces(tag).iter().any(|word| pre_rank(word).is_some())
}

fn parse(version: &str) -> Option<Parsed> {
    // An epoch, as packages have them: "1:2.0-1".
    let (epoch, version) = match version.split_once(':') {
        Some((epoch, rest)) if !epoch.is_empty() && epoch.chars().all(|c| c.is_ascii_digit()) => {
            (epoch.parse().ok()?, rest)
        }
        _ => (0, version),
    };
    // Skip any leading label ("v", "release-", "app-").
    let start = version.find(|c: char| c.is_ascii_digit())?;
    let rest = &version[start..];
    // The core version ends at the first character that is neither a digit nor a dot.
    let core_end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    let numbers: Vec<u64> =
        rest[..core_end].split('.').filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    let after = &rest[core_end..];
    // A tilde sorts before the release it is attached to (Debian's "1.0~rc1").
    let words = pieces(after);
    let mut pre = words.iter().filter_map(|word| pre_rank(word)).max();
    if pre.is_none() && after.starts_with('~') {
        pre = Some(0);
    }
    // Absurdly long digit runs (hashes) are not counters; they do not parse, and are left out.
    let suffix = words.iter().filter_map(|word| word.parse::<u64>().ok()).collect();
    (!numbers.is_empty()).then_some(Parsed { epoch, numbers, pre, suffix })
}

/// `Some(Ordering)` when both versions could be understood.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (pa, pb) = (parse(a)?, parse(b)?);
    if pa.epoch != pb.epoch {
        return Some(pa.epoch.cmp(&pb.epoch));
    }
    let len = pa.numbers.len().max(pb.numbers.len());
    for i in 0..len {
        let (x, y) = (pa.numbers.get(i).copied().unwrap_or(0), pb.numbers.get(i).copied().unwrap_or(0));
        match x.cmp(&y) {
            Ordering::Equal => continue,
            other => return Some(other),
        }
    }
    // Same numbers: 1.0-beta < 1.0, and alpha < beta < pre < rc. Between two of a kind,
    // the counters in the suffix decide: rc.1 < rc.2, and an Arch package release -1 < -2.
    let counters = || {
        let len = pa.suffix.len().max(pb.suffix.len());
        (0..len)
            .map(|i| pa.suffix.get(i).copied().unwrap_or(0).cmp(&pb.suffix.get(i).copied().unwrap_or(0)))
            .find(|o| *o != Ordering::Equal)
            .unwrap_or(Ordering::Equal)
    };
    Some(match (pa.pre, pb.pre) {
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(x), Some(y)) if x != y => x.cmp(&y),
        _ => counters(),
    })
}

/// Is `candidate` an update over `installed`? Unknown formats count as an update when
/// the strings differ, because the source lists newest first.
pub fn is_newer(candidate: &str, installed: &str) -> bool {
    match compare(candidate, installed) {
        Some(ordering) => ordering == Ordering::Greater,
        None => candidate.trim() != installed.trim(),
    }
}

/// Is going from `installed` to `offered` a new major version: its first number larger
/// (2.8 to 3.0), as a project marks a release with much in it? Not for a version that
/// is a date (2025.12 to 2026.1), whose first number grows every year whatever is new;
/// nor for a test build, which is not offered as the update.
pub fn is_major_step(installed: &str, offered: &str) -> bool {
    let (Some(from), Some(to)) = (parse(installed), parse(offered)) else { return false };
    let (Some(&a), Some(&b)) = (from.numbers.first(), to.numbers.first()) else { return false };
    from.epoch == to.epoch && to.pre.is_none() && b > a && b < 1000
}

/// Is `offered` newer than `installed` for an app from this source? A system's own
/// packages are ordered by its package manager's rules (dpkg's, rpm's); the rest as
/// release tags are. Decided here, once, so that the update check and the app's page
/// never disagree about whether something is an update or a step back.
pub fn offers_newer(source: crate::model::SourceKind, offered: &str, installed: &str) -> bool {
    use crate::model::SourceKind;
    match source {
        SourceKind::Apt => compare_deb(offered, installed) == Ordering::Greater,
        SourceKind::Dnf | SourceKind::Zypper => compare_rpm(offered, installed) == Ordering::Greater,
        _ => is_newer(offered, installed),
    }
}

/// Two Debian package versions (`[epoch:]upstream[-revision]`) as dpkg orders them: the
/// epoch, then the upstream part, then the revision, each by dpkg's own rule.
pub fn compare_deb(a: &str, b: &str) -> Ordering {
    let split = |v: &str| -> (u64, String, String) {
        let (epoch, rest) = match v.split_once(':') {
            Some((e, rest)) if e.chars().all(|c| c.is_ascii_digit()) && !e.is_empty() => (e.parse().unwrap_or(0), rest),
            _ => (0, v),
        };
        match rest.rsplit_once('-') {
            Some((upstream, revision)) => (epoch, upstream.to_string(), revision.to_string()),
            None => (epoch, rest.to_string(), String::new()),
        }
    };
    let (ea, ua, ra) = split(a.trim());
    let (eb, ub, rb) = split(b.trim());
    ea.cmp(&eb).then_with(|| dpkg_part(&ua, &ub)).then_with(|| dpkg_part(&ra, &rb))
}

/// dpkg's comparison of one part: runs of non-digits by a character order in which
/// `~` comes before everything, even the end, and letters before other marks; then
/// runs of digits by value.
fn dpkg_part(a: &str, b: &str) -> Ordering {
    let order = |c: Option<char>| -> i64 {
        match c {
            None => 0,
            Some('~') => -1,
            Some(c) if c.is_ascii_digit() => 0,
            Some(c) if c.is_ascii_alphabetic() => c as i64,
            Some(c) => c as i64 + 256,
        }
    };
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        while (i < a.len() && !a[i].is_ascii_digit()) || (j < b.len() && !b[j].is_ascii_digit()) {
            let (x, y) = (order(a.get(i).copied()), order(b.get(j).copied()));
            if x != y {
                return x.cmp(&y);
            }
            i += 1;
            j += 1;
        }
        while a.get(i) == Some(&'0') {
            i += 1;
        }
        while b.get(j) == Some(&'0') {
            j += 1;
        }
        let mut first = Ordering::Equal;
        while i < a.len() && j < b.len() && a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            if first == Ordering::Equal {
                first = a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
        if i < a.len() && a[i].is_ascii_digit() {
            return Ordering::Greater;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            return Ordering::Less;
        }
        if first != Ordering::Equal {
            return first;
        }
    }
    Ordering::Equal
}

/// Two rpm package versions (`[epoch:]version[-release]`) as rpm orders them: the
/// epoch, then the version, then the release, each by rpm's own rule.
pub fn compare_rpm(a: &str, b: &str) -> Ordering {
    let split = |v: &str| -> (u64, String, String) {
        let (epoch, rest) = match v.split_once(':') {
            Some((e, rest)) if e.chars().all(|c| c.is_ascii_digit()) && !e.is_empty() => (e.parse().unwrap_or(0), rest),
            _ => (0, v),
        };
        match rest.rsplit_once('-') {
            Some((version, release)) => (epoch, version.to_string(), release.to_string()),
            None => (epoch, rest.to_string(), String::new()),
        }
    };
    let (ea, va, ra) = split(a.trim());
    let (eb, vb, rb) = split(b.trim());
    ea.cmp(&eb).then_with(|| rpmvercmp(&va, &vb)).then_with(|| {
        // A version without a release says nothing about it: equal on that score.
        if ra.is_empty() || rb.is_empty() {
            Ordering::Equal
        } else {
            rpmvercmp(&ra, &rb)
        }
    })
}

/// rpm's comparison of one part: runs of digits or of letters in turn, digits by value
/// and newer than letters, `~` older than anything and `^` older than anything but
/// the end; and whichever has something left at the end is the newer.
fn rpmvercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    let separator = |c: char| !c.is_ascii_alphanumeric() && c != '~' && c != '^';
    loop {
        while i < a.len() && separator(a[i]) {
            i += 1;
        }
        while j < b.len() && separator(b[j]) {
            j += 1;
        }
        // A tilde sorts before everything, the end included.
        match (a.get(i) == Some(&'~'), b.get(j) == Some(&'~')) {
            (true, true) => {
                i += 1;
                j += 1;
                continue;
            }
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        // A caret sorts after the end, and before anything else.
        match (a.get(i) == Some(&'^'), b.get(j) == Some(&'^')) {
            (true, true) => {
                i += 1;
                j += 1;
                continue;
            }
            (true, false) => return if j >= b.len() { Ordering::Greater } else { Ordering::Less },
            (false, true) => return if i >= a.len() { Ordering::Less } else { Ordering::Greater },
            _ => {}
        }
        if i >= a.len() || j >= b.len() {
            break;
        }
        let numeric = a[i].is_ascii_digit();
        let run = |s: &[char], mut k: usize| {
            let start = k;
            while k < s.len() && (if numeric { s[k].is_ascii_digit() } else { s[k].is_ascii_alphabetic() }) {
                k += 1;
            }
            (s[start..k].iter().collect::<String>(), k)
        };
        let (x, ni) = run(&a, i);
        let (y, nj) = run(&b, j);
        i = ni;
        j = nj;
        // Of a run of digits and one of letters, the digits are newer.
        if y.is_empty() {
            return if numeric { Ordering::Greater } else { Ordering::Less };
        }
        let order = if numeric {
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            x.cmp(&y)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    match (i >= a.len(), j >= b.len()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        _ => Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_major_step_is_a_larger_first_number_and_not_a_date() {
        assert!(is_major_step("v2.8.1", "v3.0.0"));
        assert!(is_major_step("1.20", "2"));
        assert!(!is_major_step("v1.20.0", "v1.21.0"), "a smaller step");
        assert!(!is_major_step("3.0", "2.9"), "a step back");
        assert!(!is_major_step("2025.12", "2026.1"), "a date");
        assert!(!is_major_step("2.9", "3.0-beta.1"), "a test build");
        assert!(!is_major_step("", "3.0"));
    }

    #[test]
    fn ordering() {
        let newer = [
            ("v1.2.4", "v1.2.3"),
            ("1.10.0", "1.9.9"),
            ("v2", "1.99.99"),
            ("1.2.1", "1.2"),
            ("2024.05.1", "2023.12.9"),
            ("release-3.4", "release-3.3"),
            ("v2.0.0", "v2.0.0-beta.1"),
            ("v2.0.0-rc.1", "v1.9.0"),
            ("0.19.2-1", "0.19.1-3"),
            ("21.1", "21.0"),
            ("v2.0.0-rc.2", "v2.0.0-rc.1"),
            ("1.0-beta.10", "1.0-beta.9"),
            ("0.19.2-2", "0.19.2-1"),
            ("2.0.4-10", "2.0.4-9"),
            ("1.2.3", "1.2.3-rc.5"),
        ];
        for (a, b) in newer {
            assert!(is_newer(a, b), "{a} should be newer than {b}");
            assert!(!is_newer(b, a), "{b} should not be newer than {a}");
        }
    }

    #[test]
    fn pre_releases_are_ranked_by_their_label_matched_as_a_whole_word() {
        let newer = [
            ("2.0.0-rc.1", "2.0.0-beta.3"),
            ("1.0.0-rc", "1.0.0-beta"),
            ("1.0-beta", "1.0-alpha.2"),
            ("1.0-pre", "1.0-beta.9"),
            ("1.0-alpha", "1.0-nightly"),
            ("1.0rc1", "1.0beta2"),
            // Not pre-releases at all: "source" and "src" only hold "rc".
            ("1.2.3-source", "1.2.2"),
            ("1:2.0-1", "2.1-1"),
        ];
        for (a, b) in newer {
            assert!(is_newer(a, b), "{a} should be newer than {b}");
            assert!(!is_newer(b, a), "{b} should not be newer than {a}");
        }
        assert_eq!(compare("1.2.3-source", "1.2.3"), Some(Ordering::Equal));
        assert_eq!(compare("1.2.3.src", "1.2.3"), Some(Ordering::Equal));
        assert!(is_prerelease("v2.0.0-rc.1") && is_prerelease("1.0RC1") && is_prerelease("3.0-preview"));
        assert!(!is_prerelease("1.2.3-source") && !is_prerelease("1.0-1+devuan1") && !is_prerelease("v2.0.0"));
    }

    #[test]
    fn debian_packages_are_ordered_as_dpkg_orders_them() {
        use Ordering::*;
        let cases = [
            ("1.0+dfsg-1", "1.0-1", Greater),
            ("1.0-1+devuan1", "1.0-1", Greater),
            ("1.0~rc1-1", "1.0-1", Less),
            ("1.0~precise1", "1.0", Less),
            ("1:2.0-1", "2.1-1", Greater),
            ("2.0-1", "1:2.1-1", Less),
            ("1.10-1", "1.9-1", Greater),
            ("1.0a-1", "1.0-1", Greater),
            ("1.0-1ubuntu1", "1.0-1", Greater),
            ("1.0-10", "1.0-9", Greater),
            ("1.0", "1.0", Equal),
            ("1.01-1", "1.1-1", Equal),
        ];
        for (a, b, want) in cases {
            assert_eq!(compare_deb(a, b), want, "{a} against {b}");
            assert_eq!(compare_deb(b, a), want.reverse(), "{b} against {a}");
        }
    }

    #[test]
    fn rpm_packages_are_ordered_as_rpm_orders_them() {
        use Ordering::*;
        let cases = [
            ("1:3.0.24-3.fc45", "3.0.24-3.fc45", Greater),
            ("1:3.0.24-3.fc45", "1:3.0.24-3.fc45", Equal),
            ("1.0~rc1-1", "1.0-1", Less),
            ("1.0^git1-1", "1.0-1", Greater),
            ("1.0^git1-1", "1.0.1-1", Less),
            ("1.10-1", "1.9-1", Greater),
            ("1.0a-1", "1.0-1", Greater),
            ("1.0-2.fc45", "1.0-1.fc45", Greater),
            ("2.0", "2.0-5", Equal),
            ("1.001", "1.1", Equal),
            ("1.0.1", "1.0a", Greater),
        ];
        for (a, b, want) in cases {
            assert_eq!(compare_rpm(a, b), want, "{a} against {b}");
            assert_eq!(compare_rpm(b, a), want.reverse(), "{b} against {a}");
        }
    }

    #[test]
    fn equal_versions_are_not_updates() {
        assert!(!is_newer("v1.2.3", "1.2.3"));
        assert!(!is_newer("1.2", "1.2.0"));
        assert!(!is_newer("0.19.2-1", "0.19.2-1"));
        assert!(!is_newer("v2.0.0-rc.1", "v2.0.0-rc.1"));
        assert!(!is_newer("nightly", "nightly"));
    }

    #[test]
    fn unparseable_versions_fall_back_to_inequality() {
        assert_eq!(compare("nightly", "1.0"), None);
        assert!(is_newer("build-b", "build-a") || compare("build-b", "build-a").is_none());
        assert!(is_newer("continuous", "stable"));
    }
}
