//! Positions of search results on real page layouts.

use pdf_core::{locate_text, markdown_to_pdf, search_text};

#[test]
fn matches_carry_their_position_and_search_text_stays_light() {
    let dir = std::env::temp_dir().join(format!("paperbat-locate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (md, pdf) = (dir.join("a.md"), dir.join("a.pdf"));
    std::fs::write(
        &md,
        "# Notes\n\nFirst note here.\n\nA second NOTE, and one more note.\n",
    )
    .unwrap();
    markdown_to_pdf(&md, &pdf).unwrap();

    let hits = locate_text(&pdf, "note").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].matches.len(), 4);
    let tops: Vec<f32> = hits[0].matches.iter().map(|m| m.rects[0].y).collect();
    assert!(tops[0] < tops[1] && tops[1] < tops[2], "{tops:?}");
    assert!((tops[2] - tops[3]).abs() < 0.005, "same line: {tops:?}");
    assert!(hits[0].matches[2].rects[0].x < hits[0].matches[3].rects[0].x);
    for m in &hits[0].matches {
        let r = m.rects[0];
        assert!(r.width > 0.01 && r.width < 0.2 && r.height < 0.05, "{r:?}");
    }

    assert!(search_text(&pdf, "note").unwrap()[0].matches.is_empty());
}
