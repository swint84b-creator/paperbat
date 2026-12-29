//! Where the words of a search sit on the page, for highlighting them.

use crate::edit_in_place::{estimate_text_width, page_text_blocks, page_visible_box};
use crate::page::{displayed_size, displayed_to_user};
use crate::rtl::{has_rtl_chars, normalize_for_rtl_search};
use crate::{NormalizedRect, SearchMatch};
use lopdf::{Document, ObjectId};
use std::ops::Range;

/// A run of text on one line, in points from the top left corner of the page as displayed.
#[derive(Debug, Clone)]
struct Piece {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    family: String,
    bold: bool,
}

/// Every place where `query` (already normalized) stands on the page. A match that runs over the
/// end of a line has one box per line.
pub(crate) fn locate_on_page(
    doc: &Document,
    page_id: ObjectId,
    page: u32,
    query: &str,
) -> Vec<SearchMatch> {
    let size = displayed_size(doc, page_id);
    let found = locate(&visible_pieces(doc, page_id, page, size), query, size);
    if found.is_empty() {
        // Scans with a hidden OCR layer have no visible text
        return locate(&layout_pieces(doc, page_id, size), query, size);
    }
    found
}

fn visible_pieces(doc: &Document, page_id: ObjectId, page: u32, size: (f32, f32)) -> Vec<Piece> {
    page_text_blocks(doc, page_id, page)
        .into_iter()
        .map(|b| Piece {
            text: b.text,
            x: b.x * size.0,
            y: b.y * size.1,
            w: b.width * size.0,
            h: b.height * size.1,
            family: b.font_family,
            bold: b.is_bold,
        })
        .collect()
}

fn layout_pieces(doc: &Document, page_id: ObjectId, size: (f32, f32)) -> Vec<Piece> {
    let [a, b, c, d, e, f] = displayed_to_user(doc, page_id);
    // The matrix only turns by quarters, so its transpose undoes the rotation
    let to_page = |x: f32, y: f32| {
        let (dx, dy) = (x - e, y - f);
        (a * dx + b * dy, size.1 - (c * dx + d * dy))
    };
    let visible = page_visible_box(doc, page_id);
    crate::layout::extract_page_fragments(doc, page_id)
        .into_iter()
        .filter(|t| t.x >= visible[0] - 1.0 && t.x <= visible[2] && t.font_size > 0.5)
        .map(|t| {
            let p = to_page(t.x, t.y - t.font_size * 0.22);
            let q = to_page(t.x + t.width, t.y + t.font_size * 0.8);
            Piece {
                text: t.text,
                x: p.0.min(q.0),
                y: p.1.min(q.1),
                w: (p.0 - q.0).abs(),
                h: (p.1 - q.1).abs(),
                family: String::new(),
                bold: false,
            }
        })
        .collect()
}

fn same_line(a: &Piece, b: &Piece) -> bool {
    ((a.y + a.h / 2.0) - (b.y + b.h / 2.0)).abs() < a.h.min(b.h) * 0.6
}

/// Join the pieces into one text, with single spaces, remembering where each character is from.
fn join(pieces: &[Piece]) -> (String, Vec<(usize, usize, usize)>) {
    let mut text = String::new();
    // Byte position in `text`, piece and character number of every character
    let mut from: Vec<(usize, usize, usize)> = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        if let Some(last) = i.checked_sub(1).map(|l| &pieces[l]) {
            let gap = piece.x - (last.x + last.w);
            let apart = !same_line(last, piece) || gap > piece.h * 0.18 || gap < -piece.h;
            if apart && !text.is_empty() && !text.ends_with(' ') {
                from.push((text.len(), i, 0));
                text.push(' ');
            }
        }
        for (n, ch) in piece.text.chars().enumerate() {
            let ch = if ch.is_whitespace() { ' ' } else { ch };
            if ch == ' ' && (text.is_empty() || text.ends_with(' ')) {
                continue;
            }
            from.push((text.len(), i, n));
            text.push(ch);
        }
    }
    (text, from)
}

fn locate(pieces: &[Piece], query: &str, size: (f32, f32)) -> Vec<SearchMatch> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.is_empty() || pieces.is_empty() {
        return Vec::new();
    }
    let (text, from) = join(pieces);
    let (norm, map) = normalize_for_rtl_search(&text);
    let mut starts: Vec<usize> = norm.match_indices(&query).map(|(i, _)| i).collect();
    if starts.is_empty() && has_rtl_chars(&query) {
        // Some files store right-to-left words in the order they are drawn
        let drawn: String = query.chars().rev().collect();
        starts = norm.match_indices(&drawn).map(|(i, _)| i).collect();
    }
    starts
        .into_iter()
        .map(|start| {
            let end = start + query.len();
            let a = map.get(start).copied().unwrap_or(0);
            // The last byte of the match belongs to the last character that has to be marked
            let b = map.get(end - 1).copied().unwrap_or(text.len());
            let marked: Vec<(usize, usize)> = from
                .iter()
                .filter(|(at, _, _)| (a..=b).contains(at))
                .map(|(_, piece, n)| (*piece, *n))
                .collect();
            SearchMatch {
                rects: boxes(pieces, &marked, size),
                snippet: snippet(&text, a..b),
            }
        })
        .collect()
}

fn snippet(text: &str, at: Range<usize>) -> String {
    let start = text.floor_char_boundary(at.start.saturating_sub(45));
    let end = text.ceil_char_boundary((at.end + 65).min(text.len()));
    text[start..end].trim().to_string()
}

/// Boxes around the marked characters, one for each stretch of a line.
fn boxes(pieces: &[Piece], marked: &[(usize, usize)], size: (f32, f32)) -> Vec<NormalizedRect> {
    let mut lines: Vec<Piece> = Vec::new();
    let mut i = 0;
    while i < marked.len() {
        let index = marked[i].0;
        let group = marked[i..].iter().take_while(|m| m.0 == index).count();
        let (first, last) = (marked[i].1, marked[i + group - 1].1);
        i += group;
        let piece = &pieces[index];
        let count = piece.text.chars().count();
        let vertical = piece.h > piece.w * 1.5 && count > 2;
        let mut part = piece.clone();
        if !vertical && !has_rtl_chars(&piece.text) {
            let (left, right) = stretch(piece, first, last);
            part.x = piece.x + piece.w * left;
            part.w = piece.w * (right - left);
        }
        match lines.last_mut() {
            Some(line)
                if same_line(line, &part) && (part.x - (line.x + line.w)).abs() < part.h * 1.2 =>
            {
                let right = (part.x + part.w).max(line.x + line.w);
                let bottom = (part.y + part.h).max(line.y + line.h);
                line.x = line.x.min(part.x);
                line.y = line.y.min(part.y);
                line.w = right - line.x;
                line.h = bottom - line.y;
            }
            _ => lines.push(part),
        }
    }
    lines
        .into_iter()
        .filter_map(|l| {
            let x = (l.x / size.0).clamp(0.0, 1.0);
            let y = (l.y / size.1).clamp(0.0, 1.0);
            let width = ((l.x + l.w) / size.0).clamp(0.0, 1.0) - x;
            let height = ((l.y + l.h) / size.1).clamp(0.0, 1.0) - y;
            (width > 0.0 && height > 0.0).then_some(NormalizedRect {
                x,
                y,
                width,
                height,
            })
        })
        .collect()
}

/// Left and right edge of characters `first..=last`, as fractions of the piece's width. Narrow
/// and wide letters are weighed, because only the width of the whole piece is known exactly.
fn stretch(piece: &Piece, first: usize, last: usize) -> (f32, f32) {
    let (mut total, mut left, mut right) = (0.0f32, 0.0f32, 0.0f32);
    let mut buf = [0u8; 4];
    for (i, ch) in piece.text.chars().enumerate() {
        if i == first {
            left = total;
        }
        total += estimate_text_width(ch.encode_utf8(&mut buf), 1.0, &piece.family, piece.bold);
        if i == last {
            right = total;
        }
    }
    if total > 0.0 {
        (left / total, right / total)
    } else {
        (0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str, x: f32, y: f32, w: f32) -> Piece {
        Piece {
            text: text.into(),
            x,
            y,
            w,
            h: 10.0,
            family: "mono".into(),
            bold: false,
        }
    }

    const PAGE: (f32, f32) = (100.0, 100.0);

    #[test]
    fn every_occurrence_gets_its_own_box() {
        let found = locate(&[piece("note a note", 0.0, 0.0, 66.0)], "note", PAGE);
        assert_eq!(found.len(), 2);
        let (a, b) = (found[0].rects[0], found[1].rects[0]);
        assert!(
            (a.x - 0.0).abs() < 0.01 && (a.width - 0.24).abs() < 0.01,
            "{a:?}"
        );
        assert!(
            (b.x - 0.42).abs() < 0.01 && (b.width - 0.24).abs() < 0.01,
            "{b:?}"
        );
    }

    #[test]
    fn a_match_over_two_lines_has_two_boxes() {
        let found = locate(
            &[
                piece("see my", 40.0, 0.0, 36.0),
                piece("Note here", 0.0, 12.0, 54.0),
            ],
            "my note",
            PAGE,
        );
        assert_eq!(found.len(), 1);
        let rects = &found[0].rects;
        assert_eq!(rects.len(), 2, "{rects:?}");
        assert!((rects[0].x - 0.64).abs() < 0.01 && rects[1].x < 0.01);
        assert_eq!(found[0].snippet, "see my Note here");
    }

    #[test]
    fn words_split_into_pieces_are_joined() {
        let found = locate(
            &[piece("éc", 0.0, 0.0, 12.0), piece("ole", 12.0, 0.0, 18.0)],
            "école",
            PAGE,
        );
        assert_eq!(found[0].rects.len(), 1);
        assert!((found[0].rects[0].width - 0.3).abs() < 0.01);
    }
}
