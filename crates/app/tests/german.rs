//! Crumpet Store in German, page by page: nothing on screen is left in English that has a
//! German translation, and nothing the code says goes untranslated. Its own test
//! program, since the language in use is one for the whole program.

use crumpet_fetch::Platform;
use crumpet_fetch_install::install::Dirs;
use crumpet_store::{build, i18n, Options, Shell, Store};
use i_slint_backend_testing::ElementQuery;
use slint::ComponentHandle;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn read(name: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("i18n/{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_page_is_in_german() {
    i_slint_backend_testing::init_no_event_loop();
    // The demo's downloads take no time here.
    crumpet_fetch::demo::DOWNLOAD_STEP_MS.store(0, std::sync::atomic::Ordering::Relaxed);
    let en = read("en");
    let mut english: BTreeSet<String> = BTreeSet::new();
    for list in ["interface", "messages"] {
        english.extend(en[list].as_array().unwrap().iter().filter_map(|text| text.as_str().map(str::to_string)));
    }
    let de: BTreeMap<String, serde_json::Value> = serde_json::from_value(read("de")).unwrap();
    let german = |text: &str| de.get(text).and_then(|said| said.as_str()).filter(|said| *said != text).is_some();
    // What reads the same in both is German already ("Download", for "download");
    // and a language's own name stays its own.
    let said_in_german: BTreeSet<&str> = de.values().filter_map(|said| said.as_str()).collect();
    let own_names: BTreeSet<&str> = i18n::languages().into_iter().map(|(_, name)| name).collect();

    let root = std::env::temp_dir().join(format!("bilby-german-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dirs = Dirs {
        downloads: root.join("downloads"),
        applications: root.join("Applications"),
        menu: root.join("menu"),
        flatpak: root.join("flatpak-program"),
        elevate: root.join("elevate-program"),
        terminal: None,
        flatpak_roots: vec![root.join("flatpak")],
        programs: Vec::new(),
        cache: root.join("cache"),
        config: root.join("config"),
        desktop: None,
    };
    std::fs::create_dir_all(dirs.config.join("store")).unwrap();
    std::fs::write(dirs.config.join("store").join("demo-settings.json"), r#"{"settings":{"welcomed":true}}"#).unwrap();
    let options = Options {
        demo: true,
        inline: true,
        platform: Platform::preset("linux-x64-arch"),
        shell: Some(Shell::Desktop),
        dirs: Some(dirs.clone()),
        opener: Some(Arc::new(|_| Ok(()))),
        language: Some("de".to_string()),
        ..Default::default()
    };
    let (ui, app) = build(&options).unwrap();
    ui.window().set_size(slint::LogicalSize::new(1280.0, 4000.0));
    ui.show().unwrap();
    let store = ui.global::<Store>();

    // What is drawn, wherever it is in English with German to be had, and where.
    let mut left: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut look = |page: &str| {
        for element in ElementQuery::from_root(&ui).match_descendants().find_all() {
            if let Some(label) = element.accessible_label() {
                let label = label.to_string();
                let fine = said_in_german.contains(label.as_str()) || own_names.contains(label.as_str());
                if english.contains(&label) && german(&label) && !fine {
                    let what = format!(
                        "{page}: {}#{}",
                        element.type_name().unwrap_or_default(),
                        element.id().unwrap_or_default()
                    );
                    left.entry(label).or_default().insert(what);
                }
            }
        }
    };
    look("home");
    store.invoke_search("tide".into());
    look("search");
    app.open(&ui, "github:tidewave/tidewave");
    look("app page");
    app.close_details(&ui);
    // An app whose reviews are in English: each says so, and can be translated. The
    // first time that needs a language pack, and the person is asked before one is
    // fetched; a no fetches nothing and leaves the review as it was written.
    app.load_ratings(&ui);
    app.open(&ui, "flathub:io.quillpad.Quillpad");
    look("app page with reviews");
    {
        use slint::Model;
        let reviews = store.get_reviews();
        assert!(
            reviews.row_count() > 0,
            "the demo app has reviews (page: {:?}, rating {:?}, error {:?})",
            store.get_app().name,
            store.get_app().rating,
            store.get_details_error()
        );
        let first = reviews.row_data(0).unwrap();
        assert!(first.translatable && !first.translated, "an English review, read in German");
        assert!(first.meta.contains("English"), "{}", first.meta);
        let written = first.text.to_string();
        store.invoke_translate_review(0);
        assert_eq!(store.get_gate(), 1);
        assert_eq!(store.get_gate_title(), "Ein Sprachpaket herunterladen?");
        look("the question before a language pack");
        store.invoke_gate_answer(false);
        assert_eq!(store.get_gate(), 0);
        let after = store.get_reviews().row_data(0).unwrap();
        assert!(!after.translated && after.text == written.as_str());
        assert_eq!(store.get_language_packs(), "", "nothing was fetched");
        assert!(!dirs.config.join("language-packs").exists());
    }
    app.close_details(&ui);
    store.set_page(2);
    look("library");
    store.set_page(3);
    for section in 0..9 {
        store.set_settings_section(section);
        look(&format!("settings {section}"));
    }
    store.set_page(4);
    look("this device");
    let _ = std::fs::remove_dir_all(&root);

    // What the code asked to have translated and could not: not names and figures
    // (a number, one word, words that all begin with a capital, text already in
    // German), but anything that reads as English.
    let said: Vec<String> = i18n::missed()
        .into_iter()
        .filter(|text| !text.chars().any(|c| c.is_ascii_digit()) && text.contains(' '))
        // A list of names ("pacman, Flatpak").
        .filter(|text| !text.split(", ").all(|part| !part.contains(' ')))
        .filter(|text| !said_in_german.contains(text.as_str()))
        .filter(|text| text.split_whitespace().any(|word| word.starts_with(|c: char| c.is_lowercase())))
        .collect();
    assert!(
        left.is_empty() && said.is_empty(),
        "left in English on screen: {left:#?}\nsaid by the code without a translation: {said:#?}"
    );
}
