use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// "hello, pictures\n", packed by `bzip2`.
const PACKED: [u8; 55] = [
    0x42, 0x5a, 0x68, 0x39, 0x31, 0x41, 0x59, 0x26, 0x53, 0x59, 0x28, 0x23, 0x15, 0xe9, 0x00, 0x00, 0x03, 0x51, 0x80,
    0x00, 0x10, 0x40, 0x04, 0x0a, 0x64, 0xde, 0x00, 0x20, 0x00, 0x31, 0x00, 0x00, 0x08, 0x26, 0x26, 0x1a, 0x01, 0x6a,
    0x64, 0x7c, 0x58, 0x2b, 0xd5, 0xcd, 0xe1, 0x77, 0x24, 0x53, 0x85, 0x09, 0x02, 0x82, 0x31, 0x5e, 0x90,
];
const UNPACKED_SHA256: &str = "5b1ab4e3ebefac2b4a376564996b3bb072e1311a17a52766f80501050ce8d492";

/// Cisco, as far as a test needs it: the packed file, and how often it was asked for.
#[derive(Default)]
struct Cisco {
    asked: AtomicUsize,
    last: std::sync::Mutex<String>,
}
impl Http for Cisco {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().unwrap() = url.to_string();
        std::fs::write(dest, PACKED)?;
        Ok(String::new())
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bilby-openh264-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn cisco_s_file_is_fetched_once_checked_and_kept() {
    let (cisco, dir) = (Cisco::default(), folder("kept"));
    let kept = fetch_file(&cisco, &dir, "libopenh264-test.so", UNPACKED_SHA256).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), b"hello, pictures\n");
    assert_eq!(*cisco.last.lock().unwrap(), "https://ciscobinary.openh264.org/libopenh264-test.so.bz2");
    // Kept: the next trailer asks Cisco nothing.
    fetch_file(&cisco, &dir, "libopenh264-test.so", UNPACKED_SHA256).unwrap();
    assert_eq!(cisco.asked.load(Ordering::SeqCst), 1);
    // A kept file that changed is not loaded: it is fetched again.
    std::fs::write(&kept, b"something else").unwrap();
    fetch_file(&cisco, &dir, "libopenh264-test.so", UNPACKED_SHA256).unwrap();
    assert_eq!((cisco.asked.load(Ordering::SeqCst), std::fs::read(&kept).unwrap()), (2, b"hello, pictures\n".to_vec()));
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "nothing half-done is left beside it: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_is_not_the_one_cisco_published_is_not_kept() {
    let (cisco, dir) = (Cisco::default(), folder("wrong"));
    let refused = fetch_file(&cisco, &dir, "libopenh264-test.so", &"0".repeat(64)).unwrap_err();
    assert!(refused.to_string().contains("not the file Cisco published"), "{refused}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing kept");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_system_bilby_plays_trailers_on_has_cisco_s_file() {
    // The machine running the tests is one of them.
    let (name, sum) = file_here().expect("a file for this system");
    assert!(name.contains(VERSION) && sum.len() == 64);
}
