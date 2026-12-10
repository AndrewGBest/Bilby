use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// Transport-level failure (DNS, TLS, timeout, ...).
    Network(String),
    /// The server answered with a non-success status.
    Status {
        code: u16,
        url: String,
    },
    /// GitHub (or another source) told us to slow down.
    RateLimited {
        source: &'static str,
        hint: String,
    },
    NotFound(String),
    Parse(String),
    Io(std::io::Error),
    /// Downloaded file does not match the digest published by the source.
    DigestMismatch {
        expected: String,
        actual: String,
    },
    Unsupported(String),
    /// The person stopped a download.
    Cancelled,
    /// The address, or one it led to, is plain http on the internet, which Crumpet Store does
    /// not use unless the person has said to for this address (see
    /// `http::allow_plain_http`). `url` is the address that was asked for.
    PlainHttp {
        url: String,
        host: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Network(m) => write!(f, "{m}"),
            // Said for what it means to the person, and whose doing it is.
            Error::Status { code, url } => {
                let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
                match code {
                    429 => write!(f, "{host} is busy and asked Crumpet Store to wait. Try again in a few minutes."),
                    500..=599 => write!(f, "{host} has a problem of its own (error {code}). Try again later."),
                    401 | 403 => write!(f, "{host} turned the request away (error {code})."),
                    _ => write!(f, "{host} answered with error {code}."),
                }
            }
            Error::RateLimited { source, hint } => {
                write!(f, "{source}'s request limit for this device is used up for now. {hint}")
            }
            Error::NotFound(what) => write!(f, "{what}"),
            Error::Parse(m) => write!(f, "unexpected response: {m}"),
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::DigestMismatch { expected, actual } => {
                write!(f, "checksum mismatch (expected {expected}, got {actual}); file deleted")
            }
            Error::Unsupported(m) => write!(f, "{m}"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::PlainHttp { host, .. } => write!(
                f,
                "{host} sends this over plain http, without encryption, which Crumpet Store does not use for anything on the internet without asking you first."
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Parse(e.to_string())
    }
}
