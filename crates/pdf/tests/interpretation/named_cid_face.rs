//! An Arial or a Times New Roman that the PDF doesn't embed, as a TrueType CIDFont with `Identity`
//! CIDs or a producer's own, numbers its glyphs as the named font does. When the font resolver has
//! that font, its glyph at the CID is drawn; otherwise a standard font stands in, whose own glyphs
//! don't reach the Vietnamese letters. Under any other name, the text tells the glyph.
//!
//! The named font is the fonts-build fixture `Tiny-glyf.ttf` with its `name` table rewritten in
//! memory.

use super::vertical_forms::{u16s, with_table};
use craft_pdf::interpret::font::{FontData, FontQuery, Glyph};
use craft_pdf::interpret::{
    BlendMode, CacheKey, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
    TransformExt,
};
use kurbo::{Affine, BezPath, Rect, Shape as _};
use std::sync::{Arc, Mutex};

const TINY_GLYF: &[u8] = include_bytes!("../../../fonts-build/tests/fixture/subset/Tiny-glyf.ttf");

/// Each glyph drawn: its index, and whether it came from `face`; the width of its outline and the
/// key it is cached under; and the names the resolver was asked for.
struct Drawn<'f> {
    face: &'f [u8],
    glyphs: Vec<(u32, bool)>,
    widths: Vec<f64>,
    keys: Vec<u128>,
    asked: Vec<String>,
}

impl Device<'_> for Drawn<'_> {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'_>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn draw_glyph(&mut self, glyph: &Glyph<'_>, _: Affine, _: Affine, _: &Paint<'_>, _: &GlyphDrawMode) {
        if let Glyph::Outline(glyph) = glyph {
            let from_face = glyph.font_data().is_some_and(|f| (*f.data).as_ref() == self.face);
            self.glyphs.push((glyph.glyph_id().to_u32(), from_face));
            self.widths.push(glyph.outline().bounding_box().width());
            self.keys.push(glyph.identifier().cache_key());
        }
    }
    fn draw_image(&mut self, _: Image<'_, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// The fixture's glyph for `c`.
fn glyph(c: char) -> u16 {
    let face = ttf_parser::Face::parse(TINY_GLYF, 0).unwrap();
    face.glyph_index(c).unwrap_or_else(|| panic!("the fixture covers {c:?}")).0
}

/// A `name` table giving the `family`, `full` and `postscript` names (Windows, Unicode BMP, US
/// English).
fn name_table(family: &str, full: &str, postscript: &str) -> Vec<u8> {
    let strings: Vec<(u16, Vec<u8>)> =
        [(1, family), (4, full), (6, postscript)].into_iter().map(|(id, s)| (id, s.encode_utf16().flat_map(u16::to_be_bytes).collect())).collect();
    let count = u16::try_from(strings.len()).unwrap();
    let mut records = u16s(&[0, count, 6 + 12 * count]);
    let mut data = Vec::new();
    for (id, bytes) in &strings {
        let (length, offset) = (u16::try_from(bytes.len()).unwrap(), u16::try_from(data.len()).unwrap());
        records.extend(u16s(&[3, 1, 0x409, *id, length, offset]));
        data.extend(bytes);
    }
    [records, data].concat()
}

/// A page showing CID `cid` (an `Identity-H` code) in an ArialMT that the PDF doesn't embed, a
/// `CIDFontType2` of `registry`-`ordering`, whose `ToUnicode` map gives the code as "A".
fn pdf(registry: &str, ordering: &str, cid: u16) -> Vec<u8> {
    pdf_named("ArialMT", registry, ordering, cid)
}

/// [`pdf`], with the descendant font named `name`.
fn pdf_named(name: &str, registry: &str, ordering: &str, cid: u16) -> Vec<u8> {
    let content = format!("BT /F1 40 Tf 20 60 Td <{cid:04X}> Tj ET");
    let to_unicode = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Adobe-Identity-UCS def /CMapType 2 def
1 begincodespacerange <0000> <FFFF> endcodespacerange
1 beginbfchar <{cid:04X}> <0041> endbfchar
endcmap CMapName currentdict /CMap defineresource pop end end"
    );
    format!(
        "%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj
4 0 obj << /Length {} >> stream
{content}
endstream endobj
5 0 obj << /Type /Font /Subtype /Type0 /BaseFont /{name}-Identity-H /Encoding /Identity-H /DescendantFonts [6 0 R] /ToUnicode 8 0 R >> endobj
6 0 obj << /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry ({registry}) /Ordering ({ordering}) /Supplement 0 >>
  /FontDescriptor 7 0 R /DW 1000 >> endobj
7 0 obj << /Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [-665 -325 2000 1040] /ItalicAngle 0 /Ascent 905 /Descent -212 /CapHeight 716 /StemV 80 >> endobj
8 0 obj << /Length {} >> stream
{to_unicode}
endstream endobj
trailer << /Root 1 0 R >>
%%EOF",
        content.len(),
        to_unicode.len()
    )
    .into_bytes()
}

/// The glyphs drawn for `pdf`'s page, whose resolver answers a query for a font by name with
/// `named` (when given) and every other query with a standard font.
fn drawn(pdf: &[u8], named: Option<&[u8]>) -> Vec<(u32, bool)> {
    drawn_in(pdf, named, TINY_GLYF)
}

/// [`drawn`], telling whether each glyph came from `face`.
fn drawn_in(pdf: &[u8], named: Option<&[u8]>, face: &[u8]) -> Vec<(u32, bool)> {
    drawn_with(pdf, named, face, &InterpreterSettings::default()).glyphs
}

/// [`drawn_in`] with the other settings of `settings`, such as its CMap resolver.
fn drawn_with<'f>(pdf: &[u8], named: Option<&[u8]>, face: &'f [u8], settings: &InterpreterSettings) -> Drawn<'f> {
    let named: Option<FontData> = named.map(|f| Arc::new(f.to_vec()) as FontData);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let asks = Arc::clone(&asked);
    let resolver = move |query: &FontQuery| {
        asks.lock().unwrap().push(match query {
            FontQuery::Fallback(query) => query.post_script_name.clone().unwrap_or_default(),
            FontQuery::Standard(standard) => standard.postscript_name().to_owned(),
        });
        match (query, &named) {
            (FontQuery::Fallback(_), Some(named)) => Some((named.clone(), 0)),
            (FontQuery::Fallback(query), None) => Some(query.pick_standard_font().get_font_data()),
            (FontQuery::Standard(standard), _) => Some(standard.get_font_data()),
        }
    };
    let settings = InterpreterSettings { font_resolver: Arc::new(resolver), ..settings.clone() };
    let pdf = craft_pdf::open_slice(pdf, None).unwrap();
    let page = &pdf.pages()[0];
    let cache = InterpreterCache::new();
    let mut context = Context::new(page.initial_transform(true).to_kurbo(), Rect::new(0.0, 0.0, 100.0, 100.0), &cache, page.xref(), settings);
    let mut device = Drawn { face, glyphs: Vec::new(), widths: Vec::new(), keys: Vec::new(), asked: Vec::new() };
    craft_pdf::interpret_page(page, &mut context, &mut device).unwrap();
    device.asked.clone_from(&asked.lock().unwrap());
    device
}

/// `page` with `from` in it replaced by `to`.
fn changed(page: &[u8], from: &str, to: &str) -> Vec<u8> {
    let page = std::str::from_utf8(page).unwrap();
    assert!(page.contains(from), "the page has {from:?}");
    page.replace(from, to).into_bytes()
}

/// The fixture, named Arial.
fn arial() -> Vec<u8> {
    with_table(TINY_GLYF, b"name", Some(&name_table("Arial", "Arial", "ArialMT")))
}

/// The fixture, named Arial and made bold: `OS/2` weight class 700 and the bold selection bit.
fn arial_bold() -> Vec<u8> {
    arial_styled("Arial-BoldMT", 700, 0x0020)
}

/// The fixture, named Arial and made italic: the italic selection bit.
fn arial_italic() -> Vec<u8> {
    arial_styled("Arial-ItalicMT", 400, 0x0001)
}

/// The fixture with PostScript name `postscript` (family and full name Arial), `OS/2` weight class
/// `weight` and `fsSelection` `selection`.
fn arial_styled(postscript: &str, weight: u16, selection: u16) -> Vec<u8> {
    styled(&name_table("Arial", "Arial", postscript), weight, selection)
}

/// The fixture with the `name` table `names`, `OS/2` weight class `weight` and `fsSelection`
/// `selection`.
fn styled(names: &[u8], weight: u16, selection: u16) -> Vec<u8> {
    let face = ttf_parser::Face::parse(TINY_GLYF, 0).unwrap();
    let mut os2 = face.raw_face().table(ttf_parser::Tag::from_bytes(b"OS/2")).unwrap().to_vec();
    os2[4..6].copy_from_slice(&weight.to_be_bytes());
    os2[62..64].copy_from_slice(&selection.to_be_bytes());
    with_table(&with_table(TINY_GLYF, b"name", Some(names)), b"OS/2", Some(&os2))
}

/// With the named font, the CID is its glyph index, whether the CIDs are `Identity` or a
/// producer's own collection, and even where the `ToUnicode` map tells another character.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_named_true_type_cid_font_draws_its_glyph_index_in_the_named_font() {
    let arial = arial();
    let bracket = glyph('\u{300C}');
    assert_ne!(bracket, glyph('A'), "the CID's glyph is not the one the text tells");
    for (registry, ordering) in [("Adobe", "Identity"), ("Producer", "Custom")] {
        let drawn = drawn_in(&pdf(registry, ordering, bracket), Some(&arial), &arial);
        assert_eq!(drawn, [(u32::from(bracket), true)], "{registry}-{ordering}: the named font's glyph at the CID");
    }
}

/// Under `/ToUnicode /Identity-H` the codes are text, so the named font draws its glyph for the
/// character, not the one the code numbers.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn an_identity_to_unicode_draws_the_character_in_the_named_font() {
    let arial = arial();
    let code = u16::from(b'A');
    assert_ne!(glyph('A'), code, "the character's glyph is not the one the code numbers");
    for name in ["Identity-H", "Identity-V"] {
        let page = changed(&pdf("Adobe", "Identity", code), "/ToUnicode 8 0 R", &format!("/ToUnicode /{name}"));
        for settings in [InterpreterSettings::default(), InterpreterSettings { cmap_resolver: Arc::new(|_| None), ..InterpreterSettings::default() }]
        {
            let drawn = drawn_with(&page, Some(&arial), &arial, &settings).glyphs;
            assert_eq!(drawn, [(u32::from(glyph('A')), true)], "{name}: the named font's glyph for the character");
        }
    }
}

/// A character the named font lacks, under `/ToUnicode /Identity-H`, is its .notdef, not the
/// glyph the code numbers.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn an_identity_to_unicode_draws_notdef_for_a_character_the_named_font_lacks() {
    let arial = arial();
    let code = 1;
    let face = ttf_parser::Face::parse(TINY_GLYF, 0).unwrap();
    assert!(face.number_of_glyphs() > code && face.glyph_index('\u{1}').is_none(), "the code numbers a glyph, and is no character");
    let page = changed(&pdf("Adobe", "Identity", code), "/ToUnicode 8 0 R", "/ToUnicode /Identity-H");
    assert_eq!(drawn_in(&page, Some(&arial), &arial), [(0, true)]);
}

/// A `/W` width of 0, a combining mark's, leaves the named font's glyph as wide as it is drawn
/// without one.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_zero_width_does_not_squash_the_named_fonts_glyph() {
    let arial = arial();
    let cid = glyph('A');
    let page = pdf("Adobe", "Identity", cid);
    let zero = changed(&page, "/DW 1000", &format!("/DW 1000 /W [{cid} [0]]"));
    let widths = |page: &[u8]| drawn_with(page, Some(&arial), &arial, &InterpreterSettings::default()).widths;
    assert!(widths(&page).iter().all(|w| *w > 0.0));
    assert_eq!(widths(&zero), widths(&page));
}

/// Two CIDs of one glyph with different widths draw it at different widths, so its outline isn't
/// cached under one key.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn two_cids_of_one_glyph_are_cached_at_their_own_widths() {
    let arial = arial();
    let gid = glyph('A');
    let page = pdf("Adobe", "Identity", 1);
    // Both codes, in as many bytes as the one took.
    let page = changed(&page, "40 Tf 20 60 Td <0001> Tj", "4 Tf 2 6 Td <00010002>Tj");
    let page = changed(&page, "/DW 1000", "/DW 1000 /W [1 [400 800]] /CIDToGIDMap 9 0 R");
    let map = format!(
        "9 0 obj << /Length 13 /Filter /ASCIIHexDecode >> stream
0000{gid:04X}{gid:04X}>
endstream endobj
trailer"
    );
    let page = changed(&page, "trailer", &map);
    let drawn = drawn_with(&page, Some(&arial), &arial, &InterpreterSettings::default());
    assert_eq!(drawn.glyphs, [(u32::from(gid), true); 2]);
    assert!(drawn.widths[0] < drawn.widths[1], "{:?}", drawn.widths);
    assert_ne!(drawn.keys[0], drawn.keys[1]);
}

/// Only an Arial and a Times New Roman are asked for by the descendant's name and drawn by glyph
/// index. Any other name that a standard font stands for is asked for once, by the Type 0 font's
/// name, and the face given, whatever its own name, draws the character its text tells.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn only_arial_and_times_new_roman_draw_by_glyph_index() {
    let bracket = glyph('\u{300C}');
    let drawn = |name: &str, face: &[u8]| {
        let drawn = drawn_with(&pdf_named(name, "Adobe", "Identity", bracket), Some(face), face, &InterpreterSettings::default());
        (drawn.glyphs, drawn.asked)
    };
    for name in ["Arial", "ABCDEF+ARIAL", "TimesNewRoman", "Times-New-Roman"] {
        let own = name.trim_start_matches("ABCDEF+");
        let face = with_table(TINY_GLYF, b"name", Some(&name_table(own, own, own)));
        assert_eq!(drawn(name, &face), (vec![(u32::from(bracket), true)], vec![own.to_owned()]), "{name}");
    }
    for name in ["Helvetica", "Courier", "CourierNew", "Times-Roman", "MicrosoftSansSerif", "OpenSans", "NotoSansSC-Regular", "ArialUnicodeMS"] {
        let own = with_table(TINY_GLYF, b"name", Some(&name_table(name, name, name)));
        for (which, face) in [("its own face", own.as_slice()), ("a stand-in", TINY_GLYF)] {
            let expected = (vec![(u32::from(glyph('A')), true)], vec![format!("{name}-Identity-H")]);
            assert_eq!(drawn(name, face), expected, "{name} with {which}");
        }
    }
}

/// A face whose PostScript or full name is the name asked for is that font, even when its weight
/// class and the words of its name disagree.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_face_is_kept_under_its_own_name_whatever_its_weight() {
    let bracket = glyph('\u{300C}');
    let black = styled(&name_table("Arial Black", "Arial Black", "Arial-Black"), 900, 0x0040);
    let rounded = styled(&name_table("Arial Rounded MT Bold", "Arial Rounded MT Bold", "ArialRoundedMTBold"), 400, 0x0040);
    let bold = styled(&name_table("Arial", "Arial Bold", "Arial-BoldMT"), 400, 0x0040);
    let cases = [("Arial-Black", &black), ("ArialRoundedMTBold", &rounded), ("Arial-BoldMT", &bold), ("Arial,Bold", &bold)];
    for (name, face) in cases {
        let page = pdf_named(name, "Adobe", "Identity", bracket);
        for page in [changed(&page, "/Flags 32", "/Flags 32 /FontWeight 700"), page] {
            assert_eq!(drawn_in(&page, Some(face), face), [(u32::from(bracket), true)], "{name}");
        }
    }
}

/// A resolver without the named font, or one answering with a face of another name, leaves the
/// standard stand-in as before.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn without_the_named_font_a_standard_font_stands_in() {
    let page = pdf("Adobe", "Identity", glyph('A'));
    for (which, named) in [("no named font", None), ("a face of another name", Some(TINY_GLYF))] {
        let drawn = drawn(&page, named);
        assert!(!drawn.is_empty() && drawn.iter().all(|(_, from_face)| !from_face), "{which}: the standard font draws it");
    }
}

/// CIDs of an Adobe collection are not glyph indexes, so even a resolver offering the named font
/// leaves them to the standard stand-in.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn an_adobe_collection_keeps_the_standard_stand_in() {
    let arial = arial();
    let drawn = drawn_in(&pdf("Adobe", "Japan1", glyph('A')), Some(&arial), &arial);
    assert!(!drawn.is_empty() && drawn.iter().all(|(_, from_face)| !from_face), "the standard font draws it: {drawn:?}");
}

/// A name asking for a bold or an italic face (`Arial,Bold`, `Arial,Italic`) takes only a face of
/// that name in that style, whose glyph ids are the ones its CIDs number; a face of another style
/// leaves the standard stand-in, and so does a bold face for a regular name.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_styled_name_takes_only_a_face_of_that_style() {
    let (regular, bold, italic) = (arial(), arial_bold(), arial_italic());
    let cid = glyph('A');
    let cases = [
        ("Arial,Bold", "bold", &bold, true),
        ("Arial,Bold", "regular", &regular, false),
        ("ArialMT,Bold", "regular", &regular, false),
        ("Arial", "bold", &bold, false),
        ("Arial,Italic", "italic", &italic, true),
        ("Arial,Italic", "regular", &regular, false),
    ];
    for (name, style, face, named_face) in cases {
        let drawn = drawn_in(&pdf_named(name, "Adobe", "Identity", cid), Some(face), face);
        let ok = !drawn.is_empty() && drawn.iter().all(|(_, from_face)| *from_face == named_face);
        let expected = if named_face { "the named face" } else { "the standard font" };
        assert!(ok, "{name} with a {style} face: {expected} draws it: {drawn:?}");
    }
}

/// A descriptor can ask for the bold or italic face a name doesn't tell, and then the regular face
/// isn't the font, even under its own PostScript name.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_descriptor_takes_only_a_face_of_its_style() {
    let (regular, bold, italic) = (arial(), arial_bold(), arial_italic());
    let page = pdf_named("Arial", "Adobe", "Identity", glyph('A'));
    let cases =
        [("/Flags 32", "/Flags 32 /FontWeight 700", &bold), ("/Flags 32", "/Flags 96", &italic), ("/ItalicAngle 0", "/ItalicAngle -12", &italic)];
    for (from, descriptor, styled) in cases {
        let page = changed(&page, from, descriptor);
        for (which, face, named_face) in [("styled", styled, true), ("regular", &regular, false)] {
            let drawn = drawn_in(&page, Some(face), face);
            let ok = !drawn.is_empty() && drawn.iter().all(|(_, from_face)| *from_face == named_face);
            assert!(ok, "{descriptor} with a {which} face: {drawn:?}");
        }
        let drawn = drawn_in(&changed(&pdf("Adobe", "Identity", glyph('A')), from, descriptor), Some(&regular), &regular);
        assert!(!drawn.is_empty() && drawn.iter().all(|(_, from_face)| !from_face), "{descriptor} with ArialMT itself: {drawn:?}");
    }
}
