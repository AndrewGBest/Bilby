//! Cisco's OpenH264, which decodes the pictures of a store's trailer.
//!
//! H.264 is under patents in some countries until about 2031. Cisco pays the licence
//! for its own build of OpenH264, but only for a copy each device fetches from Cisco
//! itself: one compiled into Crumpet Store, or handed on by Crumpet Store, is not covered. So Crumpet Store
//! carries none, and fetches Cisco's file for this system the first time a trailer
//! plays, keeps it, and loads it only when its SHA-256 is one Cisco published.
//! The person can switch this off in Settings; trailers then open in another player.
//!
//! [Fetched and checked for real on Linux x86-64. The other systems' files are named
//! as Cisco lists them, not tried.]

use crate::error::{Error, Result};
use crate::http::Http;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The version whose files are fetched. The openh264 crate knows its interface.
pub const VERSION: &str = "2.6.0";

/// Where Cisco publishes its files.
const FROM: &str = "https://ciscobinary.openh264.org/";

/// Cisco's file for this system, and the SHA-256 Cisco published for it once
/// unpacked (as listed in Cisco's release notes, and as the openh264 crate checks).
pub fn file_here() -> Option<(&'static str, &'static str)> {
    let arch = std::env::consts::ARCH;
    Some(match std::env::consts::OS {
        "linux" => match arch {
            "x86_64" => {
                ("libopenh264-2.6.0-linux64.8.so", "2f0cde7c6a6abcf5cae76942894ea42897fa677bce4ed6c91a24dd1b041d5f04")
            }
            "x86" => {
                ("libopenh264-2.6.0-linux32.8.so", "a46589ccc95df7565ff8b1722d3dead29c0809be28322dc763767e0aa35a6443")
            }
            "aarch64" => (
                "libopenh264-2.6.0-linux-arm64.8.so",
                "12e7b33623667cdab0e575170c147b1b36eadb77d0d2aa7ceb5afd3e58902140",
            ),
            "arm" => {
                ("libopenh264-2.6.0-linux-arm.8.so", "df91866de0e93773019e30a8f2bdee8b15de4abe2bf89a228ae9f064ff1e85bb")
            }
            _ => return None,
        },
        "macos" => match arch {
            "aarch64" => (
                "libopenh264-2.6.0-mac-arm64.dylib",
                "052e98bfcf7a9167d22f3bbb3f5988ef79065591f36af8b52924b22b13624551",
            ),
            "x86_64" => {
                ("libopenh264-2.6.0-mac-x64.dylib", "e3dc8bc01fe69363f61fd3c02fd27798537a585eadd38cd808f303d1ee505a19")
            }
            _ => return None,
        },
        "windows" => match arch {
            "x86_64" => {
                ("openh264-2.6.0-win64.dll", "2076cb5675ec6c1a4c70e7a2a322552f547b6eeed649d6dfcd9e02a543b24691")
            }
            "x86" => ("openh264-2.6.0-win32.dll", "b0098db6acbd290a1fe13997d61d461e7327e39b42bf868db41faf498b7621a2"),
            "aarch64" => {
                ("openh264-2.6.0-win-arm64.dll", "fb75103938f4f47d119b983e06334df41a803bc72fb5c46e3623f6fea5782732")
            }
            _ => return None,
        },
        _ => return None,
    })
}

/// Cisco's OpenH264 for this system, in `folder`: the one kept there when it is
/// still the file Cisco published, else fetched from Cisco now.
pub fn fetch(http: &dyn Http, folder: &Path) -> Result<PathBuf> {
    let (name, sha256) =
        file_here().ok_or_else(|| Error::Unsupported("Cisco publishes no OpenH264 for this system".to_string()))?;
    fetch_file(http, folder, name, sha256)
}

fn fetch_file(http: &dyn Http, folder: &Path, name: &str, sha256: &str) -> Result<PathBuf> {
    let kept = folder.join(name);
    let sum = |bytes: &[u8]| crate::http::hex(&Sha256::digest(bytes));
    if std::fs::read(&kept).is_ok_and(|bytes| sum(&bytes) == sha256) {
        return Ok(kept);
    }
    std::fs::create_dir_all(folder)?;
    let packed = folder.join(format!("{name}.bz2.part"));
    let fetched = http.download(&format!("{FROM}{name}.bz2"), &packed, &mut |_, _| true);
    let unpacked = fetched.and_then(|_| {
        let mut bytes = Vec::new();
        bzip2_rs::DecoderReader::new(std::fs::File::open(&packed)?)
            .read_to_end(&mut bytes)
            .map_err(|e| Error::Unsupported(format!("Cisco's OpenH264 could not be unpacked: {e}")))?;
        Ok(bytes)
    });
    let _ = std::fs::remove_file(&packed);
    let bytes = unpacked?;
    if sum(&bytes) != sha256 {
        return Err(Error::Unsupported(
            "The OpenH264 fetched is not the file Cisco published, and was not kept.".to_string(),
        ));
    }
    // Written beside it, then given its name: never a half-written library.
    let part = folder.join(format!("{name}.part"));
    std::fs::write(&part, &bytes)?;
    std::fs::rename(&part, &kept)?;
    Ok(kept)
}

#[cfg(test)]
mod tests;
