use super::*;
use std::io::{Read, Write};

fn page() -> Page {
    Page { what: "Address <of> Prowlarr".into(), send: "Send to the TV".into(), done: "Sent.".into(), sealed: false }
}

/// Ask the server one raw request; its whole answer.
fn ask(url: &str, request: &str) -> String {
    let rest = url.strip_prefix("http://").unwrap();
    let host = rest.split('/').next().unwrap();
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    // Longer than the page gives one request: requests are answered one at a time, so
    // an answer may come only after a slow one before it has been let go.
    stream.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

fn path_of(url: &str) -> String {
    format!("/{}", url.strip_prefix("http://").unwrap().split_once('/').unwrap().1)
}

/// A page for sealed words takes them from the address the phone's browser is sent
/// to, shows no box, and takes nothing that is typed.
#[test]
fn sealed_words_arrive_in_the_address_and_nothing_else_is_taken() {
    let sealed =
        Page { what: "Scan the code on your TV".into(), send: String::new(), done: "Sent.".into(), sealed: true };
    let handoff = start_on("127.0.0.1".parse().unwrap(), sealed).unwrap();
    let url = handoff.url().to_string();
    let secret = path_of(&url);
    // Come without sealed words: told what to do, shown no box.
    let got = ask(&url, &format!("GET {secret} HTTP/1.1\r\nHost: x\r\n\r\n"));
    assert!(got.starts_with("HTTP/1.1 200") && got.contains("Scan the code on your TV"), "{got}");
    assert!(!got.contains("<form") && !got.contains("<textarea"), "{got}");
    // Typed words are not taken, nor words in an address that are not letters sealed words are made of.
    let typed = ask(&url, &format!("POST {secret} HTTP/1.1\r\nContent-Length: 8\r\n\r\ntext=abc"));
    assert!(typed.starts_with("HTTP/1.1 404"), "{typed}");
    let odd = ask(&url, &format!("GET {secret}?d=a%20b<script> HTTP/1.1\r\n\r\n"));
    assert!(odd.starts_with("HTTP/1.1 200") && odd.contains("Scan the code"), "{odd}");
    assert_eq!(handoff.take(), None);
    // Another address with sealed words: nothing.
    let wrong = ask(&url, "GET /0123456789abcdef0123456789abcdef?d=AAAA HTTP/1.1\r\n\r\n");
    assert!(wrong.starts_with("HTTP/1.1 404"));
    // The real thing: taken as it came, and the phone is thanked.
    let got = ask(&url, &format!("GET {secret}?d=BwcHBwcH-_abc HTTP/1.1\r\nHost: x\r\n\r\n"));
    assert!(got.starts_with("HTTP/1.1 200") && got.contains("Sent."), "{got}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(handoff.take().as_deref(), Some("BwcHBwcH-_abc"));
    // And it goes on answering: whoever holds the key may find those words made up,
    // and the real ones still to come.
    let again = ask(&url, &format!("GET {secret}?d=second_words HTTP/1.1\r\nHost: x\r\n\r\n"));
    assert!(again.starts_with("HTTP/1.1 200"), "{again}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(handoff.take().as_deref(), Some("second_words"));
}

#[test]
fn a_phone_types_into_the_tv_through_the_secret_address_only() {
    let handoff = start_on("127.0.0.1".parse().unwrap(), page()).unwrap();
    let url = handoff.url().to_string();
    let secret = path_of(&url);
    // (The address is never printed, even here: it holds the secret.)
    assert_eq!(secret.len(), 1 + 32, "128 random bits, as hex");
    // The page, with what is being typed, its words kept as words.
    let got = ask(&url, &format!("GET {secret} HTTP/1.1\r\nHost: x\r\n\r\n"));
    assert!(got.starts_with("HTTP/1.1 200"), "{got}");
    assert!(got.contains("Address &lt;of&gt; Prowlarr") && got.contains("Send to the TV"));
    assert!(got.contains("no-store") && got.contains("default-src 'none'"));
    // Any other address: nothing.
    let wrong = ask(&url, "GET /0123456789abcdef0123456789abcdef HTTP/1.1\r\n\r\n");
    assert!(wrong.starts_with("HTTP/1.1 404"));
    assert_eq!(handoff.take(), None, "nothing sent yet");
    // What is sent arrives, decoded, and the page stops answering.
    let body = "text=http%3A%2F%2Fnas.local%3A9696+%C3%A9";
    let sent = ask(&url, &format!("POST {secret} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
    assert!(sent.contains("Sent."), "{sent}");
    let mut text = None;
    for _ in 0..50 {
        text = handoff.take();
        if text.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(text.as_deref(), Some("http://nas.local:9696 é"));
    std::thread::sleep(Duration::from_millis(300));
    let host = url.strip_prefix("http://").unwrap().split('/').next().unwrap();
    assert!(std::net::TcpStream::connect(host).is_err(), "no longer answering once sent");
}

/// Ask for a path from another of this machine's own addresses (127.0.0.2), as another
/// device on the network would: the answer's first line, or nothing when it was hung
/// up on. (Through curl, which can be told where to connect from.)
#[cfg(target_os = "linux")]
fn ask_as_another_device(url: &str, path: &str) -> String {
    let host = url.strip_prefix("http://").unwrap().split('/').next().unwrap();
    let out = std::process::Command::new("curl")
        .args(["-s", "-i", "-m", "3", "--noproxy", "*", "--interface", "127.0.0.2", &format!("http://{host}{path}")])
        .output()
        .expect("curl is needed for this test");
    String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").to_string()
}

/// A device that keeps asking for wrong addresses is no longer listened to, even for
/// the right one. The person's phone, which did nothing of the kind, still is.
/// (Linux: it has every 127.x address to stand in for a second device.)
#[cfg(target_os = "linux")]
#[test]
fn a_device_guessing_addresses_is_shut_out_and_nobody_else() {
    let handoff = start_on("127.0.0.1".parse().unwrap(), page()).unwrap();
    let url = handoff.url().to_string();
    for _ in 0..WRONG_TRIES {
        assert!(ask_as_another_device(&url, "/guess").starts_with("HTTP/1.1 404"));
    }
    let right = format!("GET {} HTTP/1.1\r\n\r\n", path_of(&url));
    assert_eq!(ask_as_another_device(&url, &path_of(&url)), "", "hung up on unheard");
    assert!(ask(&url, &right).starts_with("HTTP/1.1 200"), "the phone is still answered");
}

#[test]
fn put_away_and_it_stops_answering() {
    let handoff = start_on("127.0.0.1".parse().unwrap(), page()).unwrap();
    let host = handoff.url().strip_prefix("http://").unwrap().split('/').next().unwrap().to_string();
    drop(handoff);
    std::thread::sleep(Duration::from_millis(300));
    assert!(std::net::TcpStream::connect(&host).is_err());
}

#[test]
fn a_form_is_read_as_a_browser_sends_it() {
    assert_eq!(field("a=1&text=one+two%21&b=2", "text").as_deref(), Some("one two!"));
    assert_eq!(field("text=line%0D%0Anext", "text").as_deref(), Some("line\nnext"));
    assert_eq!(field("text=50%", "text").as_deref(), Some("50%"), "a stray % is kept");
    assert_eq!(field("other=1", "text"), None);
}

/// A request that trickles in has five seconds in all, not five for every letter: the
/// phone is answered soon after, and is not kept waiting behind it.
#[test]
fn a_request_that_dawdles_is_let_go() {
    let handoff = start_on("127.0.0.1".parse().unwrap(), page()).unwrap();
    let url = handoff.url().to_string();
    let host = url.strip_prefix("http://").unwrap().split('/').next().unwrap().to_string();
    let slow = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(host).unwrap();
        // A letter every second, never a whole line.
        for _ in 0..12 {
            if stream.write_all(b"G").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    std::thread::sleep(Duration::from_millis(200));
    let began = Instant::now();
    let answer = ask(&url, &format!("GET {} HTTP/1.1\r\n\r\n", path_of(&url)));
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    // Twelve seconds is what the slow one alone would take if it were waited for.
    assert!(began.elapsed() < Duration::from_secs(10), "after {:?}", began.elapsed());
    let _ = slow.join();
}
