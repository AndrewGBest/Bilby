//! The CJK font Bilby carries is cut down to the characters its own text uses
//! (`scripts/cjk-font.py`). A translation that brings a new one must bring it into
//! the font too, or it is drawn as nothing on a system without such a font.

#[test]
fn the_cjk_font_has_every_character_the_cjk_translations_use() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for weight in ["Regular", "Bold"] {
        let bytes = std::fs::read(here.join(format!("ui/fonts/NotoSansCJK-{weight}-subset.otf"))).unwrap();
        let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
        for language in ["zh", "ja", "ko"] {
            let text = std::fs::read_to_string(here.join(format!("i18n/{language}.json"))).unwrap();
            let missing: String = text
                .chars()
                .filter(|c| (*c as u32) >= 0x2E80 && !matches!(*c as u32, 0xFFF0..))
                .filter(|c| face.glyph_index(*c).is_none())
                .collect();
            assert!(
                missing.is_empty(),
                "{weight} lacks what {language}.json uses: {missing} (run scripts/cjk-font.py)"
            );
        }
    }
}
