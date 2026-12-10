//! Core of Crumpet Store: everything that is not UI.
//!
//! * [`platform`] – what machine are we running on?
//! * [`asset`]    – what is a release file (`foo-x86_64.AppImage`) built for?
//! * [`compat`]   – does that file work on this machine, and how well?
//! * [`source`]   – where apps come from (GitHub Releases, the AUR, ...)
//! * [`index`]    – the starter list bundled for the Discover page
//! * [`catalog`]  – glue: browse / search / details, filtered to this machine
//! * [`categories`] – the kinds of app there are: video, music, games, office, ...
//! * [`icons`]    – app pictures, fetched from the source and cached
//! * [`install`]  – what installing a given file means on this machine
//! * [`reviewing`] – writing a review, and the places that take one
//! * [`region`]   – which country's prices to ask a store for
//! * [`os`]       – the operating system: what it is, and its own updates
//! * [`state`]    – settings, library and history, stored locally
//! * [`winrun`]   – Windows programs on Linux, set up to run through Proton
//! * [`version`]  – is this release newer than the installed one?
//! * [`demo`]     – fictional offline catalog for demos and tests

pub mod achievements;
pub mod advice;
pub mod agreements;
pub mod alike;
pub mod anticheat;
pub mod appstream;
pub mod archive;
pub mod asset;
pub mod bbcode;
pub mod bundle;
pub mod catalog;
pub mod categories;
pub mod compat;
pub mod demo;
pub mod error;
pub mod essentials;
pub mod found;
pub mod galaxy;
pub mod github_login;
pub mod gog_account;
pub mod gog_played;
pub mod gog_saves;
pub mod gog_titles;
pub mod guard;
pub mod handoff;
pub mod http;
pub mod icons;
pub mod index;
pub mod indexers;
pub mod install;
pub mod merge;
pub mod model;
pub mod moved;
pub mod needs;
pub mod openh264;
pub mod os;
pub mod parental;
pub mod platform;
pub mod price_watch;
#[cfg(all(feature = "net", target_os = "linux"))]
pub mod provenance;
pub mod qbittorrent;
pub mod rank;
pub mod ratings;
pub mod recipe;
pub mod refine;
pub mod region;
pub mod related;
pub mod report;
pub mod reviewing;
pub mod room;
pub mod runrecipe;
pub mod safety;
pub mod screenshots;
pub mod sealed;
pub mod secrets;
pub mod similar;
pub mod source;
pub mod spelling;
pub mod state;
pub mod steam_account;
pub mod steam_played;
pub mod steam_qr;
pub mod storage;
pub mod sync;
pub mod torrent;
#[cfg(feature = "torrents")]
pub mod torrent_client;
pub mod torrent_search;
pub mod translate;
pub mod umu;
pub mod version;
pub mod video;
pub mod winrun;
pub mod wishlist;

pub use catalog::Catalog;
pub use error::{Error, Result};
pub use platform::Platform;
