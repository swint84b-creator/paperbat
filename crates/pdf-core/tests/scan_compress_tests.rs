//! Layered scan compression and Markdown conversion.

use image::{Rgb, RgbImage};
use lopdf::{Document, Object, dictionary};
use pdf_core::{
    CompressOptions, CompressPreset, compress_pdf, document_to_markdown, extract_text,
    images_to_pdf, markdown_to_pdf, render_page_png,
};
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperbat-scan-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A noisy cream page with rows of dark strokes, like scanned text.
fn scan_pdf(dir: &Path) -> PathBuf {
    let mut seed = 1u32;
    let img = RgbImage::from_fn(1240, 1754, |x, y| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 28) as u8 / 2;
        let text = x > 120 && x < 1120 && y > 150 && y < 1600 && y % 40 < 18 && x % 16 < 4;
        if text {
            Rgb([30 + noise, 30 + noise, 40 + noise])
        } else {
            Rgb([238 + noise, 234 + noise, 222 + noise])
        }
    });
    let (png, pdf) = (dir.join("scan.png"), dir.join("scan.pdf"));
    img.save(&png).unwrap();
    images_to_pdf(&[png], &pdf).unwrap();
    pdf
}

fn pixels(pdf: &Path) -> RgbImage {
    let page = render_page_png(pdf, 1, 2.0).unwrap();
    image::load_from_memory(&page.png_bytes).unwrap().to_rgb8()
}

#[test]
fn scan_preset_shrinks_and_keeps_the_page() {
    let dir = temp_dir("shrink");
    let pdf = scan_pdf(&dir);
    let before = pixels(&pdf);
    for preset in [CompressPreset::Scan, CompressPreset::ScanSmall] {
        let out = dir.join("out.pdf");
        let report = compress_pdf(&pdf, CompressOptions::from_preset(preset), &out).unwrap();
        assert_eq!(report.images_recompressed, 1);
        assert!(report.reduction_percent > 60.0, "{report:?}");
        let after = pixels(&out);
        assert_eq!(before.dimensions(), after.dimensions());
        let gap: u64 = before
            .as_raw()
            .iter()
            .zip(after.as_raw())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let mean = gap as f64 / before.as_raw().len() as f64;
        assert!(mean < 8.0, "mean difference {mean}");
    }
}

#[test]
fn scan_preset_refuses_signed_files() {
    let dir = temp_dir("signed");
    let pdf = scan_pdf(&dir);
    let mut doc = Document::load(&pdf).unwrap();
    doc.catalog_mut().unwrap().set(
        "AcroForm",
        dictionary! { "SigFlags" => 3, "Fields" => Vec::<Object>::new() },
    );
    doc.save(&pdf).unwrap();
    let out = dir.join("out.pdf");
    let err = compress_pdf(
        &pdf,
        CompressOptions::from_preset(CompressPreset::Scan),
        &out,
    );
    assert!(err.unwrap_err().to_string().contains("signed"));
    assert!(!out.exists());
}

#[test]
fn markdown_becomes_selectable_text() {
    let dir = temp_dir("md");
    let (md, pdf) = (dir.join("a.md"), dir.join("a.pdf"));
    std::fs::write(&md, "# Été 2026\n\n- first\n- second\n").unwrap();
    assert_eq!(markdown_to_pdf(&md, &pdf).unwrap(), 1);
    let text = extract_text(&pdf, None).unwrap();
    assert!(format!("{text:?}").contains("second"));
}

#[test]
fn media_files_are_not_sent_to_markitdown() {
    let dir = temp_dir("media");
    let mp3 = dir.join("a.mp3");
    std::fs::write(&mp3, b"x").unwrap();
    let err = document_to_markdown(&mp3, &dir.join("a.md")).unwrap_err();
    assert!(err.to_string().contains(".mp3"));
}
