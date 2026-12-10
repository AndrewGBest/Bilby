//! A few words sent from a phone to the TV, sealed with a key shown only on the TV.
//!
//! Typing on a phone (`handoff`) sends what is typed over the home network as it is,
//! which is why it is never used for a password. A store's sign-in needs better: the
//! one-time code a sign-in ends with is a way into the account for whoever reads it
//! first.
//!
//! So the code is sealed on the phone before it travels:
//!
//! 1. The TV makes a key (256 random bits) and shows a QR code for a small page kept
//!    on the web for Crumpet Store (GitHub Pages: [`PAGE`]), with the key and the TV's own
//!    address on the home network after the `#` of the page's address. A browser
//!    keeps what comes after `#` to itself: it is not sent to the page's server, nor
//!    to anyone.
//! 2. The page is static and does one thing: it seals what the person gives it with
//!    that key (AES-256-GCM, in the browser) and sends the phone's browser on to the
//!    TV's address with the sealed words. It comes over https, so nobody between the
//!    phone and the web can change what it does.
//! 3. The TV opens what arrived with the key it made. Someone on the home network
//!    sees the sealed words go by, and the address they went to; without the key
//!    they can neither read them nor make others the TV would take.
//!
//! What this rests on, and where it ends, said plainly:
//!
//! - The key is in the code on the TV's screen, and so with anyone who sees or
//!   photographs that screen, and afterwards in the phone's own history of pages.
//!   Someone who has the key and is also on the home network can read the code.
//!   (A sign-in's code is used once, moments later, and is then of no use.)
//! - The page is the page in Crumpet Store's repository: served from there over https, and
//!   short enough to read. Whoever can change that repository's main branch, or how
//!   it is published, can change the page.
//! - The page cannot tell a TV from something else at a home-network address. A
//!   link made up by someone on the same network, with their own key, would hand
//!   them the code: which is why the page tells the person to go on only if they
//!   have just scanned the code from their own TV, and sends only to addresses on a
//!   home network, never out to the internet.
//! - What the TV answers the phone with afterwards ("Sent") travels as it is.
//!
//! [The sealing and opening were tried against a browser's own (WebCrypto) on
//! 2026-12-05, with the page's script run by Node. Not tried with a phone.]

use crate::error::{Error, Result};
use aes_gcm::aead::{Aead, KeyInit};

/// The page that does the sealing, on the web for Crumpet Store.
pub const PAGE: &str = "https://oncrumpet.github.io/store/signin/"; // (not shown)

/// The most that is opened: a sign-in's code is a few hundred letters.
const MOST: usize = 4096;

/// A key for one sign-in, made on the TV and shown only on its screen.
pub struct Seal {
    key: [u8; 32],
}

impl Seal {
    /// A new key, from the system's own randomness.
    pub fn new() -> Result<Seal> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| Error::Unsupported(format!("No randomness to be had: {e}")))?;
        Ok(Seal { key })
    }

    /// The address to show as a QR code: the page, and after its `#` what the page
    /// needs, which no server is sent. `to` is where on the home network the sealed
    /// words go (`192.168.1.20:41234/<secret>`), `what` which sign-in this is
    /// (`gog`), `language` the person's, for the page's own words.
    pub fn address(&self, to: &str, what: &str, language: &str) -> String {
        format!("{PAGE}#to={to}&k={}&s={what}&l={language}", encode(&self.key))
    }

    /// Open what the phone sent: a nonce (12 bytes) and the sealed words, as text a
    /// web address can carry. `None` for anything this key did not seal: something
    /// made up on the network, cut short, or changed on the way.
    pub fn open(&self, sent: &str) -> Option<String> {
        if sent.len() > MOST * 2 {
            return None;
        }
        let bytes = decode(sent)?;
        if bytes.len() < 12 + 16 || bytes.len() > MOST {
            return None;
        }
        let (nonce, sealed) = bytes.split_at(12);
        let nonce: [u8; 12] = nonce.try_into().ok()?;
        let cipher = aes_gcm::Aes256Gcm::new_from_slice(&self.key).ok()?;
        let plain = cipher.decrypt((&nonce).into(), sealed).ok()?;
        String::from_utf8(plain).ok()
    }

    /// Seal words as the page does. For tests, and for nothing else: the TV only opens.
    fn seal(&self, words: &str, nonce: [u8; 12]) -> String {
        let cipher = aes_gcm::Aes256Gcm::new_from_slice(&self.key).unwrap();
        let mut sent = nonce.to_vec();
        sent.extend(cipher.encrypt((&nonce).into(), words.as_bytes()).unwrap());
        encode(&sent)
    }
}

/// What the page does with an address like the one [`Seal::address`] makes, done here
/// instead of in a browser: where the phone's browser would be sent with `words`
/// sealed (`http://<the TV>/<secret>?d=<sealed words>`). For trying the exchange
/// without a phone, as tests do; Crumpet Store itself never seals, it only opens. `None` for
/// an address that is not such a one.
pub fn as_the_page_would(address: &str, words: &str) -> Option<String> {
    let kept = address.strip_prefix(PAGE)?.strip_prefix('#')?;
    let part = |name: &str| kept.split('&').find_map(|pair| pair.strip_prefix(name));
    let key: [u8; 32] = decode(part("k=")?)?.try_into().ok()?;
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).ok()?;
    Some(format!("http://{}?d={}", part("to=")?, Seal { key }.seal(words, nonce)))
}

/// The letters a web address can carry bytes in ("base64url", without padding).
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 4 / 3 + 3);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (place, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if place <= chunk.len() {
                text.push(LETTERS[(n >> shift & 63) as usize] as char);
            }
        }
    }
    text
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut held, mut bits) = (0u32, 0u32);
    for letter in text.bytes() {
        let value = LETTERS.iter().position(|known| *known == letter)? as u32;
        held = held << 6 | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits & 0xff) as u8);
        }
    }
    // What is left over must be nothing: a text cut short, or padded with something, is not one.
    (bits < 6 && held & ((1 << bits) - 1) == 0).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twelve bytes never used before, as the page makes for each sealing.
    fn fresh() -> [u8; 12] {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).unwrap();
        nonce
    }

    #[test]
    fn what_the_phone_seals_only_this_tv_opens() {
        let seal = Seal::new().unwrap();
        let sent = seal.seal("one-time-code_123", fresh());
        assert_eq!(seal.open(&sent).as_deref(), Some("one-time-code_123"));
        // Another TV's key, a letter changed on the way, cut short, or made up.
        assert_eq!(Seal::new().unwrap().open(&sent), None);
        let mut changed = sent.clone().into_bytes();
        let last = changed.len() - 1;
        changed[last] = if changed[last] == b'A' { b'B' } else { b'A' };
        assert_eq!(seal.open(&String::from_utf8(changed).unwrap()), None);
        assert_eq!(seal.open(&sent[..sent.len() - 4]), None);
        for made_up in ["", "AAAA", "not sealed at all", "../../etc", &"A".repeat(10_000)] {
            assert_eq!(seal.open(made_up), None, "{made_up:.20}");
        }
        // Two keys are never the same, nor two sealings of the same words.
        assert_ne!(Seal::new().unwrap().key, Seal::new().unwrap().key);
        assert_ne!(seal.seal("one-time-code_123", fresh()), sent);
    }

    /// What the page's own script made (`site/signin/seal.js`, run by Node, whose
    /// sealing is the same a browser's is) with a key and nonce kept in
    /// `site/signin/vector.json` for this alone: the TV opens it. The page's check
    /// (`check.mjs`) holds the script to the same file. If the two sides ever stop
    /// agreeing, this is where it shows.
    #[test]
    fn what_the_pages_script_seals_is_opened() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/signin/vector.json");
        let vector: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let said = |name: &str| vector[name].as_str().unwrap().to_string();
        let seal = Seal { key: decode(&said("key")).unwrap().try_into().unwrap() };
        assert_eq!(seal.open(&said("sealed")), Some(said("words")));
        let nonce: [u8; 12] = decode(&said("nonce")).unwrap().try_into().unwrap();
        assert_eq!(seal.seal(&said("words"), nonce), said("sealed"));
    }

    #[test]
    fn the_exchange_can_be_tried_without_a_browser() {
        let seal = Seal::new().unwrap();
        let address = seal.address("192.168.1.20:41234/00ff", "gog", "en");
        let onward = as_the_page_would(&address, "one-time-code_123").unwrap();
        let sent = onward.strip_prefix("http://192.168.1.20:41234/00ff?d=").unwrap();
        assert_eq!(seal.open(sent).as_deref(), Some("one-time-code_123"));
        assert_eq!(as_the_page_would("https://example.org/#to=x&k=y", "words"), None);
        assert_eq!(as_the_page_would(&format!("{PAGE}#to=x&k=short"), "words"), None);
    }

    #[test]
    fn the_address_carries_the_key_after_the_hash_and_nowhere_else() {
        let seal = Seal::new().unwrap();
        let address = seal.address("192.168.1.20:41234/00ff", "gog", "de");
        let (page, kept) = address.split_once('#').unwrap();
        assert_eq!(page, PAGE);
        assert!(!page.contains('?'), "nothing is sent to the page's server");
        assert_eq!(kept, format!("to=192.168.1.20:41234/00ff&k={}&s=gog&l=de", encode(&seal.key)));
        assert_eq!(decode(&encode(&seal.key)).unwrap(), seal.key);
    }

    #[test]
    fn bytes_go_into_letters_and_back() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0, 255, 254, 3, 2, 1, 128]] {
            assert_eq!(decode(&encode(bytes)).as_deref(), Some(bytes));
        }
        // As a browser writes them (checked against one): "hello" is "aGVsbG8".
        assert_eq!(encode(b"hello"), "aGVsbG8");
        assert_eq!(decode("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        for bad in ["aGVsbG8=", "a", "aGVsbG9", "aGVs bG8"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
