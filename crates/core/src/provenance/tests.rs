use super::*;

/// What GitHub answered for v0.2.1's AppImage, kept as it was (its bundles are
/// signed, and expire nowhere: the log entry records when they were made).
const ANSWER: &str = include_str!("v0.2.1-appimage.json");
const APPIMAGE: &str = "76fb04cf4efcae6402969bdc92a034968f6a97f30493b3de57fa41ffeef0fde7";

struct Answers(&'static str);
impl Http for Answers {
    fn get(&self, url: &str) -> Result<String> {
        match url.ends_with(&format!("sha256:{APPIMAGE}")) {
            true => Ok(self.0.to_string()),
            false => Err(Error::NotFound(url.to_string())),
        }
    }
    fn download(&self, url: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

#[test]
fn an_update_is_taken_only_when_bilbys_release_workflow_built_it() {
    let github = Answers(ANSWER);
    check(&github, "AndrewGBest/Bilby", Some(APPIMAGE)).unwrap();
    // Another file, no checksum, or no record: not taken.
    let other = "0".repeat(64);
    assert!(check(&github, "AndrewGBest/Bilby", Some(&other)).is_err());
    assert!(check(&github, "AndrewGBest/Bilby", None).is_err());
    // A record changed by a single character no longer holds.
    let tampered: &'static str = Box::leak(ANSWER.replace("\"payload\":\"", "\"payload\":\"e").into_boxed_str());
    assert!(check(&Answers(tampered), "AndrewGBest/Bilby", Some(APPIMAGE)).is_err());
}

#[test]
fn only_bilbys_own_workflow_counts() {
    assert!(ours("https://github.com/AndrewGBest/Bilby/.github/workflows/release.yml@refs/heads/main"));
    assert!(ours("https://github.com/AndrewGBest/Bilby/.github/workflows/release.yml@refs/tags/v0.3.0"));
    assert!(!ours("https://github.com/AndrewGBest/Bilby/.github/workflows/release.yml@refs/heads/other"));
    assert!(!ours("https://github.com/AndrewGBest/Bilby/.github/workflows/ci.yml@refs/heads/main"));
    assert!(!ours("https://github.com/someone/Bilby/.github/workflows/release.yml@refs/heads/main"));
    assert!(!ours("https://github.com/AndrewGBest/Bilby/.github/workflows/release.yml@refs/tags/v"));
    // Where the repository went: Crumpet Store's releases are Bilby's next version.
    assert!(ours("https://github.com/OnCrumpet/store/.github/workflows/release.yml@refs/tags/v0.6.0"));
    assert!(ours("https://github.com/OnCrumpet/Crumpet-Store/.github/workflows/release.yml@refs/tags/v0.6.0"));
    assert!(!ours("https://github.com/OnCrumpet/Crumpet-Store/.github/workflows/ci.yml@refs/tags/v0.6.0"));
    assert!(!ours("https://github.com/OnCrumpet/Crumpet-Fetch/.github/workflows/release.yml@refs/tags/v0.6.0"));
    assert!(!ours("https://github.com/OnCrumpet/store/.github/workflows/ci.yml@refs/tags/v0.6.0"));
    assert!(!ours("https://github.com/OnCrumpet/fetch/.github/workflows/release.yml@refs/tags/v0.6.0"));
}
