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
