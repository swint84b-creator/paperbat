#![forbid(unsafe_code)]

mod mcp;

use clap::{Parser, Subcommand, ValueEnum};
use pdf_core::{
    CertSignOptions, CompressOptions, CompressPreset, CropMargins, HeaderFooterConfig,
    ImageExportFormat, NewIdentity, NormalizedRect, PageTransform, ProtectPermissions, RgbColor,
    SignatureExtractOptions, SigningIdentity, SigningTime, TemplateKind, add_header_footer_bates,
    add_highlight_rect, add_redact_rect, add_stamp, add_sticky_note, add_text_annotation,
    add_watermark, burst_pdf, compare_pdfs, compress_pdf, create_identity_pkcs12,
    create_sample_pdf, create_template_pdf_localized, crop_pages, document_to_markdown,
    docx_to_pdf, export_pages_to_images, export_to_docx, export_to_html, export_to_markdown,
    extract_signature_image, extract_text, fill_form_fields, images_to_pdf, insert_blank_page,
    insert_file_pages_after, insert_image_on_page, inspect_pdf, inspect_signatures, list_bookmarks,
    list_form_fields, markdown_to_pdf, merge_pdfs, ocr_pdf_with_options,
    ocr_status_with_models_dir, parse_page_ranges, preflight_audit, protect_pdf_with_permissions,
    reorder_and_transform, rotate_pages, sanitize_metadata, search_text, sign_pdf_with_certificate,
    split_pdf, split_pdf_by_bookmarks, stamp_signature_png_pages, summarize_pdf, unlock_pdf,
    write_identity_file,
};
use pdf_core::{DETECTION_MODEL_FILE, OCRS_MODELS_URL, OcrRunOptions, RECOGNITION_MODEL_FILE};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "paperbat",
    version,
    about = "Paperbat — Free, fast, 100% offline Adobe Acrobat alternative & MCP server in pure Rust"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliPreset {
    Light,
    Balanced,
    Extreme,
    /// Sharp text, paper and photos at 150 dpi; best for scans
    #[value(alias = "scan")]
    Smart,
    /// As `smart`, with paper and photos at 100 dpi
    #[value(alias = "scan-small")]
    SmartSmall,
}

impl From<CliPreset> for CompressPreset {
    fn from(value: CliPreset) -> Self {
        match value {
            CliPreset::Light => CompressPreset::Light,
            CliPreset::Balanced => CompressPreset::Balanced,
            CliPreset::Extreme => CompressPreset::Extreme,
            CliPreset::Smart => CompressPreset::Smart,
            CliPreset::SmartSmall => CompressPreset::SmartSmall,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum CliImageFormat {
    Png,
    Jpeg,
}

impl From<CliImageFormat> for ImageExportFormat {
    fn from(value: CliImageFormat) -> Self {
        match value {
            CliImageFormat::Png => ImageExportFormat::Png,
            CliImageFormat::Jpeg => ImageExportFormat::Jpeg,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Inspect PDF metadata, page count, dimensions, and encryption status
    Inspect {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Extract text from all or specific pages (e.g. --pages "1-3, 5")
    Text {
        input: PathBuf,
        #[arg(long)]
        pages: Option<String>,
    },
    /// Merge multiple PDF files into a single PDF
    Merge {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    /// Split / extract selected pages (e.g. --pages "1-3, 5, 8-10")
    Split {
        input: PathBuf,
        #[arg(short, long)]
        pages: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Burst a PDF into chunk files of N pages each
    Burst {
        input: PathBuf,
        #[arg(long, default_value_t = 1)]
        pages_per_chunk: u32,
        #[arg(short, long)]
        output_dir: PathBuf,
    },
    /// Split a PDF into chapter/section files using its bookmarks (outlines)
    SplitBookmarks {
        input: PathBuf,
        /// Maximum outline depth to split on (0 = top-level chapters only)
        #[arg(long, default_value_t = 0)]
        max_depth: u32,
        #[arg(short, long)]
        output_dir: PathBuf,
    },
    /// Rotate all or specific pages by 90, 180, or 270 degrees
    Rotate {
        input: PathBuf,
        #[arg(short, long)]
        degrees: i32,
        #[arg(long)]
        pages: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Insert a blank A4 page after the given 1-based page number (0 inserts at start)
    InsertBlank {
        input: PathBuf,
        #[arg(long, default_value_t = 0)]
        after: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Insert all pages from a PDF, Word (.docx), or image after the given 1-based page (0 inserts at start)
    InsertFile {
        input: PathBuf,
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        after: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Insert an image (PNG, JPEG, WebP) onto a PDF page
    InsertImage {
        input: PathBuf,
        #[arg(long)]
        image: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value_t = 0.10)]
        x: f32,
        #[arg(long, default_value_t = 0.10)]
        y: f32,
        #[arg(long, default_value_t = 0.35)]
        width: f32,
        #[arg(long, default_value_t = 0.25)]
        height: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Compress a PDF by re-encoding large embedded images and compacting object streams
    Compress {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value = "balanced")]
        preset: CliPreset,
    },
    /// Stamp a transparent PNG signature onto one or more PDF pages
    Sign {
        input: PathBuf,
        #[arg(long)]
        signature: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        /// Optional page list or range (e.g. "1,3-5" or "all")
        #[arg(long)]
        pages: Option<String>,
        #[arg(long, default_value_t = 0.60)]
        x: f32,
        #[arg(long, default_value_t = 0.80)]
        y: f32,
        #[arg(long, default_value_t = 0.25)]
        width: f32,
        #[arg(long, default_value_t = 0.08)]
        height: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Cut a handwritten signature out of a photo or scan into a transparent PNG
    CutSignature {
        image: PathBuf,
        /// 0.0 keeps only dark strokes, 1.0 also keeps very faint ones
        #[arg(long, default_value_t = 0.5)]
        sensitivity: f32,
        /// Repaint the ink, e.g. "#12266e" (default: keep the original color)
        #[arg(long)]
        ink: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create a self-signed digital ID (.p12) for certificate signatures
    CreateId {
        /// Full name shown as the signer
        #[arg(long)]
        name: String,
        #[arg(long)]
        organization: Option<String>,
        #[arg(long)]
        email: Option<String>,
        /// Two-letter country code, e.g. VN
        #[arg(long)]
        country: Option<String>,
        #[arg(long, default_value_t = 5)]
        years: u32,
        /// rsa2048, rsa3072 or p256
        #[arg(long, default_value = "rsa2048")]
        key_type: String,
        /// Defaults to the PAPERBAT_ID_PASSWORD environment variable
        #[arg(long)]
        password: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Sign a PDF with a certificate from a .p12 / .pfx digital ID
    SignCert {
        input: PathBuf,
        #[arg(long)]
        id: PathBuf,
        /// Defaults to the PAPERBAT_ID_PASSWORD environment variable
        #[arg(long)]
        password: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: u32,
        /// Visible box as "x,y,width,height" in page fractions; omit for an invisible signature
        #[arg(long)]
        rect: Option<String>,
        /// Sign this existing empty signature field
        #[arg(long)]
        field: Option<String>,
        /// Transparent PNG shown next to the signer details
        #[arg(long)]
        image: Option<PathBuf>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        location: Option<String>,
        /// Do not allow any change after signing (first signature only)
        #[arg(long)]
        lock: bool,
        /// Signer's offset from UTC in minutes, e.g. 420 for UTC+7
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        utc_offset: i32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Inspect digital signature fields, certificate details, and signature validity
    Signatures {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Export PDF pages as PNG or JPEG images using pure-Rust hayro rendering
    ToImages {
        input: PathBuf,
        #[arg(short, long)]
        output_dir: PathBuf,
        #[arg(long, value_enum, default_value = "png")]
        format: CliImageFormat,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
        #[arg(long)]
        pages: Option<String>,
    },
    /// Export a PDF to a valid Office Open XML (.docx) Word document
    ExportDocx {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Export a PDF to clean Markdown (.md)
    ExportMd {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert a document (Word, PowerPoint, Excel, HTML, EPUB, PDF...) to Markdown with MarkItDown
    ToMd {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert a Markdown file (.md) into a PDF
    FromMd {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Export a PDF to a standalone responsive HTML document (.html)
    ExportHtml {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert one or more images (PNG, JPG, WebP) into a PDF
    FromImages {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(required = true)]
        images: Vec<PathBuf>,
    },
    /// Password-protect a PDF using PDF 2.0 AES-256 encryption
    Protect {
        input: PathBuf,
        #[arg(short, long)]
        password: String,
        #[arg(short, long)]
        output: PathBuf,
        /// Disallow printing
        #[arg(long)]
        no_print: bool,
        /// Disallow ordinary copying or extraction (assistive-technology access remains enabled)
        #[arg(long)]
        no_copy: bool,
        /// Disallow general document modification
        #[arg(long)]
        no_modify: bool,
        /// Disallow adding or modifying annotations
        #[arg(long)]
        no_annotate: bool,
        /// Disallow filling existing form fields
        #[arg(long)]
        no_fill_forms: bool,
        /// Disallow page assembly operations
        #[arg(long)]
        no_assemble: bool,
        /// Disallow high-quality printing
        #[arg(long)]
        no_high_quality_print: bool,
    },
    /// Remove password protection from an encrypted PDF
    Unlock {
        input: PathBuf,
        #[arg(short, long)]
        password: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add a centered diagonal watermark across every page
    Watermark {
        input: PathBuf,
        #[arg(short, long)]
        text: String,
        #[arg(long, default_value_t = 0.22)]
        opacity: f32,
        #[arg(long, default_value_t = 54.0)]
        size: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Crop page margins (fractions 0.0..=0.4) via PDF /CropBox
    Crop {
        input: PathBuf,
        #[arg(long, default_value_t = 0.05)]
        top: f32,
        #[arg(long, default_value_t = 0.05)]
        bottom: f32,
        #[arg(long, default_value_t = 0.05)]
        left: f32,
        #[arg(long, default_value_t = 0.05)]
        right: f32,
        #[arg(long)]
        pages: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add headers, footers, page numbers, and sequential Bates numbering
    Bates {
        input: PathBuf,
        #[arg(long)]
        header: Option<String>,
        #[arg(long)]
        footer: Option<String>,
        #[arg(long)]
        page_numbers: bool,
        #[arg(long)]
        prefix: Option<String>,
        #[arg(long, default_value_t = 1)]
        start: u32,
        #[arg(long, default_value_t = 9.0)]
        font_size: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Strip hidden /Info and XMP /Metadata for privacy hygiene
    Sanitize {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Run offline OCR (ocrs pure-Rust, Tesseract, or native Windows OCR) and optionally write a searchable PDF
    Ocr {
        /// Input PDF (not required with --status)
        input: Option<PathBuf>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        pages: Option<String>,
        /// OCR language code (see `ocr --status` for the installed codes)
        #[arg(long, default_value = "auto")]
        lang: String,
        #[arg(long, default_value_t = 220)]
        dpi: u32,
        /// OCR engine: auto, ocrs, ppocr, tesseract, or windows (see `ocr --status`)
        #[arg(long, default_value = "auto")]
        engine: String,
        /// Also process pages that already contain extractable text
        #[arg(long)]
        force: bool,
        /// Folder containing text-detection.onnx and text-recognition.onnx for the ocrs backend
        #[arg(long)]
        models: Option<PathBuf>,
        /// Correct upside-down lines with the PP-OCR orientation model (ppocr engine)
        #[arg(long)]
        detect_orientation: bool,
        #[arg(long)]
        json: bool,
        /// List installed OCR engines and their languages, then exit
        #[arg(long)]
        status: bool,
    },
    /// Visually and textually compare two PDFs on a given 1-based page
    Compare {
        a: PathBuf,
        b: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        diff_output: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Offline extractive summary with word count, reading time, and key points
    Summary {
        input: PathBuf,
        #[arg(long, default_value_t = 5)]
        max_points: usize,
        #[arg(long)]
        json: bool,
    },
    /// Run a print & archival preflight audit (fonts, images, metadata, encryption, score)
    Preflight {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// List document bookmarks / outlines
    Bookmarks {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// List interactive AcroForm fields in a PDF
    Forms {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Fill interactive AcroForm fields from key=value pairs (e.g. --field name=Alice)
    FillForms {
        input: PathBuf,
        #[arg(long = "field", required = true)]
        fields: Vec<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Search for text across all pages of a PDF
    Search { input: PathBuf, query: String },

    /// Convert a Word (.docx) document to PDF with the built-in converter
    WordToPdf {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create a PDF from a built-in template (invoice, resume, meeting-notes, flyer,
    /// cover-letter, proposal, contract, certificate); ar/fa/ckb/kmr are fully localized
    Template {
        #[arg(long)]
        kind: String,
        /// Template language: en, ar, fa, ckb, or kmr (others fall back to English)
        #[arg(long, default_value = "en")]
        lang: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Permanently redact a page region given as "x,y,width,height" page fractions
    Redact {
        input: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        rect: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add a rubber-ink stamp (e.g. APPROVED) to a page
    Stamp {
        input: PathBuf,
        #[arg(long)]
        label: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        /// Stamp box as "x,y,width,height" page fractions
        #[arg(long, default_value = "0.62,0.06,0.32,0.10")]
        rect: String,
        /// Ink color as RRGGBB
        #[arg(long, default_value = "b91c1c")]
        color: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Reverse the page order (all pages, or only the selected range in place)
    ReversePages {
        input: PathBuf,
        /// Optional page list or range to reverse in place, e.g. "2-5"
        #[arg(long)]
        pages: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Move selected pages to a new 1-based position (the page they land before;
    /// use total+1 to move to the end)
    MovePages {
        input: PathBuf,
        /// Page list or range to move, e.g. "1,5-9,12"
        #[arg(long)]
        pages: String,
        #[arg(long)]
        to: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add a sticky-note comment to a page
    Comment {
        input: PathBuf,
        #[arg(long)]
        text: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value = "Paperbat")]
        author: String,
        #[arg(long, default_value_t = 0.08)]
        x: f32,
        #[arg(long, default_value_t = 0.08)]
        y: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Highlight a page region given as "x,y,width,height" page fractions
    Highlight {
        input: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        rect: String,
        /// Highlight color as RRGGBB
        #[arg(long, default_value = "fde047")]
        color: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add free-form text onto a page at normalized coordinates
    AddText {
        input: PathBuf,
        #[arg(long)]
        text: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value_t = 0.10)]
        x: f32,
        #[arg(long, default_value_t = 0.10)]
        y: f32,
        #[arg(long, default_value_t = 14.0)]
        size: f32,
        /// Text color as RRGGBB
        #[arg(long, default_value = "111827")]
        color: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Generate a clean multi-page sample PDF for testing
    Sample {
        #[arg(short, long, default_value = "sample.pdf")]
        output: PathBuf,
        #[arg(long, default_value_t = 3)]
        pages: u32,
    },
    /// Start the native Model Context Protocol (MCP) JSON-RPC server over stdio
    Mcp {
        /// Restrict all MCP input reads to files inside these directories (repeatable)
        #[arg(long = "read-root")]
        read_roots: Vec<PathBuf>,
        /// Restrict all MCP output writes to paths inside these directories (repeatable)
        #[arg(long = "write-root")]
        write_roots: Vec<PathBuf>,
        /// Disable and hide all mutating/exporting MCP tools (inspection only)
        #[arg(long)]
        read_only: bool,
        /// Reject input files larger than this size in MiB (default: 100)
        #[arg(long, default_value_t = 100)]
        max_file_mb: u64,
    },
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Digital ID password from the flag or, to keep it out of the shell history, the environment.
fn id_password(flag: Option<String>) -> Result<String, String> {
    flag.or_else(|| std::env::var("PAPERBAT_ID_PASSWORD").ok())
        .ok_or_else(|| "Pass --password or set PAPERBAT_ID_PASSWORD".to_string())
}

fn parse_hex_color(hex: &str) -> Result<RgbColor, String> {
    let digits = hex.trim().trim_start_matches('#');
    match u32::from_str_radix(digits, 16) {
        Ok(v) if digits.len() == 6 => {
            let channel = |shift: u32| (v >> shift & 0xFF) as f32 / 255.0;
            Ok(RgbColor {
                r: channel(16),
                g: channel(8),
                b: channel(0),
            })
        }
        _ => Err(format!("Invalid color '{hex}', expected RRGGBB")),
    }
}

fn parse_rect(spec: &str) -> Result<NormalizedRect, String> {
    let nums: Vec<f32> = spec
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    match nums[..] {
        [x, y, width, height] => Ok(NormalizedRect {
            x,
            y,
            width,
            height,
        }),
        _ => Err(format!("Invalid box '{spec}', expected x,y,width,height")),
    }
}

/// Built-in template kind from its CLI/MCP name.
pub(crate) fn parse_template_kind(name: &str) -> Result<TemplateKind, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "invoice" => Ok(TemplateKind::Invoice),
        "resume" => Ok(TemplateKind::Resume),
        "meeting-notes" | "meeting_notes" => Ok(TemplateKind::MeetingNotes),
        "flyer" => Ok(TemplateKind::Flyer),
        "cover-letter" | "cover_letter" => Ok(TemplateKind::CoverLetter),
        "proposal" => Ok(TemplateKind::Proposal),
        "contract" => Ok(TemplateKind::Contract),
        "certificate" => Ok(TemplateKind::Certificate),
        other => Err(format!(
            "Unknown template '{other}'; expected invoice, resume, meeting-notes, flyer, cover-letter, proposal, contract, or certificate"
        )),
    }
}

/// Page order after reversing all pages, or only the selected positions in place.
pub(crate) fn reversed_page_order(total: u32, selected: Option<&[u32]>) -> Vec<u32> {
    let mut order: Vec<u32> = (1..=total).collect();
    match selected {
        None => order.reverse(),
        Some(pages) => {
            let mut positions: Vec<usize> = pages
                .iter()
                .filter(|&&p| p >= 1 && p <= total)
                .map(|&p| (p - 1) as usize)
                .collect();
            positions.sort_unstable();
            positions.dedup();
            let values: Vec<u32> = positions.iter().map(|&i| order[i]).collect();
            for (pos, value) in positions.into_iter().zip(values.into_iter().rev()) {
                order[pos] = value;
            }
        }
    }
    order
}

/// Page order after moving the selected pages so they land before 1-based `to`
/// (`total + 1` moves them to the end). Selected pages keep their relative order.
pub(crate) fn moved_page_order(total: u32, selected: &[u32], to: u32) -> Result<Vec<u32>, String> {
    if to == 0 || to > total + 1 {
        return Err(format!(
            "Destination page {to} out of range (document has {total} pages; use 1..={})",
            total + 1
        ));
    }
    let mut moving: Vec<u32> = Vec::new();
    for &page in selected {
        if page == 0 || page > total {
            return Err(format!(
                "Page {page} out of range (document has {total} pages)"
            ));
        }
        if !moving.contains(&page) {
            moving.push(page);
        }
    }
    if moving.is_empty() {
        return Err("No pages selected to move".to_string());
    }
    let rest: Vec<u32> = (1..=total).filter(|p| !moving.contains(p)).collect();
    // Insertion index in `rest`: pages before the destination that are not moving.
    let insert_at = rest.iter().take_while(|&&p| p < to).count();
    let mut order = Vec::with_capacity(total as usize);
    order.extend_from_slice(&rest[..insert_at]);
    order.extend_from_slice(&moving);
    order.extend_from_slice(&rest[insert_at..]);
    Ok(order)
}

/// Apply a 1-based page order through the core reorder engine.
pub(crate) fn apply_page_order(
    input: &std::path::Path,
    order: &[u32],
    output: &std::path::Path,
) -> Result<u32, String> {
    let transforms: Vec<PageTransform> = order
        .iter()
        .map(|&source_page| PageTransform {
            source_page,
            rotate_delta: 0,
        })
        .collect();
    reorder_and_transform(input, &transforms, output).map_err(|e| e.to_string())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Inspect { input, json } => {
            let meta = inspect_pdf(&input)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&meta)?);
            } else {
                println!("File:       {}", meta.file_name);
                println!("Size:       {}", format_bytes(meta.file_size_bytes));
                println!("PDF Ver:    {}", meta.pdf_version);
                println!("Pages:      {}", meta.page_count);
                println!("Encrypted:  {}", meta.encrypted);
                if let Some(t) = &meta.title {
                    println!("Title:      {t}");
                }
                if let Some(a) = &meta.author {
                    println!("Author:     {a}");
                }
            }
        }
        Commands::Text { input, pages } => {
            let selected = match pages {
                Some(spec) => {
                    let meta = inspect_pdf(&input)?;
                    Some(parse_page_ranges(&spec, meta.page_count)?)
                }
                None => None,
            };
            let text = extract_text(&input, selected.as_deref())?;
            println!("{text}");
        }
        Commands::Merge { output, inputs } => {
            let count = merge_pdfs(&inputs, &output)?;
            println!(
                "Merged {} files ({count} pages) -> {}",
                inputs.len(),
                output.display()
            );
        }
        Commands::Split {
            input,
            pages,
            output,
        } => {
            let count = split_pdf(&input, &pages, &output)?;
            println!("Extracted {count} pages -> {}", output.display());
        }
        Commands::Burst {
            input,
            pages_per_chunk,
            output_dir,
        } => {
            let parts = burst_pdf(&input, pages_per_chunk, &output_dir)?;
            println!(
                "Burst into {} PDF chunk(s) in {}",
                parts.len(),
                output_dir.display()
            );
        }
        Commands::SplitBookmarks {
            input,
            max_depth,
            output_dir,
        } => {
            let parts = split_pdf_by_bookmarks(&input, max_depth, &output_dir)?;
            println!(
                "Split into {} bookmark section(s) in {}",
                parts.len(),
                output_dir.display()
            );
            for part in parts {
                println!(
                    "  p.{}-{}  {} -> {}",
                    part.start_page,
                    part.end_page,
                    part.title,
                    part.path.display()
                );
            }
        }
        Commands::Rotate {
            input,
            degrees,
            pages,
            output,
        } => {
            let selected = match pages {
                Some(spec) => {
                    let meta = inspect_pdf(&input)?;
                    Some(parse_page_ranges(&spec, meta.page_count)?)
                }
                None => None,
            };
            rotate_pages(&input, selected.as_deref(), degrees, &output)?;
            println!("Rotated by {degrees}° -> {}", output.display());
        }
        Commands::InsertBlank {
            input,
            after,
            output,
        } => {
            let total = insert_blank_page(&input, after, &output)?;
            println!(
                "Inserted blank page after page {after} (now {total} pages) -> {}",
                output.display()
            );
        }
        Commands::InsertFile {
            input,
            file,
            after,
            output,
        } => {
            let inserted = insert_file_pages_after(&input, &file, after, &output)?;
            println!(
                "Inserted {inserted} page(s) from {} -> {}",
                file.display(),
                output.display()
            );
        }
        Commands::InsertImage {
            input,
            image,
            page,
            x,
            y,
            width,
            height,
            output,
        } => {
            insert_image_on_page(
                &input,
                page,
                &image,
                NormalizedRect {
                    x,
                    y,
                    width,
                    height,
                },
                &output,
            )?;
            println!("Inserted image on page {page} -> {}", output.display());
        }
        Commands::Compress {
            input,
            output,
            preset,
        } => {
            let opts = CompressOptions::from_preset(preset.into());
            let report = compress_pdf(&input, opts, &output)?;
            println!(
                "Compressed {} -> {} ({:.1}% smaller, {} images re-encoded)",
                format_bytes(report.original_bytes),
                format_bytes(report.compressed_bytes),
                report.reduction_percent,
                report.images_recompressed
            );
        }
        Commands::Sign {
            input,
            signature,
            page,
            pages,
            x,
            y,
            width,
            height,
            output,
        } => {
            let sig_bytes = std::fs::read(&signature)?;
            let target_pages = match pages.as_deref() {
                Some(spec) if spec.trim().eq_ignore_ascii_case("all") => {
                    let meta = inspect_pdf(&input)?;
                    (1..=meta.page_count).collect::<Vec<_>>()
                }
                Some(spec) => {
                    let meta = inspect_pdf(&input)?;
                    parse_page_ranges(spec, meta.page_count)?
                }
                None => vec![page],
            };
            stamp_signature_png_pages(
                &input,
                &target_pages,
                &sig_bytes,
                NormalizedRect {
                    x,
                    y,
                    width,
                    height,
                },
                &output,
            )?;
            println!(
                "Stamped signature on {} page(s) -> {}",
                target_pages.len(),
                output.display()
            );
        }
        Commands::CutSignature {
            image,
            sensitivity,
            ink,
            output,
        } => {
            let ink = ink.as_deref().map(parse_hex_color).transpose()?;
            let cut = extract_signature_image(
                &std::fs::read(&image)?,
                &SignatureExtractOptions {
                    sensitivity: Some(sensitivity),
                    ink,
                    ..Default::default()
                },
            )?;
            std::fs::write(&output, &cut.png_bytes)?;
            println!(
                "Cut out a {} x {} px signature -> {}",
                cut.width,
                cut.height,
                output.display()
            );
        }
        Commands::CreateId {
            name,
            organization,
            email,
            country,
            years,
            key_type,
            password,
            output,
        } => {
            if output.exists() {
                return Err(format!("{} already exists", output.display()).into());
            }
            let id = create_identity_pkcs12(
                &NewIdentity {
                    common_name: name,
                    organization,
                    email,
                    country,
                    years,
                    key_type: Some(key_type),
                },
                &id_password(password)?,
            )?;
            write_identity_file(&output, &id)?;
            println!("Created digital ID -> {}", output.display());
        }
        Commands::SignCert {
            input,
            id,
            password,
            page,
            rect,
            field,
            image,
            reason,
            location,
            lock,
            utc_offset,
            output,
        } => {
            let identity = SigningIdentity::from_pkcs12_file(&id, &id_password(password)?)?;
            let options = CertSignOptions {
                page,
                rect: rect.as_deref().map(parse_rect).transpose()?,
                field_name: field,
                reason,
                location,
                image_png: image.map(std::fs::read).transpose()?,
                show_details: true,
                lock_document: lock,
                time: Some(SigningTime::now(utc_offset)),
                ..Default::default()
            };
            let name = sign_pdf_with_certificate(&input, &identity, &options, &output)?;
            println!(
                "Signed as {} in field {name} -> {}",
                identity.info()?.common_name,
                output.display()
            );
        }
        Commands::Signatures { input, json } => {
            let sigs = inspect_signatures(&input)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&sigs)?);
            } else if sigs.is_empty() {
                println!("No digital signature fields found in {}", input.display());
            } else {
                for s in &sigs {
                    println!(
                        "{} (page {}): {} - {}",
                        s.field_name,
                        s.page.map(|p| p.to_string()).unwrap_or_else(|| "?".into()),
                        s.integrity_status,
                        s.integrity_detail
                    );
                    if let Some(ref signer) = s.signer_name {
                        println!("  Signer: {signer}");
                    }
                    if let Some(ref reason) = s.reason {
                        println!("  Reason: {reason}");
                    }
                    if let Some(ref loc) = s.location {
                        println!("  Location: {loc}");
                    }
                    if let Some(ref time) = s.signing_time {
                        println!("  Time: {time}");
                    }
                    if let Some(ref cert) = s.certificate {
                        println!("  Subject: {}", cert.subject);
                        println!("  Issuer: {}", cert.issuer);
                        println!("  Valid: {} to {}", cert.not_before, cert.not_after);
                        println!(
                            "  Digest: {} | Alg: {}",
                            cert.digest_algorithm, cert.signature_algorithm
                        );
                        println!("  SHA-256: {}", cert.sha256_fingerprint);
                    }
                }
            }
        }
        Commands::ToImages {
            input,
            output_dir,
            format,
            dpi,
            pages,
        } => {
            let selected = match pages {
                Some(spec) => {
                    let meta = inspect_pdf(&input)?;
                    Some(parse_page_ranges(&spec, meta.page_count)?)
                }
                None => None,
            };
            let written = export_pages_to_images(
                &input,
                &output_dir,
                format.into(),
                dpi,
                selected.as_deref(),
            )?;
            println!(
                "Exported {} page images to {}",
                written.len(),
                output_dir.display()
            );
        }
        Commands::ExportDocx { input, output } => {
            let pages = export_to_docx(&input, &output)?;
            println!("Exported {pages} pages to DOCX -> {}", output.display());
        }
        Commands::ExportMd { input, output } => {
            let pages = export_to_markdown(&input, &output)?;
            println!("Exported {pages} pages to Markdown -> {}", output.display());
        }
        Commands::ToMd { input, output } => {
            let chars = document_to_markdown(&input, &output)?;
            println!(
                "Wrote {chars} characters of Markdown -> {}",
                output.display()
            );
        }
        Commands::FromMd { input, output } => {
            let pages = markdown_to_pdf(&input, &output)?;
            println!("Created {pages}-page PDF -> {}", output.display());
        }
        Commands::ExportHtml { input, output } => {
            let pages = export_to_html(&input, &output)?;
            println!("Exported {pages} pages to HTML -> {}", output.display());
        }
        Commands::FromImages { output, images } => {
            let count = images_to_pdf(&images, &output)?;
            println!("Created {count}-page PDF -> {}", output.display());
        }
        Commands::Protect {
            input,
            password,
            output,
            no_print,
            no_copy,
            no_modify,
            no_annotate,
            no_fill_forms,
            no_assemble,
            no_high_quality_print,
        } => {
            protect_pdf_with_permissions(
                &input,
                &password,
                None,
                &output,
                ProtectPermissions {
                    allow_printing: !no_print,
                    allow_high_quality_printing: !no_high_quality_print,
                    allow_copying: !no_copy,
                    allow_modifying: !no_modify,
                    allow_annotations: !no_annotate,
                    allow_form_filling: !no_fill_forms,
                    allow_document_assembly: !no_assemble,
                },
            )?;
            println!("Encrypted PDF with AES-256 -> {}", output.display());
        }
        Commands::Unlock {
            input,
            password,
            output,
        } => {
            unlock_pdf(&input, &password, &output)?;
            println!("Unlocked PDF -> {}", output.display());
        }
        Commands::Watermark {
            input,
            text,
            opacity,
            size,
            output,
        } => {
            let count = add_watermark(&input, &text, opacity, size, &output)?;
            println!("Watermarked {count} pages -> {}", output.display());
        }
        Commands::Crop {
            input,
            top,
            bottom,
            left,
            right,
            pages,
            output,
        } => {
            let selected = match pages {
                Some(spec) => {
                    let meta = inspect_pdf(&input)?;
                    Some(parse_page_ranges(&spec, meta.page_count)?)
                }
                None => None,
            };
            let cropped = crop_pages(
                &input,
                CropMargins {
                    top,
                    bottom,
                    left,
                    right,
                },
                selected.as_deref(),
                &output,
            )?;
            println!("Cropped {cropped} page(s) -> {}", output.display());
        }
        Commands::Bates {
            input,
            header,
            footer,
            page_numbers,
            prefix,
            start,
            font_size,
            output,
        } => {
            let count = add_header_footer_bates(
                &input,
                &HeaderFooterConfig {
                    header_text: header,
                    footer_text: footer,
                    include_page_numbers: page_numbers,
                    bates_prefix: prefix,
                    bates_start: start,
                    font_size,
                },
                &output,
            )?;
            println!(
                "Applied headers/footers/Bates to {count} page(s) -> {}",
                output.display()
            );
        }
        Commands::Sanitize { input, output } => {
            let stripped = sanitize_metadata(&input, &output)?;
            println!(
                "Stripped {stripped} metadata object(s) -> {}",
                output.display()
            );
        }
        Commands::Compare {
            a,
            b,
            page,
            diff_output,
            json,
        } => {
            let report = compare_pdfs(&a, &b, page)?;
            if let Some(ref png_path) = diff_output {
                std::fs::write(png_path, &report.diff_png_bytes)?;
            }
            if json {
                let summary_json = serde_json::json!({
                    "page_number": report.page_number,
                    "pages_a": report.pages_a,
                    "pages_b": report.pages_b,
                    "diff_pixel_percent": report.diff_pixel_percent,
                    "added_lines": report.added_lines,
                    "removed_lines": report.removed_lines,
                    "diff_output": diff_output,
                });
                println!("{}", serde_json::to_string_pretty(&summary_json)?);
            } else {
                println!(
                    "Page {} diff: {:.2}% pixels changed (A: {} pages, B: {} pages)",
                    report.page_number, report.diff_pixel_percent, report.pages_a, report.pages_b
                );
                if !report.added_lines.is_empty() {
                    println!("Added lines:");
                    for l in &report.added_lines {
                        println!("  + {l}");
                    }
                }
                if !report.removed_lines.is_empty() {
                    println!("Removed lines:");
                    for l in &report.removed_lines {
                        println!("  - {l}");
                    }
                }
                if let Some(ref png_path) = diff_output {
                    println!("Saved visual diff -> {}", png_path.display());
                }
            }
        }
        Commands::Summary {
            input,
            max_points,
            json,
        } => {
            let summary = summarize_pdf(&input, max_points)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!(
                    "Pages: {} | Words: {} | Est. Read: {} min",
                    summary.page_count, summary.word_count, summary.estimated_read_minutes
                );
                println!("Key Points:");
                for pt in &summary.key_points {
                    println!("  - {pt}");
                }
            }
        }
        Commands::Preflight { input, json } => {
            let report = preflight_audit(&input)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("Preflight Score: {}/100", report.score);
                println!(
                    "PDF {} | {} pages | {} | Encrypted: {}",
                    report.pdf_version,
                    report.page_count,
                    format_bytes(report.file_size_bytes),
                    report.encrypted
                );
                println!(
                    "Fonts: {} ({} unembedded) | Images: {} ({} low-res) | Metadata: {}",
                    report.font_count,
                    report.unembedded_fonts.len(),
                    report.image_count,
                    report.low_res_images.len(),
                    report.has_metadata
                );
                if report.issues.is_empty() {
                    println!("Issues: None");
                } else {
                    println!("Issues:");
                    for issue in &report.issues {
                        println!("  - {issue}");
                    }
                }
            }
        }
        Commands::Bookmarks { input, json } => {
            let items = list_bookmarks(&input)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&items)?);
            } else if items.is_empty() {
                println!("No bookmarks found.");
            } else {
                for b in items {
                    let indent = "  ".repeat(b.depth as usize);
                    match b.page_number {
                        Some(p) => println!("{indent}- {} (p. {p})", b.title),
                        None => println!("{indent}- {}", b.title),
                    }
                }
            }
        }
        Commands::Forms { input, json } => {
            let fields = list_form_fields(&input)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&fields)?);
            } else if fields.is_empty() {
                println!("No form fields found.");
            } else {
                for f in fields {
                    let ro = if f.read_only { " [read-only]" } else { "" };
                    println!("- {} ({}){ro} = {:?}", f.name, f.field_type, f.value);
                }
            }
        }
        Commands::FillForms {
            input,
            fields,
            output,
        } => {
            let mut map = HashMap::new();
            for pair in fields {
                let Some((k, v)) = pair.split_once('=') else {
                    return Err(format!("Invalid --field '{pair}', expected key=value").into());
                };
                map.insert(k.to_string(), v.to_string());
            }
            let updated = fill_form_fields(&input, &map, &output)?;
            println!("Updated {updated} form field(s) -> {}", output.display());
        }
        Commands::Search { input, query } => {
            let hits = search_text(&input, &query)?;
            if hits.is_empty() {
                println!("No matches found for '{query}'.");
            } else {
                for h in hits {
                    println!(
                        "Page {} ({} match): ...{}...",
                        h.page_number, h.match_count, h.snippet
                    );
                }
            }
        }

        Commands::WordToPdf { input, output } => {
            let pages = docx_to_pdf(&input, &output)?;
            println!(
                "Converted Word document ({pages} pages) -> {}",
                output.display()
            );
        }
        Commands::Template { kind, lang, output } => {
            create_template_pdf_localized(parse_template_kind(&kind)?, &output, &lang)?;
            println!("Created {kind} template ({lang}) -> {}", output.display());
        }
        Commands::Redact {
            input,
            page,
            rect,
            output,
        } => {
            add_redact_rect(&input, page, parse_rect(&rect)?, &output)?;
            println!("Redacted region on page {page} -> {}", output.display());
        }
        Commands::Stamp {
            input,
            label,
            page,
            rect,
            color,
            output,
        } => {
            add_stamp(
                &input,
                page,
                &label,
                parse_rect(&rect)?,
                parse_hex_color(&color)?,
                &output,
            )?;
            println!("Stamped '{label}' on page {page} -> {}", output.display());
        }
        Commands::ReversePages {
            input,
            pages,
            output,
        } => {
            let meta = inspect_pdf(&input)?;
            let selected = match pages {
                Some(spec) => Some(parse_page_ranges(&spec, meta.page_count)?),
                None => None,
            };
            let order = reversed_page_order(meta.page_count, selected.as_deref());
            let count = apply_page_order(&input, &order, &output)?;
            println!("Reversed pages ({count} pages) -> {}", output.display());
        }
        Commands::MovePages {
            input,
            pages,
            to,
            output,
        } => {
            let meta = inspect_pdf(&input)?;
            let selected = parse_page_ranges(&pages, meta.page_count)?;
            let order = moved_page_order(meta.page_count, &selected, to)?;
            let count = apply_page_order(&input, &order, &output)?;
            println!(
                "Moved {} page(s) before page {to} ({count} pages) -> {}",
                selected.len(),
                output.display()
            );
        }
        Commands::Comment {
            input,
            text,
            page,
            author,
            x,
            y,
            output,
        } => {
            add_sticky_note(&input, page, &author, &text, x, y, &output)?;
            println!("Added comment on page {page} -> {}", output.display());
        }
        Commands::Highlight {
            input,
            page,
            rect,
            color,
            output,
        } => {
            add_highlight_rect(
                &input,
                page,
                parse_rect(&rect)?,
                parse_hex_color(&color)?,
                &output,
            )?;
            println!("Highlighted region on page {page} -> {}", output.display());
        }
        Commands::AddText {
            input,
            text,
            page,
            x,
            y,
            size,
            color,
            output,
        } => {
            add_text_annotation(
                &input,
                page,
                &text,
                x,
                y,
                size,
                parse_hex_color(&color)?,
                &output,
            )?;
            println!("Added text on page {page} -> {}", output.display());
        }
        Commands::Sample { output, pages } => {
            create_sample_pdf(&output, pages)?;
            println!("Created {pages}-page sample PDF -> {}", output.display());
        }
        Commands::Ocr {
            input,
            output,
            pages,
            lang,
            dpi,
            engine,
            force,
            models,
            detect_orientation,
            json,
            status,
        } => {
            if status {
                let st = ocr_status_with_models_dir(models.as_deref());
                if json {
                    println!("{}", serde_json::to_string_pretty(&st)?);
                } else if st.engine_languages.is_empty() {
                    println!(
                        "No offline OCR engine found. Install tesseract-ocr with language data, or provide ocrs models via --models / PAPERBAT_OCR_MODELS."
                    );
                } else {
                    println!(
                        "OCR available: {} | default: {}",
                        st.available, st.default_engine
                    );
                    for group in &st.engine_languages {
                        let langs = if group.languages.is_empty() {
                            "(no language data installed)".to_string()
                        } else {
                            group.languages.join(", ")
                        };
                        println!("{}: {langs}", group.engine);
                    }
                }
                return Ok(());
            }
            let Some(input) = input else {
                return Err(
                    "ocr requires an input PDF (or use --status to list installed engines)".into(),
                );
            };
            if engine.eq_ignore_ascii_case("ocrs") {
                let dir = pdf_core::resolve_ocrs_models_dir(models.as_deref());
                let missing = dir.as_ref().is_none_or(|d| {
                    !d.join(DETECTION_MODEL_FILE).is_file()
                        || !d.join(RECOGNITION_MODEL_FILE).is_file()
                });
                if missing {
                    return Err(format!(
                        "ocrs models not found. Download {DETECTION_MODEL_FILE} and {RECOGNITION_MODEL_FILE} from {OCRS_MODELS_URL} and pass --models <dir> or set PAPERBAT_OCR_MODELS."
                    )
                    .into());
                }
            }
            let selected_pages = match pages {
                Some(spec) => {
                    let meta = inspect_pdf(&input)?;
                    Some(parse_page_ranges(&spec, meta.page_count)?)
                }
                None => None,
            };
            let res = ocr_pdf_with_options(
                &input,
                output.as_deref(),
                &OcrRunOptions {
                    pages: selected_pages.as_deref(),
                    lang: &lang,
                    dpi,
                    engine: &engine,
                    force,
                    models_dir: models.as_deref(),
                    detect_orientation,
                },
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!(
                    "OCR complete ({}, {} page(s), {} word(s)){}.",
                    res.engine_used,
                    res.pages_processed,
                    res.total_words,
                    output
                        .as_ref()
                        .map(|o| format!(" -> {}", o.display()))
                        .unwrap_or_default()
                );
                if output.is_none() {
                    println!("\n{}", res.text);
                }
            }
        }
        Commands::Mcp {
            read_roots,
            write_roots,
            read_only,
            max_file_mb,
        } => {
            let policy =
                mcp::McpSecurityPolicy::new(read_roots, write_roots, read_only, max_file_mb)?;
            mcp::serve_stdio(&policy)?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_order_helpers_reverse_and_move() {
        assert_eq!(reversed_page_order(4, None), vec![4, 3, 2, 1]);
        assert_eq!(
            reversed_page_order(5, Some(&[2, 3, 4])),
            vec![1, 4, 3, 2, 5]
        );
        assert_eq!(moved_page_order(5, &[5], 1).unwrap(), vec![5, 1, 2, 3, 4]);
        assert_eq!(
            moved_page_order(5, &[1, 2], 6).unwrap(),
            vec![3, 4, 5, 1, 2]
        );
        assert_eq!(
            moved_page_order(5, &[2, 4], 3).unwrap(),
            vec![1, 2, 4, 3, 5]
        );
        assert!(moved_page_order(5, &[1], 7).is_err());
        assert!(moved_page_order(5, &[9], 1).is_err());
    }

    #[test]
    fn template_kind_names_parse() {
        assert!(matches!(
            parse_template_kind("meeting-notes"),
            Ok(TemplateKind::MeetingNotes)
        ));
        assert!(parse_template_kind("nope").is_err());
    }
}
