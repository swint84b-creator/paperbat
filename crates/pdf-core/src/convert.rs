use crate::page::winansi;
use crate::{PdfError, Result};
use image::{ColorType, codecs::jpeg::JpegEncoder};
use lopdf::{
    Document, Object, Stream,
    content::{Content, Operation},
    dictionary,
};
use std::path::{Path, PathBuf};

/// Convert one or more images (PNG, JPEG, WebP, BMP) into a multi-page PDF.
pub fn images_to_pdf(images: &[PathBuf], output: &Path) -> Result<u32> {
    if images.is_empty() {
        return Err(PdfError::InvalidInput(
            "Provide at least one image to convert".into(),
        ));
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::with_capacity(images.len());

    for img_path in images {
        let dyn_img = image::ImageReader::open(img_path)?
            .with_guessed_format()?
            .decode()?;
        let rgb = dyn_img.to_rgb8();
        let (w_px, h_px) = (rgb.width(), rgb.height());

        // Encode cleanly as high-quality JPEG inside the PDF
        let mut jpeg_bytes = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, 88);
        enc.encode(&rgb, w_px, h_px, ColorType::Rgb8.into())?;

        // Fit proportionally onto an A4-ish 595pt width canvas while preserving aspect ratio
        let page_w = 595.0f32;
        let page_h = (page_w * (h_px as f32 / w_px.max(1) as f32)).clamp(100.0, 2400.0);

        let img_dict = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => w_px as i64,
            "Height" => h_px as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "Filter" => "DCTDecode",
        };
        let img_id = doc.add_object(Stream::new(img_dict, jpeg_bytes));
        let img_name = format!("Im{}", img_id.0);

        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        page_w.into(),
                        0.into(),
                        0.into(),
                        page_h.into(),
                        0.into(),
                        0.into(),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(img_name.clone().into_bytes())]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode()?));

        let resources = dictionary! {
            "XObject" => dictionary! {
                img_name => img_id,
            },
        };
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), page_w.into(), page_h.into()],
            "Resources" => resources,
            "Contents" => content_id,
        });
        kids.push(Object::Reference(page_id));
    }

    let count = kids.len() as u32;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Count" => count as i64,
            "Kids" => kids,
        }),
    );

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();

    crate::save_doc_atomic(&mut doc, output)?;
    Ok(count)
}

/// Generate a valid multi-page test/demo PDF purely in Rust (zero external fixtures needed).
pub fn create_sample_pdf(output: &Path, num_pages: u32) -> Result<()> {
    let count = num_pages.max(1);
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! {
            "F1" => font_id,
        },
    });

    let mut kids = Vec::with_capacity(count as usize);
    for page_idx in 1..=count {
        let content = Content {
            operations: vec![
                // Accent header bar
                Operation::new("rg", vec![0.12.into(), 0.32.into(), 0.78.into()]),
                Operation::new("re", vec![48.into(), 740.into(), 499.into(), 54.into()]),
                Operation::new("f", vec![]),
                // White title text
                Operation::new("BT", vec![]),
                Operation::new("rg", vec![1.0.into(), 1.0.into(), 1.0.into()]),
                Operation::new("Tf", vec!["F1".into(), 20.into()]),
                Operation::new("Td", vec![64.into(), 760.into()]),
                Operation::new(
                    "Tj",
                    vec![winansi(format!(
                        "Paperbat Sample - Page {page_idx} of {count}"
                    ))],
                ),
                Operation::new("ET", vec![]),
                // Body text
                Operation::new("BT", vec![]),
                Operation::new("rg", vec![0.15.into(), 0.15.into(), 0.18.into()]),
                Operation::new("Tf", vec!["F1".into(), 13.into()]),
                Operation::new("Td", vec![64.into(), 690.into()]),
                Operation::new(
                    "Tj",
                    vec![winansi(
                        "100% Pure-Rust Offline PDF Engine (hayro + lopdf).",
                    )],
                ),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode()?));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        kids.push(Object::Reference(page_id));
    }

    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Count" => count as i64,
            "Kids" => kids,
        }),
    );

    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal("Paperbat Sample Document"),
        "Author" => Object::string_literal("Paperbat"),
        "Creator" => Object::string_literal("paperbat"),
    });
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.trailer.set("Info", info_id);

    crate::save_doc_atomic(&mut doc, output)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Word (.docx) -> PDF
//
// Pure-Rust reader for the parts of OOXML a typical document uses:
// paragraphs (heading levels, alignment, RTL direction, run bold/italic/
// size/colour), bullet and numbered lists (numbering.xml), simple tables
// with borders and cell shading, and embedded images (word/media via
// document.xml.rels). Everything is read in memory with size caps; no
// external library and no disk extraction. Non-WinAnsi text (Arabic,
// Persian, Kurdish, ...) is shaped and embedded through the existing
// system-font Type0 Identity-H path in fonts.rs.
// ---------------------------------------------------------------------------

const MAX_DOCX_XML_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DOCX_MEDIA_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DOCX_TOTAL_MEDIA_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DOCX_BLOCKS: usize = 20_000;

fn unescape_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi_rel) = input[i..].find(';')
            && semi_rel <= 12
        {
            let entity = &input[i + 1..i + semi_rel];
            match entity {
                "amp" => {
                    out.push('&');
                    i += semi_rel + 1;
                    continue;
                }
                "lt" => {
                    out.push('<');
                    i += semi_rel + 1;
                    continue;
                }
                "gt" => {
                    out.push('>');
                    i += semi_rel + 1;
                    continue;
                }
                "quot" => {
                    out.push('"');
                    i += semi_rel + 1;
                    continue;
                }
                "apos" => {
                    out.push('\'');
                    i += semi_rel + 1;
                    continue;
                }
                num if num.starts_with('#') => {
                    let parsed = if let Some(hex) =
                        num.strip_prefix("#x").or_else(|| num.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        num[1..].parse::<u32>().ok()
                    };
                    if let Some(ch) = parsed.and_then(char::from_u32) {
                        out.push(ch);
                        i += semi_rel + 1;
                        continue;
                    }
                }
                _ => {}
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Value of `name="..."` (or `name='...'`) inside a single XML tag.
fn xml_attr(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        let mut from = 0;
        while let Some(rel) = tag[from..].find(&needle) {
            let at = from + rel;
            // Attribute name must start at a word boundary.
            if at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace() {
                let start = at + needle.len();
                if let Some(end) = tag[start..].find(quote) {
                    return Some(unescape_xml_entities(&tag[start..start + end]));
                }
            }
            from = at + needle.len();
        }
    }
    None
}

/// First `<name ...>` tag (the whole tag text) inside `xml`.
fn xml_tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("<{name}");
    let mut from = 0;
    while let Some(rel) = xml[from..].find(&needle) {
        let at = from + rel;
        let after = &xml[at + needle.len()..];
        match after.chars().next() {
            Some('>') | Some('/') => {
                let end = xml[at..].find('>')?;
                return Some(&xml[at..at + end + 1]);
            }
            Some(c) if c.is_ascii_whitespace() => {
                let end = xml[at..].find('>')?;
                return Some(&xml[at..at + end + 1]);
            }
            _ => from = at + needle.len(),
        }
    }
    None
}

/// `w:val` of the first `<name .../>` element, e.g. `<w:jc w:val="center"/>`.
fn xml_val(xml: &str, name: &str) -> Option<String> {
    xml_tag(xml, name).and_then(|tag| xml_attr(tag, "w:val"))
}

/// True when `<name/>` or `<name w:val="true|1|on"/>` is present and on.
/// `<w:b w:val="false"/>` counts as off.
fn xml_flag(xml: &str, name: &str) -> bool {
    match xml_tag(xml, name) {
        None => false,
        Some(tag) => match xml_attr(tag, "w:val") {
            None => true,
            Some(v) => !matches!(v.as_str(), "false" | "0" | "off" | "none"),
        },
    }
}

/// Inner XML of the first `<name>...</name>` (non-nested elements only).
fn xml_inner<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut from = 0;
    while let Some(rel) = xml[from..].find(&open) {
        let at = from + rel;
        let after = &xml[at + open.len()..];
        match after.chars().next() {
            Some('>') => {
                let start = at + open.len() + 1;
                let end = xml[start..].find(&close)?;
                return Some(&xml[start..start + end]);
            }
            Some(c) if c.is_ascii_whitespace() => {
                let gt = xml[at..].find('>')?;
                if xml[at..at + gt].ends_with('/') {
                    return Some("");
                }
                let start = at + gt + 1;
                let end = xml[start..].find(&close)?;
                return Some(&xml[start..start + end]);
            }
            _ => from = at + open.len(),
        }
    }
    None
}

/// Split `xml` into top-level `<name>...</name>` blocks, counting nesting
/// so a table inside a table cell stays inside its parent block.
fn xml_blocks<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut blocks = Vec::new();
    let mut rest = xml;
    while let Some(rel) = rest.find(&open) {
        let at = rel;
        let after = &rest[at + open.len()..];
        match after.chars().next() {
            Some('>') | Some('/') => {}
            Some(c) if c.is_ascii_whitespace() => {}
            _ => {
                rest = &rest[at + open.len()..];
                continue;
            }
        }
        // Self-closing element: an empty block.
        if let Some(gt) = rest[at..].find('>')
            && rest[at..at + gt].ends_with('/')
        {
            blocks.push(&rest[at..at + gt + 1]);
            rest = &rest[at + gt + 1..];
            continue;
        }
        let mut depth = 0usize;
        let mut scan = at;
        let mut end = None;
        while scan < rest.len() {
            let next_open = rest[scan..].find(&open).map(|r| scan + r);
            let next_close = rest[scan..].find(&close).map(|r| scan + r);
            match (next_open, next_close) {
                (Some(o), Some(c)) if o < c => {
                    // Only count real element starts, not <w:pPr> for <w:p>.
                    let after_o = &rest[o + open.len()..];
                    let real = matches!(after_o.chars().next(), Some('>') | Some('/'))
                        || after_o
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_whitespace());
                    if real {
                        depth += 1;
                    }
                    scan = o + open.len();
                }
                (_, Some(c)) => {
                    depth = depth.saturating_sub(1);
                    scan = c + close.len();
                    if depth == 0 {
                        end = Some(scan);
                        break;
                    }
                }
                _ => break,
            }
        }
        match end {
            Some(e) => {
                blocks.push(&rest[at..e]);
                rest = &rest[e..];
            }
            None => break,
        }
        if blocks.len() >= MAX_DOCX_BLOCKS {
            break;
        }
    }
    blocks
}

#[derive(Clone, Copy)]
struct LineLayout {
    align: DocxAlign,
    rtl: bool,
    justify: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DocxAlign {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Debug)]
struct DocxWord {
    text: String,
    bold: bool,
    italic: bool,
    size: f32,
    color: Option<(f32, f32, f32)>,
}

#[derive(Clone, Debug)]
struct DocxImageRef {
    rel_id: String,
    /// Display size in points from wp:extent, when present.
    size_pt: Option<(f32, f32)>,
}

#[derive(Clone, Debug, Default)]
struct DocxParagraph {
    words: Vec<DocxWord>,
    images: Vec<DocxImageRef>,
    align: Option<DocxAlign>,
    rtl: bool,
    heading: Option<u8>,
    list: Option<(u32, u8)>, // (numId, level)
    indent_left: f32,
    indent_right: f32,
    first_line_indent: f32,
    space_before: f32,
    space_after: f32,
    line_spacing: f32, // multiplier, 1.0 = single
    page_break_before: bool,
}

#[derive(Clone, Debug)]
struct DocxCell {
    paragraphs: Vec<DocxParagraph>,
    grid_span: usize,
    shade: Option<(f32, f32, f32)>,
}

#[derive(Clone, Debug)]
struct DocxTable {
    col_widths_pt: Vec<f32>,
    rows: Vec<Vec<DocxCell>>,
    rtl: bool,
}

#[derive(Clone, Debug)]
enum DocxBlock {
    Paragraph(DocxParagraph),
    Table(DocxTable),
}

#[derive(Clone, Default, Debug)]
struct DocxStyle {
    based_on: Option<String>,
    heading: Option<u8>,
    align: Option<DocxAlign>,
    rtl: bool,
    bold: bool,
    italic: bool,
    size: Option<f32>,
    list_num_id: Option<u32>,
    list_level: u8,
}

fn parse_hex_color(val: &str) -> Option<(f32, f32, f32)> {
    let v = val.trim().trim_start_matches('#');
    if v.len() != 6 || v.eq_ignore_ascii_case("auto") {
        return None;
    }
    let r = u8::from_str_radix(&v[0..2], 16).ok()?;
    let g = u8::from_str_radix(&v[2..4], 16).ok()?;
    let b = u8::from_str_radix(&v[4..6], 16).ok()?;
    Some((r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0))
}

fn heading_level_from_name(name: &str) -> Option<u8> {
    let lower = name.to_ascii_lowercase().replace([' ', '-', '_'], "");
    if lower == "title" {
        return Some(1);
    }
    let rest = lower.strip_prefix("heading")?;
    rest.parse::<u8>().ok().filter(|n| (1..=6).contains(n))
}

fn parse_docx_styles(xml: &str) -> std::collections::HashMap<String, DocxStyle> {
    let mut styles = std::collections::HashMap::new();
    for block in xml_blocks(xml, "w:style") {
        let Some(open_tag) = xml_tag(block, "w:style") else {
            continue;
        };
        let Some(style_id) = xml_attr(open_tag, "w:styleId") else {
            continue;
        };
        let name = xml_val(block, "w:name").unwrap_or_default();
        let heading = heading_level_from_name(&name)
            .or_else(|| heading_level_from_name(&style_id))
            .or_else(|| {
                xml_inner(block, "w:pPr")
                    .and_then(|ppr| xml_val(ppr, "w:outlineLvl"))
                    .and_then(|v| v.parse::<u8>().ok())
                    .map(|lvl| lvl + 1)
                    .filter(|n| (1..=6).contains(n))
            });
        let ppr = xml_inner(block, "w:pPr").unwrap_or("");
        let rpr = xml_inner(block, "w:rPr").unwrap_or("");
        let num_pr = xml_inner(ppr, "w:numPr").unwrap_or("");
        styles.insert(
            style_id,
            DocxStyle {
                based_on: xml_val(block, "w:basedOn"),
                heading,
                align: parse_jc(ppr),
                rtl: xml_flag(ppr, "w:bidi"),
                bold: xml_flag(rpr, "w:b"),
                italic: xml_flag(rpr, "w:i"),
                size: xml_val(rpr, "w:sz")
                    .and_then(|v| v.parse::<f32>().ok())
                    .map(|half| half / 2.0),
                list_num_id: xml_val(num_pr, "w:numId").and_then(|v| v.parse().ok()),
                list_level: xml_val(num_pr, "w:ilvl")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
            },
        );
    }
    styles
}

fn parse_jc(ppr: &str) -> Option<DocxAlign> {
    match xml_val(ppr, "w:jc")?.as_str() {
        "center" => Some(DocxAlign::Center),
        "right" | "end" => Some(DocxAlign::Right),
        "both" | "distribute" => Some(DocxAlign::Justify),
        "left" | "start" => Some(DocxAlign::Left),
        _ => None,
    }
}

/// numbering.xml: numId -> level -> (format, level text template).
type DocxNumbering =
    std::collections::HashMap<u32, std::collections::HashMap<u8, (String, String)>>;

fn parse_docx_numbering(xml: &str) -> DocxNumbering {
    let mut abstracts: std::collections::HashMap<
        u32,
        std::collections::HashMap<u8, (String, String)>,
    > = std::collections::HashMap::new();
    for block in xml_blocks(xml, "w:abstractNum") {
        let Some(tag) = xml_tag(block, "w:abstractNum") else {
            continue;
        };
        let Some(abs_id) = xml_attr(tag, "w:abstractNumId").and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        let mut levels = std::collections::HashMap::new();
        for lvl in xml_blocks(block, "w:lvl") {
            let Some(lvl_tag) = xml_tag(lvl, "w:lvl") else {
                continue;
            };
            let level = xml_attr(lvl_tag, "w:ilvl")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(0);
            let fmt = xml_val(lvl, "w:numFmt").unwrap_or_else(|| "bullet".into());
            let text = xml_val(lvl, "w:lvlText").unwrap_or_default();
            levels.insert(level, (fmt, text));
        }
        abstracts.insert(abs_id, levels);
    }
    let mut numbering = DocxNumbering::new();
    for block in xml_blocks(xml, "w:num") {
        // <w:num> blocks also match inside abstractNum level overrides only
        // when they carry w:numId; abstractNum itself has no such attribute.
        let Some(tag) = xml_tag(block, "w:num") else {
            continue;
        };
        let Some(num_id) = xml_attr(tag, "w:numId").and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        if let Some(abs_id) = xml_val(block, "w:abstractNumId").and_then(|v| v.parse::<u32>().ok())
            && let Some(levels) = abstracts.get(&abs_id)
        {
            numbering.insert(num_id, levels.clone());
        }
    }
    numbering
}

/// document.xml.rels: relationship id -> normalised zip path (word/media/...).
fn parse_docx_rels(xml: &str) -> std::collections::HashMap<String, String> {
    let mut rels = std::collections::HashMap::new();
    let mut rest = xml;
    while let Some(tag) = xml_tag(rest, "Relationship") {
        if let (Some(id), Some(target)) = (xml_attr(tag, "Id"), xml_attr(tag, "Target")) {
            let path = if let Some(stripped) = target.strip_prefix('/') {
                stripped.to_string()
            } else if target.starts_with("word/") {
                target.clone()
            } else {
                format!("word/{target}")
            };
            rels.insert(id, path.replace('\\', "/"));
        }
        let Some(at) = rest.find(tag) else { break };
        rest = &rest[at + tag.len()..];
    }
    rels
}

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 20.0,
        2 => 16.5,
        3 => 14.0,
        4 => 12.5,
        5 => 11.5,
        _ => 11.0,
    }
}

fn resolve_style<'a>(
    styles: &'a std::collections::HashMap<String, DocxStyle>,
    style_id: Option<&str>,
) -> Vec<&'a DocxStyle> {
    // Style chain from the paragraph style up through basedOn parents.
    let mut chain = Vec::new();
    let mut current = style_id;
    for _ in 0..8 {
        let Some(id) = current else { break };
        let Some(style) = styles.get(id) else { break };
        chain.push(style);
        current = style.based_on.as_deref();
    }
    chain
}

fn parse_docx_paragraph(
    block: &str,
    styles: &std::collections::HashMap<String, DocxStyle>,
) -> DocxParagraph {
    let ppr = xml_inner(block, "w:pPr").unwrap_or("");
    let style_id = xml_val(ppr, "w:pStyle");
    let chain = resolve_style(styles, style_id.as_deref());
    let heading = chain
        .iter()
        .find_map(|s| s.heading)
        .or_else(|| style_id.as_deref().and_then(heading_level_from_name));
    let style_bold = chain.iter().any(|s| s.bold);
    let style_italic = chain.iter().any(|s| s.italic);
    let style_size = chain.iter().find_map(|s| s.size);
    let num_pr = xml_inner(ppr, "w:numPr").unwrap_or("");
    let list = xml_val(num_pr, "w:numId")
        .and_then(|v| v.parse::<u32>().ok())
        .map(|num_id| {
            (
                num_id,
                xml_val(num_pr, "w:ilvl")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
            )
        })
        .or_else(|| {
            chain
                .iter()
                .find_map(|s| s.list_num_id.map(|n| (n, s.list_level)))
        })
        .filter(|(num_id, _)| *num_id != 0);
    let ind_tag = xml_tag(ppr, "w:ind");
    let twips = |name: &str| -> f32 {
        ind_tag
            .and_then(|tag| xml_attr(tag, name))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|t| t / 20.0)
            .unwrap_or(0.0)
    };
    let spacing_tag = xml_tag(ppr, "w:spacing");
    let spacing = |name: &str| -> f32 {
        spacing_tag
            .and_then(|tag| xml_attr(tag, name))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|t| t / 20.0)
            .unwrap_or(0.0)
    };
    let line_spacing = spacing_tag
        .and_then(|tag| xml_attr(tag, "w:line"))
        .and_then(|v| v.parse::<f32>().ok())
        .map(|line| (line / 240.0).clamp(0.8, 3.0))
        .unwrap_or(1.0);

    let default_size = heading.map(heading_size).unwrap_or(10.5);
    let mut words: Vec<DocxWord> = Vec::new();
    let mut images: Vec<DocxImageRef> = Vec::new();
    for run in xml_blocks(block, "w:r") {
        let rpr = xml_inner(run, "w:rPr").unwrap_or("");
        let bold = heading.is_some() || style_bold || xml_flag(rpr, "w:b");
        let italic = style_italic || xml_flag(rpr, "w:i");
        let size = xml_val(rpr, "w:sz")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|half| half / 2.0)
            .or(style_size)
            .unwrap_or(default_size)
            .clamp(5.0, 72.0);
        let color = xml_val(rpr, "w:color").and_then(|v| parse_hex_color(&v));
        // Embedded image(s) in this run.
        let mut run_rest = run;
        while let Some(blip) = xml_tag(run_rest, "a:blip") {
            if let Some(rel_id) = xml_attr(blip, "r:embed") {
                let size_pt = xml_tag(run, "wp:extent").and_then(|ext| {
                    let cx = xml_attr(ext, "cx")?.parse::<f32>().ok()?;
                    let cy = xml_attr(ext, "cy")?.parse::<f32>().ok()?;
                    // EMU -> points (12700 EMU per point).
                    Some((cx / 12700.0, cy / 12700.0))
                });
                images.push(DocxImageRef { rel_id, size_pt });
            }
            let Some(at) = run_rest.find(blip) else { break };
            run_rest = &run_rest[at + blip.len()..];
        }
        // Text pieces in document order (w:t, tabs and breaks as spaces).
        let mut cursor = run;
        loop {
            let t_at = cursor.find("<w:t");
            let tab_at = cursor.find("<w:tab");
            let br_at = cursor.find("<w:br").or_else(|| cursor.find("<w:cr"));
            let next = [t_at, tab_at, br_at].into_iter().flatten().min();
            let Some(at) = next else { break };
            if Some(at) == t_at {
                let after = &cursor[at + 4..];
                match after.chars().next() {
                    Some(c) if c == '>' || c.is_ascii_whitespace() => {
                        let Some(gt) = cursor[at..].find('>') else {
                            break;
                        };
                        let start = at + gt + 1;
                        let Some(end_rel) = cursor[start..].find("</w:t>") else {
                            break;
                        };
                        let text = unescape_xml_entities(&cursor[start..start + end_rel]);
                        for word in text.split_whitespace() {
                            words.push(DocxWord {
                                text: word.to_string(),
                                bold,
                                italic,
                                size,
                                color,
                            });
                        }
                        cursor = &cursor[start + end_rel + 6..];
                    }
                    _ => cursor = &cursor[at + 4..],
                }
            } else {
                cursor = &cursor[at + 6..];
            }
        }
    }

    let text_joined: String = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let rtl = xml_flag(ppr, "w:bidi")
        || chain.iter().any(|s| s.rtl)
        || crate::rtl::is_rtl_dominant(&text_joined);
    DocxParagraph {
        words,
        images,
        align: parse_jc(ppr).or_else(|| chain.iter().find_map(|s| s.align)),
        rtl,
        heading,
        list,
        indent_left: twips("w:left").max(twips("w:start")),
        indent_right: twips("w:right").max(twips("w:end")),
        first_line_indent: twips("w:firstLine") - twips("w:hanging"),
        space_before: spacing("w:before"),
        space_after: spacing("w:after"),
        line_spacing,
        page_break_before: xml_flag(ppr, "w:pageBreakBefore"),
    }
}

fn parse_docx_table(
    block: &str,
    styles: &std::collections::HashMap<String, DocxStyle>,
) -> DocxTable {
    let tbl_pr = xml_inner(block, "w:tblPr").unwrap_or("");
    let rtl = xml_flag(tbl_pr, "w:bidiVisual");
    let mut col_widths_pt: Vec<f32> = Vec::new();
    if let Some(grid) = xml_inner(block, "w:tblGrid") {
        let mut rest = grid;
        while let Some(tag) = xml_tag(rest, "w:gridCol") {
            if let Some(w) = xml_attr(tag, "w:w").and_then(|v| v.parse::<f32>().ok()) {
                col_widths_pt.push((w / 20.0).max(12.0));
            }
            let Some(at) = rest.find(tag) else { break };
            rest = &rest[at + tag.len()..];
        }
    }
    let mut rows: Vec<Vec<DocxCell>> = Vec::new();
    for row_block in xml_blocks(block, "w:tr") {
        let mut cells: Vec<DocxCell> = Vec::new();
        for cell_block in xml_blocks(row_block, "w:tc") {
            let tc_pr = xml_inner(cell_block, "w:tcPr").unwrap_or("");
            let grid_span = xml_val(tc_pr, "w:gridSpan")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 32);
            let shade = xml_tag(tc_pr, "w:shd")
                .and_then(|tag| xml_attr(tag, "w:fill"))
                .and_then(|v| parse_hex_color(&v));
            let paragraphs = xml_blocks(cell_block, "w:p")
                .into_iter()
                .map(|p| parse_docx_paragraph(p, styles))
                .collect();
            cells.push(DocxCell {
                paragraphs,
                grid_span,
                shade,
            });
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    if col_widths_pt.is_empty() {
        let cols = rows
            .iter()
            .map(|r| r.iter().map(|c| c.grid_span).sum::<usize>())
            .max()
            .unwrap_or(1)
            .max(1);
        col_widths_pt = vec![483.0 / cols as f32; cols];
    }
    DocxTable {
        col_widths_pt,
        rows,
        rtl,
    }
}

/// Top-level blocks of the document body, in order.
fn parse_docx_blocks(
    xml: &str,
    styles: &std::collections::HashMap<String, DocxStyle>,
) -> Vec<DocxBlock> {
    // Walk the body once, taking whichever of <w:p> / <w:tbl> comes first.
    let mut blocks = Vec::new();
    let mut rest = xml;
    while blocks.len() < MAX_DOCX_BLOCKS {
        let p_at = find_element_start(rest, "w:p");
        let tbl_at = find_element_start(rest, "w:tbl");
        match (p_at, tbl_at) {
            (Some(p), Some(t)) if t < p => {
                let Some(block) = xml_blocks(&rest[t..], "w:tbl").into_iter().next() else {
                    break;
                };
                let len = block.len();
                blocks.push(DocxBlock::Table(parse_docx_table(block, styles)));
                rest = &rest[t + len..];
            }
            (Some(p), _) => {
                let Some(block) = xml_blocks(&rest[p..], "w:p").into_iter().next() else {
                    break;
                };
                let len = block.len();
                blocks.push(DocxBlock::Paragraph(parse_docx_paragraph(block, styles)));
                rest = &rest[p + len..];
            }
            (None, Some(t)) => {
                let Some(block) = xml_blocks(&rest[t..], "w:tbl").into_iter().next() else {
                    break;
                };
                let len = block.len();
                blocks.push(DocxBlock::Table(parse_docx_table(block, styles)));
                rest = &rest[t + len..];
            }
            (None, None) => break,
        }
    }
    blocks
}

fn find_element_start(xml: &str, name: &str) -> Option<usize> {
    let needle = format!("<{name}");
    let mut from = 0;
    while let Some(rel) = xml[from..].find(&needle) {
        let at = from + rel;
        match xml[at + needle.len()..].chars().next() {
            Some('>') | Some('/') => return Some(at),
            Some(c) if c.is_ascii_whitespace() => return Some(at),
            _ => from = at + needle.len(),
        }
    }
    None
}

/// Section page size and margins in points (A4 defaults).
fn parse_docx_section(xml: &str) -> (f32, f32, f32, f32, f32, f32) {
    let (mut w, mut h) = (595.0f32, 842.0f32);
    let (mut top, mut bottom, mut left, mut right) = (56.0f32, 56.0f32, 56.0f32, 56.0f32);
    if let Some(sect) = xml_inner(xml, "w:sectPr") {
        if let Some(tag) = xml_tag(sect, "w:pgSz") {
            if let Some(v) = xml_attr(tag, "w:w").and_then(|v| v.parse::<f32>().ok()) {
                w = (v / 20.0).clamp(200.0, 2000.0);
            }
            if let Some(v) = xml_attr(tag, "w:h").and_then(|v| v.parse::<f32>().ok()) {
                h = (v / 20.0).clamp(200.0, 2000.0);
            }
            if xml_attr(tag, "w:orient").as_deref() == Some("landscape") && w < h {
                std::mem::swap(&mut w, &mut h);
            }
        }
        if let Some(tag) = xml_tag(sect, "w:pgMar") {
            let get = |name: &str, cur: f32| {
                xml_attr(tag, name)
                    .and_then(|v| v.parse::<f32>().ok())
                    .map(|t| (t / 20.0).clamp(18.0, 200.0))
                    .unwrap_or(cur)
            };
            top = get("w:top", top);
            bottom = get("w:bottom", bottom);
            left = get("w:left", left);
            right = get("w:right", right);
        }
    }
    (w, h, top, bottom, left, right)
}

fn format_list_number(fmt: &str, n: u32) -> String {
    match fmt {
        "lowerLetter" => {
            let mut s = String::new();
            let mut v = n.max(1);
            while v > 0 {
                v -= 1;
                s.insert(0, (b'a' + (v % 26) as u8) as char);
                v /= 26;
            }
            s
        }
        "upperLetter" => format_list_number("lowerLetter", n).to_ascii_uppercase(),
        "lowerRoman" | "upperRoman" => {
            let table = [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            let mut v = n.max(1);
            let mut s = String::new();
            for (value, numeral) in table {
                while v >= value {
                    s.push_str(numeral);
                    v -= value;
                }
            }
            if fmt == "upperRoman" {
                s.to_ascii_uppercase()
            } else {
                s
            }
        }
        _ => n.to_string(),
    }
}

/// Helvetica advance width estimate in points (AFM proportions, good
/// enough for wrapping and alignment of WinAnsi text).
fn helvetica_width(text: &str, size: f32, bold: bool) -> f32 {
    let mut units = 0.0f32;
    for ch in text.chars() {
        units += match ch {
            ' ' => 278.0,
            'i' | 'j' | 'l' | 'I' | '|' | '\'' | '.' | ',' | ':' | ';' | '!' => 278.0,
            'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '{' | '}' | '-' => 333.0,
            'm' | 'w' => 833.0,
            'M' | 'W' => 944.0,
            '0'..='9' => 556.0,
            'A'..='Z' => 667.0,
            _ => 556.0,
        };
    }
    units / 1000.0 * size * if bold { 1.02 } else { 1.0 }
}

struct DocxPage {
    ops: Vec<Operation>,
    fonts: std::collections::BTreeMap<String, lopdf::ObjectId>,
    xobjects: std::collections::BTreeMap<String, lopdf::ObjectId>,
}

struct DocxRenderer {
    doc: Document,
    pages_id: lopdf::ObjectId,
    page_w: f32,
    page_h: f32,
    margin_top: f32,
    margin_bottom: f32,
    margin_left: f32,
    margin_right: f32,
    pages: Vec<DocxPage>,
    y: f32,
    base_fonts: std::collections::BTreeMap<String, lopdf::ObjectId>,
    unicode_cache: std::collections::HashMap<
        (String, bool, bool),
        (lopdf::ObjectId, crate::fonts::UnicodeFontFallback),
    >,
    image_cache: std::collections::HashMap<String, Option<(lopdf::ObjectId, u32, u32)>>,
    media: std::collections::HashMap<String, Vec<u8>>,
    rels: std::collections::HashMap<String, String>,
    numbering: DocxNumbering,
    counters: std::collections::HashMap<(u32, u8), u32>,
}

impl DocxRenderer {
    /// An empty document; `page` is width, height, then top, bottom, left and right margins.
    fn with_page(page: (f32, f32, f32, f32, f32, f32)) -> Self {
        let (page_w, page_h, margin_top, margin_bottom, margin_left, margin_right) = page;
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let mut base_fonts = std::collections::BTreeMap::new();
        for (key, base) in [
            ("F1", "Helvetica"),
            ("F2", "Helvetica-Bold"),
            ("F3", "Helvetica-Oblique"),
            ("F4", "Helvetica-BoldOblique"),
        ] {
            let id = doc.add_object(dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => base, "Encoding" => "WinAnsiEncoding",
            });
            base_fonts.insert(key.to_string(), id);
        }

        let mut renderer = Self {
            doc,
            pages_id,
            page_w,
            page_h,
            margin_top,
            margin_bottom,
            margin_left,
            margin_right,
            pages: Vec::new(),
            y: page_h - margin_top,
            base_fonts,
            unicode_cache: std::collections::HashMap::new(),
            image_cache: std::collections::HashMap::new(),
            media: std::collections::HashMap::new(),
            rels: std::collections::HashMap::new(),
            numbering: DocxNumbering::new(),
            counters: std::collections::HashMap::new(),
        };
        renderer.new_page();
        renderer
    }

    fn render_blocks(&mut self, blocks: &[DocxBlock], empty_note: &str) {
        let has_content = blocks.iter().any(|b| match b {
            DocxBlock::Paragraph(p) => !p.words.is_empty() || !p.images.is_empty(),
            DocxBlock::Table(t) => !t.rows.is_empty(),
        });
        if !has_content {
            let empty = DocxParagraph {
                words: empty_note
                    .split_whitespace()
                    .map(|t| DocxWord {
                        text: t.to_string(),
                        bold: false,
                        italic: false,
                        size: 11.0,
                        color: None,
                    })
                    .collect(),
                line_spacing: 1.0,
                ..Default::default()
            };
            self.render_paragraph(&empty);
        } else {
            for block in blocks {
                match block {
                    DocxBlock::Paragraph(para) => self.render_paragraph(para),
                    DocxBlock::Table(table) => self.render_table(table),
                }
            }
        }
    }

    fn content_width(&self) -> f32 {
        self.page_w - self.margin_left - self.margin_right
    }

    fn new_page(&mut self) {
        self.pages.push(DocxPage {
            ops: Vec::new(),
            fonts: self.base_fonts.clone(),
            xobjects: std::collections::BTreeMap::new(),
        });
        self.y = self.page_h - self.margin_top;
    }

    fn ensure_space(&mut self, height: f32) {
        if self.y - height < self.margin_bottom && self.y < self.page_h - self.margin_top - 1.0 {
            self.new_page();
        }
    }

    fn page_mut(&mut self) -> &mut DocxPage {
        if self.pages.is_empty() {
            self.new_page();
        }
        self.pages.last_mut().expect("page exists")
    }

    fn needs_unicode(word: &DocxWord) -> bool {
        crate::edit_in_place::encode_winansi_lines_strict(&word.text).is_none()
            || crate::rtl::has_rtl_chars(&word.text)
    }

    fn word_width(&mut self, word: &DocxWord) -> f32 {
        if Self::needs_unicode(word) {
            match self.unicode_word(word) {
                Ok(width) => width,
                Err(_) => word.text.chars().count() as f32 * word.size * 0.55,
            }
        } else {
            helvetica_width(&word.text, word.size, word.bold)
        }
    }

    /// Build (or reuse) the embedded-font entry for one word; returns its
    /// exact drawn width in points.
    fn unicode_word(&mut self, word: &DocxWord) -> Result<f32> {
        let key = (word.text.clone(), word.bold, word.italic);
        if !self.unicode_cache.contains_key(&key) {
            let font_key = format!("PBDocxUni{}", self.unicode_cache.len());
            let (type0_id, fb) = crate::fonts::build_unicode_fallback_font_obj(
                &mut self.doc,
                &[word.text.as_str()],
                None,
                word.bold,
                word.italic,
                font_key,
            )?;
            self.unicode_cache.insert(key.clone(), (type0_id, fb));
        }
        let (_, fb) = &self.unicode_cache[&key];
        Ok(fb.line_widths_1000.first().copied().unwrap_or(0.0) / 1000.0 * word.size)
    }

    fn draw_word(&mut self, word: &DocxWord, x: f32, baseline: f32) {
        self.draw_phrase(&word.text, word, x, baseline, 0.0);
    }

    /// Draw a run of same-style words as one text object so the spaces
    /// between words are real glyphs and extraction keeps boundaries.
    /// `word_spacing` is extra points per space (justified lines).
    fn draw_phrase(
        &mut self,
        text: &str,
        style: &DocxWord,
        x: f32,
        baseline: f32,
        word_spacing: f32,
    ) {
        let owned;
        let word = if text == style.text {
            style
        } else {
            owned = DocxWord {
                text: text.to_string(),
                ..style.clone()
            };
            &owned
        };
        let (r, g, b) = word.color.unwrap_or((0.1, 0.1, 0.12));
        if Self::needs_unicode(word) {
            let key = (word.text.clone(), word.bold, word.italic);
            if self.unicode_word(word).is_err() {
                return;
            }
            let (type0_id, fb) = self.unicode_cache[&key].clone();
            let font_key = fb.font_key.clone();
            let glyphs: Vec<(u16, f32)> = fb
                .lines
                .first()
                .map(|line| line.iter().map(|sg| (sg.cid, sg.x_offset_1000)).collect())
                .unwrap_or_default();
            let page = self.page_mut();
            page.fonts.insert(font_key.clone(), type0_id);
            page.ops.push(Operation::new("BT", vec![]));
            page.ops
                .push(Operation::new("rg", vec![r.into(), g.into(), b.into()]));
            page.ops.push(Operation::new(
                "Tf",
                vec![Object::Name(font_key.into_bytes()), word.size.into()],
            ));
            for (cid, x_off) in glyphs {
                let gx = x + x_off / 1000.0 * word.size;
                page.ops.push(Operation::new(
                    "Tm",
                    vec![
                        1.0.into(),
                        0.0.into(),
                        0.0.into(),
                        1.0.into(),
                        gx.into(),
                        baseline.into(),
                    ],
                ));
                page.ops.push(Operation::new(
                    "Tj",
                    vec![Object::String(
                        cid.to_be_bytes().to_vec(),
                        lopdf::StringFormat::Hexadecimal,
                    )],
                ));
            }
            page.ops.push(Operation::new("ET", vec![]));
        } else {
            let font_key = match (word.bold, word.italic) {
                (true, true) => "F4",
                (true, false) => "F2",
                (false, true) => "F3",
                (false, false) => "F1",
            };
            let page = self.page_mut();
            page.ops.push(Operation::new("BT", vec![]));
            page.ops
                .push(Operation::new("rg", vec![r.into(), g.into(), b.into()]));
            page.ops.push(Operation::new(
                "Tf",
                vec![font_key.into(), word.size.into()],
            ));
            if word_spacing > 0.0 {
                page.ops
                    .push(Operation::new("Tw", vec![word_spacing.into()]));
            }
            page.ops.push(Operation::new(
                "Tm",
                vec![
                    1.0.into(),
                    0.0.into(),
                    0.0.into(),
                    1.0.into(),
                    x.into(),
                    baseline.into(),
                ],
            ));
            page.ops
                .push(Operation::new("Tj", vec![winansi(word.text.clone())]));
            page.ops.push(Operation::new("ET", vec![]));
        }
    }

    /// Wrap words into visual lines for `width`. RTL paragraphs reverse
    /// each line's word order so the first logical word sits at the right.
    fn wrap_words(
        &mut self,
        words: &[DocxWord],
        width: f32,
        rtl: bool,
        first_width: f32,
    ) -> Vec<Vec<(DocxWord, f32)>> {
        let mut lines: Vec<Vec<(DocxWord, f32)>> = Vec::new();
        let mut line: Vec<(DocxWord, f32)> = Vec::new();
        let mut line_w = 0.0f32;
        let mut avail = first_width.max(40.0);
        for word in words {
            let w = self.word_width(word);
            let space = if line.is_empty() {
                0.0
            } else {
                word.size * 0.28
            };
            if !line.is_empty() && line_w + space + w > avail {
                lines.push(std::mem::take(&mut line));
                line_w = 0.0;
                avail = width.max(40.0);
            }
            let space = if line.is_empty() {
                0.0
            } else {
                word.size * 0.28
            };
            line_w += space + w;
            line.push((word.clone(), w));
        }
        if !line.is_empty() || lines.is_empty() {
            lines.push(line);
        }
        if rtl {
            for line in &mut lines {
                line.reverse();
            }
        }
        lines
    }

    /// Draw one wrapped line inside [x, x+width] at `baseline`.
    fn draw_line(
        &mut self,
        line: &[(DocxWord, f32)],
        x: f32,
        width: f32,
        baseline: f32,
        layout: LineLayout,
    ) {
        if line.is_empty() {
            return;
        }
        let LineLayout {
            align,
            rtl,
            justify,
        } = layout;
        let spaces: f32 = line.iter().skip(1).map(|(w, _)| w.size * 0.28).sum();
        let total: f32 = line.iter().map(|(_, w)| *w).sum::<f32>() + spaces;
        let extra = (width - total).max(0.0);
        let gap_extra = if justify && align == DocxAlign::Justify && line.len() > 1 {
            extra / (line.len() - 1) as f32
        } else {
            0.0
        };
        let mut cx = match align {
            DocxAlign::Center => x + extra / 2.0,
            DocxAlign::Right => x + extra,
            DocxAlign::Left => x,
            DocxAlign::Justify => {
                if justify {
                    x
                } else if rtl {
                    x + extra
                } else {
                    x
                }
            }
        };
        // Group consecutive same-style words into one phrase per text
        // object; justified spacing rides on the Tw operator (WinAnsi)
        // or on the gap between phrases.
        let mut i = 0;
        while i < line.len() {
            let (first, _) = &line[i];
            let mut j = i + 1;
            while j < line.len() {
                let (w, _) = &line[j];
                if w.bold == first.bold
                    && w.italic == first.italic
                    && (w.size - first.size).abs() < 0.01
                    && w.color == first.color
                    && Self::needs_unicode(w) == Self::needs_unicode(first)
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if i > 0 {
                cx += first.size * 0.28 + gap_extra;
            }
            let phrase: Vec<&str> = line[i..j].iter().map(|(w, _)| w.text.as_str()).collect();
            let phrase_text = phrase.join(" ");
            let seg_spaces = (j - i - 1) as f32;
            let tw = if gap_extra > 0.0 && !Self::needs_unicode(first) {
                gap_extra
            } else {
                0.0
            };
            self.draw_phrase(&phrase_text, first, cx, baseline, tw);
            let seg_w: f32 = line[i..j].iter().map(|(_, w)| *w).sum::<f32>()
                + seg_spaces * first.size * 0.28
                + if tw > 0.0 {
                    seg_spaces * gap_extra
                } else {
                    0.0
                };
            cx += seg_w;
            i = j;
        }
    }

    fn list_marker(&mut self, num_id: u32, level: u8, size: f32) -> DocxWord {
        let (fmt, template) = self
            .numbering
            .get(&num_id)
            .and_then(|levels| levels.get(&level).or_else(|| levels.get(&0)))
            .cloned()
            .unwrap_or_else(|| ("bullet".into(), String::new()));
        let text = if fmt == "bullet" || fmt == "none" {
            if template.trim().is_empty() {
                "\u{2022}".to_string()
            } else {
                template.clone()
            }
        } else {
            let n = {
                let counter = self.counters.entry((num_id, level)).or_insert(0);
                *counter += 1;
                *counter
            };
            // Restart deeper levels under this one.
            self.counters
                .retain(|(id, lvl), _| !(*id == num_id && *lvl > level));
            if template.contains('%') {
                let mut out = template.clone();
                for lvl in 0..=level {
                    let value = if lvl == level {
                        n
                    } else {
                        *self.counters.get(&(num_id, lvl)).unwrap_or(&1)
                    };
                    out = out.replace(&format!("%{}", lvl + 1), &format_list_number(&fmt, value));
                }
                out
            } else {
                format!("{}.", format_list_number(&fmt, n))
            }
        };
        DocxWord {
            text,
            bold: false,
            italic: false,
            size,
            color: None,
        }
    }

    fn render_paragraph(&mut self, para: &DocxParagraph) {
        if para.page_break_before && self.y < self.page_h - self.margin_top - 1.0 {
            self.new_page();
        }
        let size = para
            .words
            .first()
            .map(|w| w.size)
            .unwrap_or_else(|| para.heading.map(heading_size).unwrap_or(10.5));
        let leading = size * 1.42 * para.line_spacing;
        let space_before = if para.heading.is_some() && para.space_before == 0.0 {
            size * 0.7
        } else {
            para.space_before
        };
        let space_after = if para.space_after == 0.0 {
            size * 0.55
        } else {
            para.space_after
        };
        self.y -= space_before;

        if !para.words.is_empty() {
            let list_indent = para
                .list
                .map(|(_, level)| 18.0 + level as f32 * 18.0)
                .unwrap_or(0.0);
            let x0 = self.margin_left + para.indent_left + list_indent;
            let width = (self.content_width() - para.indent_left - para.indent_right - list_indent)
                .max(60.0);
            let first_width = (width - para.first_line_indent).max(60.0);
            let align = para.align.unwrap_or(if para.rtl {
                DocxAlign::Right
            } else {
                DocxAlign::Left
            });
            let lines = self.wrap_words(&para.words, width, para.rtl, first_width);
            let marker = para
                .list
                .map(|(num_id, level)| self.list_marker(num_id, level, size));
            let line_count = lines.len();
            for (i, line) in lines.into_iter().enumerate() {
                self.ensure_space(leading);
                let baseline = self.y - size;
                let line_x = if i == 0 {
                    x0 + para.first_line_indent.max(0.0)
                } else {
                    x0
                };
                let line_width = if i == 0 { first_width } else { width };
                if i == 0
                    && let Some(marker) = &marker
                {
                    let mw = self.word_width(marker);
                    let marker_x = if para.rtl {
                        x0 + width + 4.0
                    } else {
                        (x0 - mw - 6.0).max(self.margin_left)
                    };
                    self.draw_word(marker, marker_x, baseline);
                }
                self.draw_line(
                    &line,
                    line_x,
                    line_width,
                    baseline,
                    LineLayout {
                        align,
                        rtl: para.rtl,
                        justify: i + 1 < line_count,
                    },
                );
                self.y -= leading;
            }
        }

        for image in &para.images {
            self.render_image(image, para.align, para.rtl);
        }
        self.y -= space_after;
    }

    fn image_object(&mut self, rel_id: &str) -> Option<(lopdf::ObjectId, u32, u32)> {
        let path = self.rels.get(rel_id)?.clone();
        if let Some(cached) = self.image_cache.get(&path) {
            return *cached;
        }
        let result = (|| {
            let bytes = self.media.get(&path)?;
            let dyn_img = image::ImageReader::new(std::io::Cursor::new(bytes.clone()))
                .with_guessed_format()
                .ok()?
                .decode()
                .ok()?;
            let rgb = dyn_img.to_rgb8();
            let (w_px, h_px) = (rgb.width(), rgb.height());
            let mut jpeg_bytes = Vec::new();
            let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, 88);
            enc.encode(&rgb, w_px, h_px, ColorType::Rgb8.into()).ok()?;
            let img_dict = dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w_px as i64,
                "Height" => h_px as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            };
            let img_id = self.doc.add_object(Stream::new(img_dict, jpeg_bytes));
            Some((img_id, w_px, h_px))
        })();
        self.image_cache.insert(path, result);
        result
    }

    fn render_image(&mut self, image: &DocxImageRef, align: Option<DocxAlign>, rtl: bool) {
        let Some((img_id, w_px, h_px)) = self.image_object(&image.rel_id) else {
            return;
        };
        let max_w = self.content_width();
        let (mut draw_w, mut draw_h) = image
            .size_pt
            .unwrap_or((w_px as f32 * 0.75, h_px as f32 * 0.75));
        if draw_w > max_w {
            draw_h *= max_w / draw_w;
            draw_w = max_w;
        }
        let max_h = self.page_h - self.margin_top - self.margin_bottom;
        if draw_h > max_h {
            draw_w *= max_h / draw_h;
            draw_h = max_h;
        }
        self.ensure_space(draw_h + 6.0);
        let x = match align {
            Some(DocxAlign::Center) => self.margin_left + (max_w - draw_w) / 2.0,
            Some(DocxAlign::Right) => self.margin_left + max_w - draw_w,
            _ if rtl => self.margin_left + max_w - draw_w,
            _ => self.margin_left,
        };
        let bottom = self.y - draw_h;
        let img_name = format!("Im{}", img_id.0);
        let page = self.page_mut();
        page.xobjects.insert(img_name.clone(), img_id);
        page.ops.push(Operation::new("q", vec![]));
        page.ops.push(Operation::new(
            "cm",
            vec![
                draw_w.into(),
                0.into(),
                0.into(),
                draw_h.into(),
                x.into(),
                bottom.into(),
            ],
        ));
        page.ops.push(Operation::new(
            "Do",
            vec![Object::Name(img_name.into_bytes())],
        ));
        page.ops.push(Operation::new("Q", vec![]));
        self.y = bottom - 6.0;
    }

    fn render_table(&mut self, table: &DocxTable) {
        if table.rows.is_empty() {
            return;
        }
        let total: f32 = table.col_widths_pt.iter().sum();
        let avail = self.content_width();
        let scale = if total > 0.0 { avail / total } else { 1.0 };
        let mut col_widths: Vec<f32> = table
            .col_widths_pt
            .iter()
            .map(|w| (w * scale).max(24.0))
            .collect();
        // Re-normalise after the minimum-width clamp.
        let sum: f32 = col_widths.iter().sum();
        if sum > avail {
            for w in &mut col_widths {
                *w *= avail / sum;
            }
        }
        let x_start = self.margin_left;
        self.y -= 4.0;

        for row in &table.rows {
            // Lay out every cell first so the row height is known.
            struct CellLine {
                words: Vec<(DocxWord, f32)>,
                layout: LineLayout,
                size: f32,
                leading: f32,
            }
            struct CellLayout {
                x: f32,
                width: f32,
                shade: Option<(f32, f32, f32)>,
                lines: Vec<CellLine>,
            }
            let mut layouts: Vec<CellLayout> = Vec::new();
            let mut col = 0usize;
            let mut row_height = 0.0f32;
            for cell in row {
                let span = cell
                    .grid_span
                    .min(col_widths.len().saturating_sub(col).max(1));
                let width: f32 = col_widths
                    .iter()
                    .skip(col)
                    .take(span)
                    .sum::<f32>()
                    .max(24.0);
                let offset: f32 = col_widths.iter().take(col).sum();
                // bidiVisual tables lay the first column at the right.
                let x = if table.rtl {
                    x_start + avail - offset - width
                } else {
                    x_start + offset
                };
                col += span;
                let inner = (width - 10.0).max(30.0);
                let mut lines = Vec::new();
                let mut cell_height = 8.0f32;
                for para in &cell.paragraphs {
                    if para.words.is_empty() {
                        continue;
                    }
                    let size = para.words.first().map(|w| w.size).unwrap_or(10.5);
                    let leading = size * 1.35 * para.line_spacing;
                    let align = para.align.unwrap_or(if para.rtl {
                        DocxAlign::Right
                    } else {
                        DocxAlign::Left
                    });
                    let wrapped = self.wrap_words(&para.words, inner, para.rtl, inner);
                    let count = wrapped.len();
                    for (i, line) in wrapped.into_iter().enumerate() {
                        cell_height += leading;
                        lines.push(CellLine {
                            words: line,
                            layout: LineLayout {
                                align,
                                rtl: para.rtl,
                                justify: i + 1 < count,
                            },
                            size,
                            leading,
                        });
                    }
                }
                row_height = row_height.max(cell_height.max(18.0));
                layouts.push(CellLayout {
                    x,
                    width,
                    shade: cell.shade,
                    lines,
                });
            }
            self.ensure_space(row_height);
            let row_top = self.y;
            let row_bottom = row_top - row_height;
            for layout in &layouts {
                if let Some((r, g, b)) = layout.shade {
                    let page = self.page_mut();
                    page.ops
                        .push(Operation::new("rg", vec![r.into(), g.into(), b.into()]));
                    page.ops.push(Operation::new(
                        "re",
                        vec![
                            layout.x.into(),
                            row_bottom.into(),
                            layout.width.into(),
                            row_height.into(),
                        ],
                    ));
                    page.ops.push(Operation::new("f", vec![]));
                }
                let page = self.page_mut();
                page.ops.push(Operation::new(
                    "RG",
                    vec![0.45.into(), 0.47.into(), 0.52.into()],
                ));
                page.ops.push(Operation::new("w", vec![0.6.into()]));
                page.ops.push(Operation::new(
                    "re",
                    vec![
                        layout.x.into(),
                        row_bottom.into(),
                        layout.width.into(),
                        row_height.into(),
                    ],
                ));
                page.ops.push(Operation::new("S", vec![]));
            }
            for layout in layouts {
                let mut cy = row_top - 4.0;
                for cell_line in &layout.lines {
                    let baseline = cy - cell_line.size;
                    self.draw_line(
                        &cell_line.words,
                        layout.x + 5.0,
                        (layout.width - 10.0).max(30.0),
                        baseline,
                        cell_line.layout,
                    );
                    cy -= cell_line.leading;
                }
            }
            self.y = row_bottom;
        }
        self.y -= 8.0;
    }

    fn finish(mut self, input: &Path, output: &Path) -> Result<u32> {
        if self.pages.is_empty() {
            self.new_page();
        }
        let page_count = self.pages.len() as u32;
        let mut kids = Vec::with_capacity(self.pages.len());
        for page in self.pages {
            let content = Content {
                operations: page.ops,
            };
            let content_id = self
                .doc
                .add_object(Stream::new(dictionary! {}, content.encode()?));
            let mut font_dict = lopdf::Dictionary::new();
            for (name, id) in page.fonts {
                font_dict.set(name.as_bytes(), Object::Reference(id));
            }
            let mut resources = dictionary! { "Font" => font_dict };
            if !page.xobjects.is_empty() {
                let mut xo = lopdf::Dictionary::new();
                for (name, id) in page.xobjects {
                    xo.set(name.as_bytes(), Object::Reference(id));
                }
                resources.set("XObject", xo);
            }
            let page_id = self.doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => self.pages_id,
                "MediaBox" => vec![0.into(), 0.into(), self.page_w.into(), self.page_h.into()],
                "Resources" => resources,
                "Contents" => content_id,
            });
            kids.push(Object::Reference(page_id));
        }
        self.doc.objects.insert(
            self.pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => page_count as i64,
                "Kids" => kids,
            }),
        );
        let title = input
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Word Document".to_string());
        let title_obj = if title.is_ascii() {
            lopdf::text_string(&title)
        } else {
            let mut bytes = Vec::with_capacity(2 + title.len() * 2);
            bytes.extend_from_slice(&[0xFE, 0xFF]);
            for u in title.encode_utf16() {
                bytes.extend_from_slice(&u.to_be_bytes());
            }
            Object::String(bytes, lopdf::StringFormat::Hexadecimal)
        };
        let info_id = self.doc.add_object(dictionary! {
            "Title" => title_obj,
            "Creator" => Object::string_literal("Paperbat"),
        });
        let catalog_id = self.doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => self.pages_id,
        });
        self.doc.trailer.set("Root", catalog_id);
        self.doc.trailer.set("Info", info_id);
        crate::save_doc_atomic(&mut self.doc, output)?;
        Ok(page_count)
    }
}

fn read_docx_entry(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    cap: u64,
) -> Option<Vec<u8>> {
    use std::io::Read;
    let entry = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry
        .take(cap.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    if (buf.len() as u64) > cap {
        return None;
    }
    Some(buf)
}

/// Convert a Microsoft Word `.docx` document into a multi-page selectable
/// PDF (100% pure Rust). Headings, lists, alignment, RTL paragraphs,
/// simple tables, and embedded images are carried over; everything is
/// read in memory with size caps (zero disk extraction).
pub fn docx_to_pdf(input: &Path, output: &Path) -> Result<u32> {
    let file = std::fs::File::open(input)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let document_xml = read_docx_entry(&mut archive, "word/document.xml", MAX_DOCX_XML_BYTES)
        .ok_or_else(|| {
            PdfError::InvalidInput("Not a valid .docx archive (missing word/document.xml)".into())
        })?;
    let document_xml = String::from_utf8_lossy(&document_xml).into_owned();
    let styles = read_docx_entry(&mut archive, "word/styles.xml", MAX_DOCX_XML_BYTES)
        .map(|b| parse_docx_styles(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    let numbering = read_docx_entry(&mut archive, "word/numbering.xml", MAX_DOCX_XML_BYTES)
        .map(|b| parse_docx_numbering(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    let rels = read_docx_entry(
        &mut archive,
        "word/_rels/document.xml.rels",
        MAX_DOCX_XML_BYTES,
    )
    .map(|b| parse_docx_rels(&String::from_utf8_lossy(&b)))
    .unwrap_or_default();
    let mut media: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    let media_names: Vec<String> = archive
        .file_names()
        .filter_map(|n| n.ok())
        .filter(|n| n.starts_with("word/media/") && !n.ends_with('/'))
        .map(|n| n.into_owned())
        .collect();
    let mut total_media_bytes: u64 = 0;
    for name in media_names.into_iter().take(256) {
        let remaining = MAX_DOCX_TOTAL_MEDIA_BYTES.saturating_sub(total_media_bytes);
        if remaining == 0 {
            break;
        }
        let cap = MAX_DOCX_MEDIA_BYTES.min(remaining);
        if let Some(bytes) = read_docx_entry(&mut archive, &name, cap) {
            total_media_bytes = total_media_bytes.saturating_add(bytes.len() as u64);
            media.insert(name, bytes);
        }
    }

    let section = parse_docx_section(&document_xml);
    let blocks = parse_docx_blocks(&document_xml, &styles);

    let mut renderer = DocxRenderer::with_page(section);
    renderer.media = media;
    renderer.rels = rels;
    renderer.numbering = numbering;
    renderer.render_blocks(&blocks, "(Empty Word document)");
    renderer.finish(input, output)
}

// ------------------------------------------------------------------ Markdown

/// Largest Markdown file accepted.
const MAX_MARKDOWN_BYTES: u64 = 16 * 1024 * 1024;

/// Collects Markdown events into the blocks that the Word renderer lays out.
#[derive(Default)]
struct MarkdownBuilder {
    blocks: Vec<DocxBlock>,
    para: DocxParagraph,
    /// The next text continues the last word ("**bold**," is one word).
    glued: bool,
    bold: u32,
    italic: u32,
    heading: Option<u8>,
    quotes: u32,
    code_block: bool,
    /// Numbering id of each open list.
    lists: Vec<u32>,
    /// An item has started and its marker is not drawn yet.
    item_pending: bool,
    numbering: DocxNumbering,
    counters: std::collections::HashMap<(u32, u8), u32>,
    table: Option<DocxTable>,
    header_row: bool,
}

impl MarkdownBuilder {
    fn text(&mut self, text: &str) {
        let size = if self.table.is_some() {
            9.5
        } else {
            self.heading.map(heading_size).unwrap_or(10.5)
        };
        let bold = self.bold > 0 || self.heading.is_some() || self.header_row;
        let starts_glued = self.glued && !text.starts_with(char::is_whitespace);
        for (i, word) in text.split_whitespace().enumerate() {
            if i == 0
                && starts_glued
                && let Some(last) = self.para.words.last_mut()
            {
                last.text.push_str(word);
                continue;
            }
            self.para.words.push(DocxWord {
                text: word.to_string(),
                bold,
                italic: self.italic > 0,
                size,
                color: None,
            });
        }
        if !text.is_empty() {
            self.glued = !text.ends_with(char::is_whitespace);
        }
    }

    fn take_paragraph(&mut self) -> DocxParagraph {
        let mut para = std::mem::take(&mut self.para);
        self.glued = false;
        let joined: Vec<&str> = para.words.iter().map(|w| w.text.as_str()).collect();
        para.rtl = crate::rtl::is_rtl_dominant(&joined.join(" "));
        para.line_spacing = 1.0;
        para.heading = self.heading;
        para
    }

    fn end_paragraph(&mut self) {
        let mut para = self.take_paragraph();
        if para.words.is_empty() {
            return;
        }
        para.indent_left += self.quotes as f32 * 18.0;
        if let Some(id) = self.lists.last() {
            let level = (self.lists.len() - 1).min(8) as u8;
            if std::mem::take(&mut self.item_pending) {
                para.list = Some((*id, level));
                para.space_after = 2.0;
            } else {
                // A further paragraph of the same item lines up with its text
                para.indent_left += 18.0 + f32::from(level) * 18.0;
            }
        }
        self.blocks.push(DocxBlock::Paragraph(para));
    }

    fn code_lines(&mut self, code: &str) {
        for line in code.lines() {
            let indent: usize = line
                .chars()
                .take_while(|c| c.is_whitespace())
                .map(|c| if c == '\t' { 4 } else { 1 })
                .sum();
            self.glued = false;
            self.text(line);
            self.para.indent_left = 12.0 + indent.min(40) as f32 * 5.0;
            self.para.space_after = 0.5;
            self.end_paragraph();
        }
    }

    fn open_list(&mut self, first: Option<u64>) {
        self.end_paragraph();
        let id = self.numbering.len() as u32 + 1;
        let level = self.lists.len().min(8) as u8;
        let marker = match first {
            Some(_) => ("decimal".to_string(), format!("%{}.", level + 1)),
            None if level == 0 => ("bullet".to_string(), "\u{2022}".to_string()),
            None => ("bullet".to_string(), "\u{2013}".to_string()),
        };
        if let Some(n) = first {
            let before = u32::try_from(n.saturating_sub(1)).unwrap_or(0);
            self.counters.insert((id, level), before);
        }
        self.numbering
            .insert(id, std::collections::HashMap::from([(level, marker)]));
        self.lists.push(id);
    }

    fn read(mut self, md: &str) -> Self {
        use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

        let options =
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
        for event in Parser::new_ext(md, options) {
            if self.blocks.len() >= MAX_DOCX_BLOCKS {
                break;
            }
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    self.end_paragraph();
                    self.heading = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    });
                }
                Event::End(TagEnd::Heading(_)) => {
                    self.end_paragraph();
                    self.heading = None;
                }
                Event::Start(Tag::Strong) => self.bold += 1,
                Event::End(TagEnd::Strong) => self.bold = self.bold.saturating_sub(1),
                Event::Start(Tag::Emphasis) => self.italic += 1,
                Event::End(TagEnd::Emphasis) => self.italic = self.italic.saturating_sub(1),
                Event::Start(Tag::BlockQuote(_)) => {
                    self.end_paragraph();
                    self.quotes += 1;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    self.end_paragraph();
                    self.quotes = self.quotes.saturating_sub(1);
                }
                Event::Start(Tag::List(first)) => self.open_list(first),
                Event::End(TagEnd::List(_)) => {
                    self.lists.pop();
                }
                Event::Start(Tag::Item) => {
                    self.end_paragraph();
                    self.item_pending = true;
                }
                Event::Start(Tag::CodeBlock(_)) => {
                    self.end_paragraph();
                    self.code_block = true;
                }
                Event::End(TagEnd::CodeBlock) => self.code_block = false,
                Event::End(TagEnd::Paragraph | TagEnd::Item) => self.end_paragraph(),
                Event::Start(Tag::Table(columns)) => {
                    self.end_paragraph();
                    let n = columns.len().max(1);
                    self.table = Some(DocxTable {
                        col_widths_pt: vec![483.0 / n as f32; n],
                        rows: Vec::new(),
                        rtl: false,
                    });
                }
                Event::Start(Tag::TableHead) => {
                    self.header_row = true;
                    if let Some(t) = &mut self.table {
                        t.rows.push(Vec::new());
                    }
                }
                Event::End(TagEnd::TableHead) => self.header_row = false,
                Event::Start(Tag::TableRow) => {
                    if let Some(t) = &mut self.table {
                        t.rows.push(Vec::new());
                    }
                }
                Event::End(TagEnd::TableCell) => {
                    let cell = DocxCell {
                        paragraphs: vec![self.take_paragraph()],
                        grid_span: 1,
                        shade: self.header_row.then_some((0.93, 0.94, 0.96)),
                    };
                    if let Some(row) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                        row.push(cell);
                    }
                }
                Event::End(TagEnd::Table) => {
                    if let Some(t) = self.table.take() {
                        self.blocks.push(DocxBlock::Table(t));
                    }
                }
                Event::TaskListMarker(done) => self.text(if done { "[x] " } else { "[ ] " }),
                Event::Text(t) if self.code_block => self.code_lines(&t),
                Event::Text(t) | Event::Code(t) => self.text(&t),
                Event::SoftBreak => self.glued = false,
                Event::HardBreak if self.table.is_none() => self.end_paragraph(),
                Event::HardBreak => self.glued = false,
                _ => {}
            }
        }
        self.end_paragraph();
        self
    }
}

/// Convert a Markdown file into a PDF with selectable text. Pictures are left out.
pub fn markdown_to_pdf(input: &Path, output: &Path) -> Result<u32> {
    if std::fs::metadata(input)?.len() > MAX_MARKDOWN_BYTES {
        return Err(PdfError::InvalidInput(
            "Markdown file is larger than 16 MB".into(),
        ));
    }
    let raw = std::fs::read(input)?;
    let text = String::from_utf8_lossy(&raw);
    let md = MarkdownBuilder::default().read(text.trim_start_matches('\u{feff}'));
    let mut renderer = DocxRenderer::with_page((595.0, 842.0, 56.0, 56.0, 56.0, 56.0));
    renderer.numbering = md.numbering;
    renderer.counters = md.counters;
    renderer.render_blocks(&md.blocks, "(Empty Markdown document)");
    renderer.finish(input, output)
}

#[cfg(test)]
mod markdown_tests {
    use super::*;

    fn line(p: &DocxParagraph) -> String {
        let words: Vec<&str> = p.words.iter().map(|w| w.text.as_str()).collect();
        words.join(" ")
    }

    #[test]
    fn markdown_keeps_structure() {
        let md = MarkdownBuilder::default().read(
            "# Title\n\nSome **bold**, *soft*\nwrapped text.\n\n3. three\n4. four\n   - sub\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\nx = 1\n    y = 2\n```\n",
        );
        let paras: Vec<&DocxParagraph> = md
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                DocxBlock::Table(_) => None,
            })
            .collect();
        let text: Vec<String> = paras.iter().map(|p| line(p)).collect();
        assert_eq!(
            text,
            [
                "Title",
                "Some bold, soft wrapped text.",
                "three",
                "four",
                "sub",
                "x = 1",
                "y = 2"
            ]
        );
        assert_eq!(paras[0].heading, Some(1));
        assert!(paras[1].words[1].bold && paras[1].words[2].italic);
        let (first, second) = (paras[2].list.unwrap(), paras[3].list.unwrap());
        assert_eq!(first, second);
        assert_eq!(md.counters[&first], 2);
        assert_eq!(paras[4].list.unwrap().1, 1);
        assert!(paras[6].indent_left > paras[5].indent_left);
        let table = md.blocks.iter().find_map(|b| match b {
            DocxBlock::Table(t) => Some(t),
            DocxBlock::Paragraph(_) => None,
        });
        assert_eq!(line(&table.unwrap().rows[1][1].paragraphs[0]), "2");
    }
}
