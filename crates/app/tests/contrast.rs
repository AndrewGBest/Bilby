//! The theme's colours can be read: every colour text is drawn in stands far enough
//! from every background it is drawn on, in the light theme and the dark one.
//!
//! Measured the way the Web Content Accessibility Guidelines do (relative
//! luminance, 4.5 to 1 for ordinary text). The colours are read from
//! `ui/theme.slint` itself, so changing one there is what this checks.

/// The light and the dark value of a colour of the theme, as `(r, g, b)`.
fn colour(theme: &str, name: &str) -> [(u8, u8, u8); 2] {
    let line = theme
        .lines()
        .find(|line| line.contains(&format!("<color> {name}:")))
        .unwrap_or_else(|| panic!("the theme has no colour called {name}"));
    let mut found = line.split('#').skip(1).map(|rest| {
        let hex = &rest[..6];
        let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
        (part(0), part(2), part(4))
    });
    let dark = found.next().unwrap();
    let light = found.next().unwrap();
    [light, dark]
}

fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let linear = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// One colour laid over another at so much of its strength, as a chip's tint is.
fn over(top: (u8, u8, u8), under: (u8, u8, u8), strength: f64) -> (u8, u8, u8) {
    let mix = |t: u8, u: u8| (t as f64 * strength + u as f64 * (1.0 - strength)).round() as u8;
    (mix(top.0, under.0), mix(top.1, under.1), mix(top.2, under.2))
}

#[test]
fn every_text_colour_can_be_read_on_every_background_in_both_themes() {
    let theme = include_str!("../ui/theme.slint");
    for (at, which) in ["light", "dark"].into_iter().enumerate() {
        let of = |name: &str| colour(theme, name)[at];
        for text in ["text", "text-dim", "accent", "ok", "warn", "bad"] {
            for background in ["bg", "surface", "surface-2"] {
                let ratio = contrast(of(text), of(background));
                assert!(ratio >= 4.5, "{which}: {text} on {background} is {ratio:.2} to 1");
            }
            // A chip is its own colour over the page, faintly: its words on that.
            for background in ["bg", "surface"] {
                let tint = over(of(text), of(background), 0.14);
                let ratio = contrast(of(text), tint);
                assert!(ratio >= 4.5, "{which}: a {text} chip on {background} is {ratio:.2} to 1");
            }
        }
        let button = contrast(of("on-accent"), of("accent"));
        assert!(button >= 4.5, "{which}: the main button's words are {button:.2} to 1");
        // What shows where the keyboard or the remote is stands out from the page.
        assert!(contrast(of("focus"), of("bg")) >= 3.0, "{which}: the focus ring");
        // The outline of a field, a chip or a switch can be found against whatever it
        // lies on (WCAG 1.4.11 asks 3 to 1 of what makes a control out).
        for background in ["bg", "surface", "surface-2"] {
            let ratio = contrast(of("edge"), of(background));
            assert!(ratio >= 3.0, "{which}: edge on {background} is {ratio:.2} to 1");
        }
    }
}

/// The source colours of one theme (or the banners'), in `source_hue`'s order.
fn source_colours(theme: &str, which: &str) -> Vec<(u8, u8, u8)> {
    let start = theme.find(&format!("<[color]> {which}:")).unwrap_or_else(|| panic!("no {which}"));
    let list = &theme[start..];
    let list = &list[..list.find(';').unwrap()];
    list.split('#')
        .skip(1)
        .map(|rest| {
            let part = |at: usize| u8::from_str_radix(&rest[at..at + 2], 16).unwrap();
            (part(0), part(2), part(4))
        })
        .collect()
}

/// How far apart two colours look: Oklab, with lightness counted at half, since a
/// dot the size of a letter is told by its hue far more than by how light it is.
fn apart(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let lab = |(r, g, b): (u8, u8, u8)| {
        let linear = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let (r, g, b) = (linear(r), linear(g), linear(b));
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        (
            0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        )
    };
    let (a, b) = (lab(a), lab(b));
    ((a.0 - b.0) * 0.5).hypot(a.1 - b.1).hypot(a.2 - b.2)
}

#[test]
fn each_source_has_a_colour_that_can_be_seen_and_told_apart() {
    let theme = include_str!("../ui/theme.slint");
    // (The list's two halves: the dark theme's after `?`, the light one's after `:`.)
    let start = theme.find("<[color]> source-hues:").unwrap();
    let both = &theme[start..start + theme[start..].find(';').unwrap()];
    let (dark_half, light_half) = both.split_once("\n        :").unwrap();
    let parse = |text: &str| source_colours(&format!("<[color]> x: {text};"), "x");
    let themes = [
        ("light", parse(light_half), colour(theme, "surface")[0], colour(theme, "bg")[0], colour(theme, "text")[0]),
        ("dark", parse(dark_half), colour(theme, "surface")[1], colour(theme, "bg")[1], colour(theme, "text")[1]),
    ];
    const NAMES: [&str; 23] = [
        "none",
        "GitHub",
        "Flathub",
        "Codeberg",
        "AUR",
        "pacman",
        "apt",
        "dnf",
        "zypper",
        "web apps",
        "GitLab",
        "Homebrew",
        "winget",
        "Snap Store",
        "F-Droid",
        "Steam",
        "Mac App Store",
        "Microsoft Store",
        "GOG",
        "Google Play",
        "own sources",
        "makers' websites",
        "torrents",
    ];
    for (which, hues, surface, bg, text) in &themes {
        assert_eq!(hues.len(), NAMES.len(), "{which}: one colour for each source");
        for (at, hue) in hues.iter().enumerate().skip(1) {
            // The dot is found against the card and the page (WCAG 1.4.11: 3 to 1).
            for (place, under) in [("card", surface), ("page", bg)] {
                let ratio = contrast(*hue, *under);
                assert!(ratio >= 3.0, "{which}: {}'s dot on the {place} is {ratio:.2} to 1", NAMES[at]);
                // Its name is read over the chip, which is the colour faintly.
                let ratio = contrast(*text, over(*hue, *under, 0.2));
                assert!(ratio >= 4.5, "{which}: {}'s chip is {ratio:.2} to 1", NAMES[at]);
            }
        }
    }
    // White words over a banner of a source's colour, darkened as a banner darkens it
    // (Slint divides the brightness by 1 + the amount).
    for (at, hue) in source_colours(theme, "source-banners").into_iter().enumerate().skip(1) {
        let (r, g, b) = hue;
        let shade = |c: u8| (c as f64 / 1.55).round() as u8;
        let ratio = contrast((255, 255, 255), (shade(r), shade(g), shade(b)));
        assert!(ratio >= 4.5, "white on {}'s banner is {ratio:.2} to 1", NAMES[at]);
    }
    // The sources one device can have together stay apart. The system's own package
    // manager is one of pacman (with the AUR), apt, dnf or zypper; winget's programs
    // run on Linux too, under Wine; F-Droid and Google Play are only on Android.
    let linux: &[usize] = &[1, 2, 3, 9, 10, 11, 12, 13, 15, 18, 20, 21, 22];
    let devices: [(&str, Vec<usize>); 7] = [
        ("Arch Linux", [linux, &[4, 5]].concat()),
        ("Debian or Ubuntu", [linux, &[6]].concat()),
        ("Fedora", [linux, &[7]].concat()),
        ("openSUSE", [linux, &[8]].concat()),
        ("Windows", vec![1, 3, 9, 10, 12, 15, 17, 18, 20, 21, 22]),
        ("a Mac", vec![1, 3, 9, 10, 11, 15, 16, 18, 20, 21, 22]),
        ("Android", vec![1, 3, 9, 10, 14, 19, 20, 22]),
    ];
    for (which, hues, ..) in &themes {
        for (device, sources) in &devices {
            for (n, &a) in sources.iter().enumerate() {
                for &b in &sources[n + 1..] {
                    let gap = apart(hues[a], hues[b]);
                    assert!(
                        gap >= 0.075,
                        "{which}, on {device}: {} and {} are only {gap:.3} apart",
                        NAMES[a],
                        NAMES[b]
                    );
                }
            }
        }
    }
}
