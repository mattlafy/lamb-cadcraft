//! FONTALT and FONTFALLBACK move the font generation, which every cache of drawn text keys on, only
//! when their value changes. The generation is process-wide and any test that registers a font moves
//! it, so this is one test in its own binary.

use cadcraft_fonts::ttf;

#[test]
fn setting_the_same_value_again_leaves_the_generation() {
    let start = ttf::generation();
    ttf::set_font_alt(".");
    ttf::set_fallback_fonts("");
    assert_eq!(ttf::generation(), start, "both start empty");

    ttf::set_font_alt("cadcraft-prefs-a.ttf");
    let a = ttf::generation();
    assert_ne!(a, start, "another FONTALT");
    ttf::set_font_alt(" cadcraft-prefs-a.ttf ");
    assert_eq!(ttf::generation(), a, "the same FONTALT");
    assert_eq!(ttf::font_alt(), "cadcraft-prefs-a.ttf");
    ttf::set_font_alt("cadcraft-prefs-b.ttf");
    let b = ttf::generation();
    assert_ne!(b, a, "another FONTALT again");
    assert_eq!(ttf::font_alt(), "cadcraft-prefs-b.ttf");

    ttf::set_fallback_fonts("one.ttf, two.ttf");
    let c = ttf::generation();
    assert_ne!(c, b, "another FONTFALLBACK");
    ttf::set_fallback_fonts("one.ttf;two.ttf");
    assert_eq!(ttf::generation(), c, "the same FONTFALLBACK");
    ttf::set_fallback_fonts("two.ttf, one.ttf");
    assert_ne!(ttf::generation(), c, "another order is another list");
    assert_eq!(ttf::fallback_fonts(), "two.ttf, one.ttf");
}
