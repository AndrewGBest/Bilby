//! Was this update of Bilby built by Bilby's own release workflow?
//!
//! Every release file carries a build attestation: a statement, signed through
//! Sigstore with a certificate that names the workflow that ran, that this file (by
//! its SHA-256) came out of it, written to Sigstore's public transparency log. An
//! update is installed only where such a statement holds for its checksum: then
//! whoever could swap the file on GitHub, or upload one by hand with a stolen key,
//! still could not make Bilby take it. The download itself is checked against the
//! same checksum as it arrives.
//!
//! [Run for real against the attestations of v0.2.1. Built for Linux only, where
//! Bilby updates itself.]

use crate::error::{Error, Result};
use crate::http::Http;
use sigstore_verify::trust_root::{TrustedRoot, SIGSTORE_PRODUCTION_TRUSTED_ROOT};
use sigstore_verify::types::{Artifact, Bundle, Sha256Hash};
use sigstore_verify::{verify, VerificationPolicy};

/// Who may have built it: this workflow, in Bilby's own repository, run from `main`
/// or from a version's tag (`refs/heads/main`, `refs/tags/v0.3.0`): where the
/// repository was, and where it went when Bilby became Crumpet Store (OnCrumpet/store,
/// then named Crumpet-Store), so that Bilby takes Crumpet Store as its next version
/// (see `moved`).
const WORKFLOWS: [&str; 3] = [
    "https://github.com/AndrewGBest/Bilby/.github/workflows/release.yml@refs/",
    "https://github.com/OnCrumpet/store/.github/workflows/release.yml@refs/",
    "https://github.com/OnCrumpet/Crumpet-Store/.github/workflows/release.yml@refs/",
]; // (not shown)

/// The service that vouches for which workflow ran: GitHub Actions' own.
const ISSUER: &str = "https://token.actions.githubusercontent.com"; // (not shown)

/// Is `identity` (the signing certificate's) Bilby's release workflow?
fn ours(identity: &str) -> bool {
    WORKFLOWS.iter().filter_map(|workflow| identity.strip_prefix(workflow)).any(|reference| {
        reference == "heads/main" || reference.strip_prefix("tags/v").is_some_and(|version| !version.is_empty())
    })
}

/// Check that the file with this SHA-256 was built by Bilby's release workflow, from
/// what GitHub keeps for the repository `owner/repo`. `Ok` only where a statement
/// for it verifies in full and names that workflow.
pub fn check(http: &dyn Http, repository: &str, sha256: Option<&str>) -> Result<()> {
    let refused = |why: &str| {
        Error::Unsupported(format!(
            "This update of Bilby was not installed: it could not be shown to come from Bilby's own release process. {why}"
        ))
    };
    let hex = sha256.ok_or_else(|| refused("GitHub gave no checksum for it."))?;
    let digest = Sha256Hash::from_hex(hex).map_err(|_| refused("Its checksum could not be read."))?;
    let answer = http
        .get(&format!("{}/repos/{repository}/attestations/sha256:{hex}", crate::http::GITHUB_API))
        .map_err(|e| match e {
            Error::NotFound(_) => refused("GitHub has no build record for it."),
            other => other,
        })?;
    let answer: serde_json::Value =
        serde_json::from_str(&answer).map_err(|_| refused("GitHub's answer could not be read."))?;
    let root = TrustedRoot::from_json(SIGSTORE_PRODUCTION_TRUSTED_ROOT)
        .map_err(|_| refused("Sigstore's keys could not be read."))?;
    let policy = VerificationPolicy::any_identity().require_issuer(ISSUER);
    let bundles = answer["attestations"].as_array().map(Vec::as_slice).unwrap_or_default();
    let holds = bundles.iter().filter_map(|one| Bundle::from_json(&one["bundle"].to_string()).ok()).any(|bundle| {
        verify(Artifact::from_digest(digest), &bundle, &policy, &root).is_ok_and(|verified| {
            verified.tlog_verified()
                && verified.certificate_verified()
                && verified.identity().is_some_and(|identity| ours(identity.as_str()))
        })
    });
    match holds {
        true => Ok(()),
        false => Err(refused("None of its build records holds.")),
    }
}

#[cfg(test)]
mod tests;
