//! The CJK font Crumpet Store carries is cut down to the characters its own text uses
//! (`scripts/cjk-font.py`). A translation that brings a new one must bring it into
//! the font too, or it is drawn as nothing on a system without such a font.

use skrifa::{FontRef, MetadataProvider};

#[test]
fn the_cjk_font_has_every_character_the_cjk_translations_use() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for weight in ["Regular", "Bold"] {
        let bytes = std::fs::read(here.join(format!("ui/fonts/NotoSansCJK-{weight}-subset.otf"))).unwrap();
        let font = FontRef::new(&bytes).unwrap();
        let charmap = font.charmap();
        // The translations, and the countries' own names ("日本"), shown in any language.
        let files = ["i18n/zh.json", "i18n/ja.json", "i18n/ko.json", "../core/data/countries.json"];
        for language in files {
            let text = std::fs::read_to_string(here.join(language)).unwrap();
            let missing: String = text
                .chars()
                .filter(|c| (*c as u32) >= 0x2E80 && !matches!(*c as u32, 0xFFF0..))
                .filter(|c| charmap.map(*c).is_none())
                .collect();
            assert!(missing.is_empty(), "{weight} lacks what {language} uses: {missing} (run scripts/cjk-font.py)");
        }
    }
}
