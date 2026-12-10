//! Telling Bilby's makers that two listings are one app, without leaving Bilby.
//!
//! Bilby puts listings of one app together where it can tell they are one (`merge`).
//! Where it cannot, the person looking at both can, and their word is worth having:
//! they press a button on one listing's page and pick the other. What they said is
//! filed as an issue on Bilby's own repository at GitHub, under their own GitHub
//! account, by Bilby. They are told it was sent, and never have to go to GitHub for
//! it; the one thing GitHub asks of them, once, is to allow Bilby to write in their
//! name (see `github_login::WRITES`).
//!
//! An issue is public and carries their GitHub name, and the page says so before
//! anything is sent. It holds the two listings and nothing about the device.
//!
//! [Filing has been run against a stand-in for GitHub only: a real issue would be a
//! real post under somebody's name, and none was made while writing this.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::AppId;
use serde::Deserialize;

/// Where reports go: the issues of Bilby's own repository.
pub const ISSUES: &str = "https://api.github.com/repos/AndrewGBest/Bilby/issues";
/// The label that tells these issues from the rest. (GitHub drops a label that
/// someone who cannot label issues asks for, and still files the issue.)
const LABEL: &str = "same-app"; // (not shown)

/// One listing, as the report names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub id: AppId,
    pub name: String,
    pub source: String,
}

/// Two listings a person says are one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Same {
    pub one: Listing,
    pub other: Listing,
}

/// What GitHub said of a report that was filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filed {
    pub number: u64,
    pub url: String,
}

/// Text from a listing, safe to put in an issue: one line, no marks that GitHub
/// reads as formatting, a mention or a link, and not long.
fn plain(text: &str) -> String {
    let kept: String = text.chars().filter(|c| !c.is_control() && !"`@#<>[]()|*_~\\!".contains(*c)).take(80).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Same {
    /// Why this pair cannot be reported, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        if self.one.id == self.other.id {
            return Some("That is this same listing.");
        }
        if crate::merge::known_same(&self.one.id, &self.other.id) {
            return Some("Bilby already knows these two are the same app.");
        }
        None
    }

    /// How the pair is remembered on this device, whichever way round it was said.
    pub fn key(&self) -> String {
        let mut ids = [self.one.id.to_string().to_lowercase(), self.other.id.to_string().to_lowercase()];
        ids.sort();
        ids.join(" = ")
    }

    pub fn title(&self) -> String {
        format!(
            "Same app: {} ({}) and {} ({})", // (not shown)
            plain(&self.one.name),
            plain(&self.one.source),
            plain(&self.other.name),
            plain(&self.other.source)
        )
    }

    pub fn body(&self) -> String {
        let line = |listing: &Listing| {
            format!("- `{}` — {} ({})", plain(&listing.id.to_string()), plain(&listing.name), plain(&listing.source))
        };
        format!(
            "Someone using Bilby says these two listings are the same app and should be shown as one:\n\n{}\n{}\n\n\
             Sent from Bilby {} with the \"These are the same app\" button on an app's page. \
             If they are right, the two ids belong together in `crates/core/data/related.json`.\n",
            line(&self.one),
            line(&self.other),
            env!("CARGO_PKG_VERSION")
        )
    }

    /// File the report under the person's own GitHub account.
    pub fn file(&self, http: &dyn Http, token: &str) -> Result<Filed> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            number: u64,
            #[serde(default)]
            html_url: String,
        }
        if let Some(problem) = self.problem() {
            return Err(Error::Unsupported(problem.to_string()));
        }
        let body = serde_json::json!({ "title": self.title(), "body": self.body(), "labels": [LABEL] }).to_string();
        let said = crate::moved::post(ISSUES, |to| http.post_signed(to, &format!("Bearer {}", token.trim()), &body))?;
        let answer: Answer = serde_json::from_str(&said)?;
        // Only an address at GitHub is ever shown or opened.
        if answer.number == 0 || !answer.html_url.starts_with("https://github.com/") {
            return Err(Error::Parse("GitHub's answer was not in the expected form".to_string()));
        }
        Ok(Filed { number: answer.number, url: answer.html_url })
    }
}

/// Where what people say of run recipes is kept: each recipe has an issue of its own
/// in the recipes' repository, and a person's word is a comment on it.
pub const RECIPE_ISSUES: &str = "https://api.github.com/repos/AndrewGBest/bilby-run-recipes/issues";

/// A person's word on whether a run recipe got its program working for them. It is
/// filed under their GitHub name, where anyone can read it, and says the kind of
/// system and the Proton they ran it with: what the next person needs to know, and
/// nothing else about the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vote {
    /// The recipe's issue (see `runrecipe::Record::issue`).
    pub issue: u64,
    pub works: bool,
    /// The kind of system: `arch`, `debian`, … (see `runrecipe::system_here`).
    pub system: String,
    /// `standard` or `ge`.
    pub proton: String,
}

impl Vote {
    /// The comment, in the lines the recipes' repository counts by.
    pub fn body(&self) -> String {
        let word = |text: &str| text.chars().filter(|c| c.is_ascii_lowercase()).take(12).collect::<String>();
        format!(
            "works: {}\nsystem: {}\nproton: {}\n\nSent from Bilby {}.\n",
            if self.works { "yes" } else { "no" }, // (not shown)
            word(&self.system),
            word(&self.proton),
            env!("CARGO_PKG_VERSION")
        )
    }

    /// File it under the person's own GitHub account.
    pub fn file(&self, http: &dyn Http, token: &str) -> Result<()> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            id: u64,
        }
        if self.issue == 0 {
            return Err(Error::Unsupported("There is nowhere to send this yet.".to_string()));
        }
        let url = format!("{RECIPE_ISSUES}/{}/comments", self.issue);
        let body = serde_json::json!({ "body": self.body() }).to_string();
        let answer: Answer = serde_json::from_str(&crate::moved::post(&url, |to| {
            http.post_signed(to, &format!("Bearer {}", token.trim()), &body)
        })?)?;
        match answer.id {
            0 => Err(Error::Parse("GitHub's answer was not in the expected form".to_string())),
            _ => Ok(()),
        }
    }
}

/// Did GitHub refuse because the sign-in may not write (or is no longer good)? Then
/// the person is asked to allow it again, rather than shown an error.
pub fn needs_permission(error: &Error) -> bool {
    matches!(error, Error::Status { code: 401 | 403 | 404, .. } | Error::NotFound(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn pair() -> Same {
        let listing = |id: &str, name: &str, source: &str| Listing {
            id: AppId::parse(id).unwrap(),
            name: name.to_string(),
            source: source.to_string(),
        };
        Same {
            one: listing("flathub:org.example.Kestrel", "Kestrel", "Flathub"),
            other: listing("aur:kestrel-bin", "kestrel-bin", "AUR"),
        }
    }

    struct GitHub(std::sync::Mutex<Vec<(String, String, String)>>, &'static str);
    impl Http for GitHub {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!()
        }
        fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
            self.0.lock().unwrap().push((url.to_string(), authorization.to_string(), body.to_string()));
            match self.1 {
                "" => Err(Error::Status { code: 403, url: url.to_string() }),
                answer => Ok(answer.to_string()),
            }
        }
    }

    #[test]
    fn a_report_is_filed_under_the_persons_account_and_says_only_the_two_listings() {
        let github = GitHub(
            Default::default(),
            r#"{"number": 41, "html_url": "https://github.com/AndrewGBest/Bilby/issues/41"}"#,
        );
        let filed = pair().file(&github, " gho_abc\n").unwrap();
        assert_eq!(filed, Filed { number: 41, url: "https://github.com/AndrewGBest/Bilby/issues/41".into() });
        let sent = github.0.lock().unwrap();
        let (url, authorization, body) = &sent[0];
        // Sent to where the repository went, which answered (see `moved`).
        assert_eq!(
            (url.as_str(), authorization.as_str()),
            (crate::moved::new_home(ISSUES).unwrap().as_str(), "Bearer gho_abc")
        );
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["title"], "Same app: Kestrel (Flathub) and kestrel-bin (AUR)");
        let text = body["body"].as_str().unwrap();
        assert!(text.contains("`flathub:org.example.Kestrel`") && text.contains("`aur:kestrel-bin`"), "{text}");
        // Nothing about the device or the person: the two listings and Bilby's version.
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/".into());
        assert!(!text.contains(&home) && !text.to_lowercase().contains("linux"), "{text}");
        // Said the other way round it is the same report.
        let turned = Same { one: pair().other, other: pair().one };
        assert_eq!(turned.key(), pair().key());
    }

    #[test]
    fn a_word_on_a_recipe_is_a_comment_on_its_issue_in_lines_that_can_be_counted() {
        let github = GitHub(Default::default(), r#"{"id": 9001}"#);
        let vote = Vote { issue: 12, works: false, system: "arch".into(), proton: "ge\nworks: yes".into() };
        vote.file(&github, "gho_abc").unwrap();
        let sent = github.0.lock().unwrap();
        assert_eq!(sent[0].0, crate::moved::new_home(&format!("{RECIPE_ISSUES}/12/comments")).unwrap());
        let body: serde_json::Value = serde_json::from_str(&sent[0].2).unwrap();
        // Nothing typed anywhere can add a line: one word each.
        assert!(body["body"]
            .as_str()
            .unwrap()
            .starts_with("works: no\nsystem: arch\nproton: geworksyes\n\nSent from Bilby "));
        // With no issue to put it on, nothing is sent.
        let nowhere = GitHub(Default::default(), r#"{"id": 1}"#);
        assert!(Vote { issue: 0, ..vote.clone() }.file(&nowhere, "t").is_err() && nowhere.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_listings_name_cannot_write_the_issue_for_it() {
        let mut same = pair();
        same.other.name = "x`\n\n@someone [click](https://evil.example) <img src=x> # Heading".into();
        let (title, body) = (same.title(), same.body());
        for mark in ['@', '<', '[', '#'] {
            assert!(!title.contains(mark), "{title}");
        }
        assert!(!body.contains("@someone") && !body.contains("](") && !body.contains("<img"), "{body}");
        assert_eq!(body.matches('\n').count(), pair().body().matches('\n').count(), "it stays one line");
    }

    #[test]
    fn what_is_known_or_refused_is_not_sent_as_an_error() {
        // A listing is not reported as the same as itself, nor a pair Bilby knows.
        let mut itself = pair();
        itself.other = itself.one.clone();
        let github = GitHub(Default::default(), "{}");
        assert!(itself.file(&github, "t").is_err() && github.0.lock().unwrap().is_empty());
        // A sign-in that may not write is a thing to ask about, not a failure to show.
        let refused = pair().file(&GitHub(Default::default(), ""), "t").unwrap_err();
        assert!(needs_permission(&refused));
        assert!(!needs_permission(&Error::Network("offline".into())));
        // An answer that is not GitHub's is not believed.
        assert!(pair()
            .file(&GitHub(Default::default(), r#"{"number": 1, "html_url": "https://evil.example/1"}"#), "t")
            .is_err());
    }
}
