//! Licence agreements Crumpet Store accepts for the person, and the record of what they
//! accepted.
//!
//! Some installs accept a licence on the person's behalf: winget is told to accept a
//! package's agreements, a Windows installer run through Proton runs without its
//! windows (its licence page among them), and a run recipe's winetricks pieces
//! (Microsoft's runtimes and fonts) are put in without theirs. None of that is done
//! unseen: each agreement is named here with where to read it, the person is asked
//! before the first install that accepts it, and every one they accepted stays
//! listed in Settings, to be read again at any time.

use crate::model::AppSummary;
use serde::{Deserialize, Serialize};

/// One licence or agreement: what it is called, where to read it, and the key it is
/// remembered by once accepted.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Agreement {
    pub key: String,
    pub name: String,
    pub url: String,
}

/// One the person accepted, and when (`2026-12-02`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Accepted {
    #[serde(flatten)]
    pub agreement: Agreement,
    pub on: String,
}

/// How an install accepts the app's own licence for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// winget installs it, told to accept the package's agreements.
    Winget,
    /// Its Windows installer runs quietly through Proton: a licence page it has is
    /// passed over.
    QuietInstaller,
}

/// What installing `app` this way accepts of its own: the agreements its listing
/// names, else its licence where the listing links it, else, since its installer
/// may show one, the licence of the app as its maker publishes it.
pub fn of_app(app: &AppSummary, how: How) -> Vec<Agreement> {
    if !app.agreements.is_empty() {
        return app.agreements.clone();
    }
    let key = format!("app:{}", app.id);
    let name = match how {
        How::Winget => format!("{}'s licence, which winget accepts for you", app.name),
        How::QuietInstaller => format!("{}'s licence, which its installer would show", app.name),
    };
    let url = [app.homepage.as_str()].into_iter().find(|u| u.starts_with("https://")).unwrap_or_default().to_string();
    vec![Agreement { key, name, url }]
}

/// The licence of a piece winetricks puts in, by the families its pieces come in.
pub fn of_winetricks(piece: &str) -> Agreement {
    const FONTS: &[&str] = &[
        "corefonts",
        "andale",
        "arial",
        "comicsans",
        "courier",
        "georgia",
        "impact",
        "times",
        "trebuchet",
        "verdana",
        "webdings",
    ];
    let (name, url) = if piece.starts_with("vcrun20") || piece == "vcrun6" {
        let recent = piece.strip_prefix("vcrun").and_then(|y| y.parse::<u32>().ok()).is_some_and(|y| y >= 2015);
        (
            format!("Microsoft Visual C++ Redistributable licence ({})", piece),
            if recent {
                "https://visualstudio.microsoft.com/license-terms/vs2022-cruntime/"
            } else {
                "https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist"
            },
        )
    } else if piece == "webview2" {
        (
            format!("Microsoft Edge WebView2 Runtime licence ({})", piece),
            "https://developer.microsoft.com/microsoft-edge/api/eula/webview2",
        )
    } else if FONTS.contains(&piece) {
        (format!("Microsoft's core fonts licence ({})", piece), "https://corefonts.sourceforge.net/eula.htm")
    } else if ["d3dx", "d3dcompiler", "xact", "xinput", "xaudio", "directx", "dinput"]
        .iter()
        .any(|p| piece.starts_with(p))
    {
        (
            format!("Microsoft DirectX End-User Runtime licence ({})", piece),
            "https://www.microsoft.com/en-us/download/details.aspx?id=8109",
        )
    } else if piece.starts_with("dotnet") {
        (format!(".NET Framework licence ({})", piece), "https://dotnet.microsoft.com/en-us/dotnet_library_license.htm")
    } else {
        // A part of Windows taken from one of Microsoft's own packages (riched20,
        // msls31): winetricks says which package, and its licence is that one's.
        (
            format!("The licence of the Microsoft package winetricks takes {} from", piece),
            "https://github.com/Winetricks/winetricks",
        )
    };
    Agreement { key: format!("winetricks:{piece}"), name, url: url.to_string() }
}

/// Those of `wanted` that are not among `accepted` yet.
pub fn not_yet<'a>(wanted: &'a [Agreement], accepted: &[Accepted]) -> Vec<&'a Agreement> {
    wanted.iter().filter(|a| !accepted.iter().any(|done| done.agreement.key == a.key)).collect()
}

#[cfg(test)]
mod tests;
