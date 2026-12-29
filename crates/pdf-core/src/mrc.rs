//! Smart compression: layers for page-sized pictures and scans (Mixed Raster Content, ISO/IEC 16485).
//!
//! A scanned page is split into a full-resolution 1-bit mask holding the shape of the text
//! (stored losslessly as CCITT Group 4), a small picture of the text colour, and a small picture
//! of the paper and photos. Each layer gets the coding that suits it, so text stays sharp at a
//! fraction of the size of a single JPEG.
//!
//! The image object is replaced in place by a form that draws both layers in the unit square, so
//! the page's own content, OCR text and links stay untouched.

use fax::{Color, VecWriter, encoder::Encoder as FaxEncoder};
use image::{RgbImage, codecs::jpeg::JpegDecoder, imageops::FilterType};
use jpeg_encoder::{ColorType, Encoder as JpegEncoder, SamplingFactor};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;

/// Images smaller than this (logos, icons) are left alone.
const MIN_PIXELS: usize = 200_000;
/// Larger images are left alone rather than risking running out of memory.
const MAX_PIXELS: usize = 120_000_000;
/// Images worked on at the same time; each one needs several hundred megabytes at 300 dpi.
const PARALLEL_IMAGES: usize = 3;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LayerSettings {
    pub paper_dpi: f32,
    pub paper_quality: u8,
    pub ink_dpi: f32,
    pub ink_quality: u8,
}

/// One 8-bit plane or map of a page.
#[derive(Clone)]
struct Map<T> {
    w: usize,
    h: usize,
    px: Vec<T>,
}

impl<T: Copy + Default> Map<T> {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![T::default(); w * h],
        }
    }
}

// ------------------------------------------------------------------ filters

/// Shrink by averaging the source pixels each target pixel covers.
fn shrink(src: &Map<f32>, w: usize, h: usize) -> Map<f32> {
    let mut out = Map::new(w, h);
    let span = |i: usize, from: usize, to: usize| {
        let a = i * from / to;
        (a, ((i + 1) * from / to).max(a + 1).min(from))
    };
    out.px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let (y0, y1) = span(y, src.h, h);
        for (x, v) in row.iter_mut().enumerate() {
            let (x0, x1) = span(x, src.w, w);
            let sum: f32 = (y0..y1)
                .map(|sy| src.px[sy * src.w + x0..sy * src.w + x1].iter().sum::<f32>())
                .sum();
            *v = sum / ((y1 - y0) * (x1 - x0)) as f32;
        }
    });
    out
}

fn transpose<T: Copy + Default + Sync + Send>(m: &Map<T>) -> Map<T> {
    let mut out = Map::new(m.h, m.w);
    out.px.par_chunks_mut(m.h).enumerate().for_each(|(x, row)| {
        for (y, v) in row.iter_mut().enumerate() {
            *v = m.px[y * m.w + x];
        }
    });
    out
}

/// Run a row filter over the rows and then over the columns.
fn separable<T: Copy + Default + Sync + Send>(
    m: &Map<T>,
    filter: impl Fn(&[T], &mut [T]) + Sync,
) -> Map<T> {
    let pass = |m: &Map<T>| {
        let mut out = Map::new(m.w, m.h);
        out.px
            .par_chunks_mut(m.w)
            .zip(m.px.par_chunks(m.w))
            .for_each(|(o, i)| filter(i, o));
        out
    };
    transpose(&pass(&transpose(&pass(m))))
}

/// Mean over a (2r+1)² window, clipped at the edges.
fn box_mean(m: &Map<f32>, r: usize) -> Map<f32> {
    separable(m, |src, out| {
        let mut sums = Vec::with_capacity(src.len() + 1);
        sums.push(0.0f64);
        for v in src {
            sums.push(sums[sums.len() - 1] + f64::from(*v));
        }
        for (i, o) in out.iter_mut().enumerate() {
            let (a, b) = (i.saturating_sub(r), (i + r + 1).min(src.len()));
            *o = ((sums[b] - sums[a]) / (b - a) as f64) as f32;
        }
    })
}

fn gaussian(m: &Map<f32>, sigma: f32) -> Map<f32> {
    let r = (sigma * 3.0).ceil() as usize;
    let kernel: Vec<f32> = (0..=r)
        .map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
    separable(m, |src, out| {
        let last = src.len() - 1;
        for (i, o) in out.iter_mut().enumerate() {
            let mut v = src[i] * kernel[0];
            for (d, k) in kernel.iter().enumerate().skip(1) {
                v += (src[i.saturating_sub(d)] + src[(i + d).min(last)]) * k;
            }
            *o = v / total;
        }
    })
}

/// Grow (`grow`) or erode a binary map by a (2r+1)² square. Pixels outside the map are ignored.
fn morph(m: &Map<bool>, r: usize, grow: bool) -> Map<bool> {
    separable(m, |src, out| {
        let mut sums = Vec::with_capacity(src.len() + 1);
        sums.push(0u32);
        for v in src {
            sums.push(sums[sums.len() - 1] + u32::from(*v));
        }
        for (i, o) in out.iter_mut().enumerate() {
            let (a, b) = (i.saturating_sub(r), (i + r + 1).min(src.len()));
            let set = sums[b] - sums[a];
            *o = if grow { set > 0 } else { set == (b - a) as u32 };
        }
    })
}

/// Largest value within a (2r+1)² square.
fn local_max(m: &Map<u8>, r: usize) -> Map<u8> {
    separable(m, |src, out| {
        for (i, o) in out.iter_mut().enumerate() {
            let window = &src[i.saturating_sub(r)..(i + r + 1).min(src.len())];
            *o = window.iter().copied().max().unwrap_or(0);
        }
    })
}

/// Median over a (2r+1)² window with repeated edges, using a sliding histogram.
fn median(m: &Map<u8>, r: usize) -> Map<u8> {
    let mut out = Map::new(m.w, m.h);
    let half = ((2 * r + 1) * (2 * r + 1) / 2) as u32;
    out.px.par_chunks_mut(m.w).enumerate().for_each(|(y, row)| {
        let rows: Vec<&[u8]> = (0..=2 * r)
            .map(|i| {
                let sy = (y + i).saturating_sub(r).min(m.h - 1);
                &m.px[sy * m.w..(sy + 1) * m.w]
            })
            .collect();
        let column = |x: usize, d: isize| x.saturating_add_signed(d).min(m.w - 1);
        let mut hist = [0u32; 256];
        for d in -(r as isize)..=r as isize {
            for line in &rows {
                hist[line[column(0, d)] as usize] += 1;
            }
        }
        // `below` counts the samples under `med`.
        let (mut med, mut below) = (0usize, 0u32);
        for (x, v) in row.iter_mut().enumerate() {
            if x > 0 {
                let (old, new) = (column(x - 1, -(r as isize)), column(x, r as isize));
                for line in &rows {
                    let (o, n) = (line[old] as usize, line[new] as usize);
                    hist[o] -= 1;
                    below -= u32::from(o < med);
                    hist[n] += 1;
                    below += u32::from(n < med);
                }
            }
            while below > half {
                med -= 1;
                below -= hist[med];
            }
            while below + hist[med] <= half {
                below += hist[med];
                med += 1;
            }
            *v = med as u8;
        }
    });
    out
}

/// Number the 8-connected regions from 1; 0 is the background. Returns the count with 0 included.
fn label(m: &Map<bool>) -> (Vec<u32>, usize) {
    let mut labels = vec![0u32; m.px.len()];
    let mut next = 1u32;
    let mut stack = Vec::new();
    for start in 0..m.px.len() {
        if !m.px[start] || labels[start] != 0 {
            continue;
        }
        labels[start] = next;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % m.w, i / m.w);
            for ny in y.saturating_sub(1)..=(y + 1).min(m.h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(m.w - 1) {
                    let n = ny * m.w + nx;
                    if m.px[n] && labels[n] == 0 {
                        labels[n] = next;
                        stack.push(n);
                    }
                }
            }
        }
        next += 1;
    }
    (labels, next as usize)
}

fn channel(rgb: &RgbImage, c: usize) -> Map<f32> {
    Map {
        w: rgb.width() as usize,
        h: rgb.height() as usize,
        px: rgb
            .as_raw()
            .iter()
            .skip(c)
            .step_by(3)
            .map(|v| f32::from(*v))
            .collect(),
    }
}

fn join(planes: &[Map<f32>]) -> RgbImage {
    let (w, h) = (planes[0].w, planes[0].h);
    let mut out = RgbImage::new(w as u32, h as u32);
    for (i, p) in out.pixels_mut().enumerate() {
        p.0 = [0, 1, 2].map(|c| planes[c].px[i].round().clamp(0.0, 255.0) as u8);
    }
    out
}

fn resize(rgb: &RgbImage, w: usize, h: usize) -> RgbImage {
    image::imageops::resize(rgb, w as u32, h as u32, FilterType::Triangle)
}

// ------------------------------------------------------------------ layer split

struct Layers {
    mask: Map<bool>,
    /// The page with the text painted over.
    paper: RgbImage,
    /// How much each pixel says about the text colour.
    ink: Map<f32>,
}

fn scaled(w: usize, h: usize, dpi: f32, target: f32) -> (usize, usize) {
    let s = (target / dpi).min(1.0);
    let f = |v: usize| ((v as f32 * s).round() as usize).max(1);
    (f(w), f(h))
}

fn split_layers(rgb: &RgbImage, dpi: f32) -> Layers {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let shrink_by = ((dpi / 75.0).round() as usize).max(1);
    let (sw, sh) = ((w / shrink_by).max(1), (h / shrink_by).max(1));
    let small_dpi = dpi / shrink_by as f32;
    // Half of a window given in inches, in pixels of the reduced copy.
    let reach = |inches: f32| ((small_dpi * inches / 2.0) as usize).max(1);

    // Estimate the paper: a wide median on a reduced copy ignores the text.
    let paper_small: Vec<Map<f32>> = (0..3)
        .map(|c| {
            let small = shrink(&channel(rgb, c), sw, sh);
            let bytes = Map {
                w: sw,
                h: sh,
                px: small.px.iter().map(|v| v.round() as u8).collect(),
            };
            let m = median(&bytes, reach(0.4));
            Map {
                w: sw,
                h: sh,
                px: m.px.iter().map(|v| f32::from(*v)).collect(),
            }
        })
        .collect();
    let estimate = resize(&join(&paper_small), w, h);

    let mut diff = Map::<u8>::new(w, h);
    for (d, (a, b)) in diff.px.iter_mut().zip(rgb.pixels().zip(estimate.pixels())) {
        *d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
    }
    // Cut each stroke relative to its own contrast, so letters keep their weight.
    let peak = local_max(&diff, ((dpi * 0.015) as usize).max(1));
    let mut mask = Map::<bool>::new(w, h);
    for (m, (d, p)) in mask.px.iter_mut().zip(diff.px.iter().zip(&peak.px)) {
        *m = *d > 40 && f32::from(*d) > f32::from(*p) * 0.36;
    }

    // Photos: where the paper itself is uneven, keep everything in the paper layer, because a
    // two-tone mask would ruin the picture.
    let near = morph(&mask, 2, true);
    let mut flat = Map::<f32>::new(w, h);
    let mut level = flat.clone();
    let mut square = flat.clone();
    for (i, p) in rgb.pixels().enumerate() {
        if !near.px[i] {
            let g = 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
            flat.px[i] = 1.0;
            level.px[i] = g;
            square.px[i] = g * g;
        }
    }
    let win = reach(0.25);
    let [flat, level, square] = [flat, level, square].map(|m| box_mean(&shrink(&m, sw, sh), win));
    let mut photo = Map::<bool>::new(sw, sh);
    for (i, v) in photo.px.iter_mut().enumerate() {
        let n = flat.px[i].max(1e-3);
        let mean = level.px[i] / n;
        *v = flat.px[i] < 0.12 || square.px[i] / n - mean * mean > 14.0 * 14.0;
    }
    let r = reach(0.5);
    photo = morph(&morph(&photo, r, true), r, false);
    // Real photos are areas, not slivers beside a heading.
    let r = reach(0.2);
    photo = morph(&morph(&photo, r, false), r, true);
    photo = morph(&photo, r, true);
    for y in 0..h {
        for x in 0..w {
            if photo.px[(y * sh / h) * sw + x * sw / w] {
                mask.px[y * w + x] = false;
            }
        }
    }

    // Drop dust specks: they cost bytes and add nothing.
    let (labels, count) = label(&mask);
    let mut area = vec![0usize; count];
    for l in &labels {
        area[*l as usize] += 1;
    }
    let least = (((dpi / 100.0).powi(2) * 0.7) as usize).max(3);
    for (m, l) in mask.px.iter_mut().zip(&labels) {
        *m = *l != 0 && area[*l as usize] >= least;
    }

    // Favour stroke centres: edge pixels are blended with the paper.
    let weigh = |mask: &Map<bool>| Map {
        w,
        h,
        px: mask
            .px
            .iter()
            .zip(&diff.px)
            .map(|(m, d)| {
                if *m {
                    (f32::from(*d) / 255.0).powi(4)
                } else {
                    0.0
                }
            })
            .collect::<Vec<f32>>(),
    };

    // Self-check: rebuild the page from its layers and compare it with the scan. Any region that
    // doesn't match goes back to the original pixels.
    let mut ink = weigh(&mask);
    let mut paper = rgb.clone();
    if mask.px.iter().any(|m| *m) {
        let (iw, ih) = scaled(w, h, dpi, 50.0);
        let colour = resize(&ink_colour(rgb, &ink, iw, ih), w, h);
        let hole = morph(&mask, 2, true);
        let mut wrong_px = vec![false; w * h];
        for c in 0..3 {
            let mut gap = Map::<f32>::new(w, h);
            for (i, g) in gap.px.iter_mut().enumerate() {
                if hole.px[i] {
                    let from = if mask.px[i] { &colour } else { &estimate };
                    *g = f32::from(from.as_raw()[i * 3 + c]) - f32::from(rgb.as_raw()[i * 3 + c]);
                }
            }
            let gap = gaussian(&gap, (dpi / 200.0).max(0.8));
            for (bad, g) in wrong_px.iter_mut().zip(&gap.px) {
                *bad |= g.abs() > 45.0;
            }
        }
        let (labels, count) = label(&hole);
        let (mut area, mut wrong) = (vec![0usize; count], vec![0usize; count]);
        for (l, bad) in labels.iter().zip(&wrong_px) {
            area[*l as usize] += 1;
            wrong[*l as usize] += usize::from(*bad);
        }
        for (m, l) in mask.px.iter_mut().zip(&labels) {
            let l = *l as usize;
            *m &= wrong[l] as f32 <= (area[l] as f32 * 0.04).max(6.0);
        }
        ink = weigh(&mask);
        let hole = morph(&mask, 2, true);
        for (i, p) in paper.pixels_mut().enumerate() {
            if hole.px[i] {
                p.0.copy_from_slice(&estimate.as_raw()[i * 3..i * 3 + 3]);
            }
        }
    }
    Layers { mask, paper, ink }
}

/// Small picture of the text colour; gaps are filled from the nearest text.
fn ink_colour(rgb: &RgbImage, ink: &Map<f32>, w: usize, h: usize) -> RgbImage {
    let weight = shrink(ink, w, h);
    let sums: Vec<Map<f32>> = (0..3)
        .map(|c| {
            let mut plane = channel(rgb, c);
            for (v, i) in plane.px.iter_mut().zip(&ink.px) {
                *v *= i;
            }
            shrink(&plane, w, h)
        })
        .collect();
    let mut out = [Map::new(w, h), Map::new(w, h), Map::new(w, h)];
    let mut known = vec![false; w * h];
    // Slight smoothing at first avoids blotches between cells.
    let mut sigma = 0.7;
    while sigma < 50.0 && known.iter().any(|k| !k) {
        let n = gaussian(&weight, sigma);
        let blurred: Vec<Map<f32>> = sums.iter().map(|s| gaussian(s, sigma)).collect();
        for (i, k) in known.iter_mut().enumerate() {
            if !*k && n.px[i] > 1e-5 {
                *k = true;
                for c in 0..3 {
                    out[c].px[i] = blurred[c].px[i] / n.px[i];
                }
            }
        }
        sigma *= 2.0;
    }
    let total = weight.px.iter().sum::<f32>().max(1e-9);
    for c in 0..3 {
        let mean = sums[c].px.iter().sum::<f32>() / total;
        for (v, k) in out[c].px.iter_mut().zip(&known) {
            if !k {
                *v = mean;
            }
        }
    }
    join(&out)
}

// ------------------------------------------------------------------ encoders

fn image_stream(w: usize, h: usize, space: &str, bits: i64, filter: &str, data: Vec<u8>) -> Stream {
    let dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => w as i64,
        "Height" => h as i64,
        "ColorSpace" => space,
        "BitsPerComponent" => bits,
        "Filter" => filter,
    };
    Stream::new(dict, data).with_compression(false)
}

fn jpeg_stream(rgb: &RgbImage, quality: u8, sampling: SamplingFactor) -> Option<Stream> {
    let (w, h) = (rgb.width(), rgb.height());
    let (w16, h16) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);
    let grey = rgb
        .pixels()
        .all(|p| p[0].abs_diff(p[1]) <= 6 && p[0].abs_diff(p[2]) <= 6);
    let mut data = Vec::new();
    let mut enc = JpegEncoder::new(&mut data, quality);
    enc.set_sampling_factor(sampling);
    enc.set_progressive(true);
    enc.set_optimized_huffman_tables(true);
    if grey {
        let luma: Vec<u8> = rgb.pixels().map(|p| p[1]).collect();
        enc.encode(&luma, w16, h16, ColorType::Luma).ok()?;
    } else {
        enc.encode(rgb.as_raw(), w16, h16, ColorType::Rgb).ok()?;
    }
    let space = if grey { "DeviceGray" } else { "DeviceRGB" };
    Some(image_stream(
        w as usize,
        h as usize,
        space,
        8,
        "DCTDecode",
        data,
    ))
}

/// Store a map losslessly as CCITT Group 4. Set pixels are coded as black, and decode to 1 when
/// `set_is_one`, which is what a soft mask needs.
fn g4_stream(map: &Map<bool>, set_is_one: bool) -> Option<Stream> {
    let mut enc = FaxEncoder::new(VecWriter::new());
    for row in map.px.chunks(map.w) {
        let pels = row
            .iter()
            .map(|v| if *v { Color::Black } else { Color::White });
        enc.encode_line(pels, map.w as u32).ok()?;
    }
    let data = enc.finish().ok()?.finish();
    let mut s = image_stream(map.w, map.h, "DeviceGray", 1, "CCITTFaxDecode", data);
    s.dict.set(
        "DecodeParms",
        dictionary! {
            "K" => -1,
            "Columns" => map.w as i64,
            "Rows" => map.h as i64,
            "BlackIs1" => set_is_one,
        },
    );
    Some(s)
}

// ------------------------------------------------------------------ document

/// Images reachable from the pages, with the lowest resolution they can have there (as if each
/// filled its page).
fn page_images(doc: &Document) -> BTreeMap<ObjectId, f32> {
    let mut found = BTreeMap::new();
    let mut seen = HashSet::new();
    for page_id in doc.get_pages().into_values() {
        let long_side = page_long_side(doc, page_id);
        let mut queue: Vec<Dictionary> = Vec::new();
        if let Ok((inline, inherited)) = doc.get_page_resources(page_id) {
            queue.extend(inline.cloned());
            queue.extend(
                inherited
                    .into_iter()
                    .filter_map(|id| doc.get_dictionary(id).ok().cloned()),
            );
        }
        while let Some(resources) = queue.pop() {
            let Some(xobjects) = resources
                .get(b"XObject")
                .ok()
                .and_then(|o| deref(doc, o).as_dict().ok())
            else {
                continue;
            };
            for (_, entry) in xobjects.iter() {
                let Ok(id) = entry.as_reference() else {
                    continue;
                };
                if !seen.insert(id) {
                    continue;
                }
                let Some(dict) = doc
                    .get_object(id)
                    .ok()
                    .and_then(|o| o.as_stream().ok())
                    .map(|s| &s.dict)
                else {
                    continue;
                };
                match dict.get(b"Subtype").and_then(Object::as_name) {
                    Ok(b"Image") => {
                        let side = int(doc, dict, b"Width").max(int(doc, dict, b"Height"));
                        let dpi = side as f32 * 72.0 / long_side;
                        found.insert(id, dpi.clamp(72.0, 1200.0));
                    }
                    Ok(b"Form") => {
                        if let Some(r) = dict
                            .get(b"Resources")
                            .ok()
                            .and_then(|o| deref(doc, o).as_dict().ok())
                        {
                            queue.push(r.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    found
}

fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map_or(o, |(_, o)| o)
}

fn int(doc: &Document, dict: &Dictionary, key: &[u8]) -> i64 {
    dict.get(key)
        .ok()
        .and_then(|o| deref(doc, o).as_i64().ok())
        .unwrap_or(0)
}

fn page_long_side(doc: &Document, page_id: ObjectId) -> f32 {
    let mut node = doc.get_dictionary(page_id).ok();
    for _ in 0..32 {
        let Some(dict) = node else { break };
        if let Some(b) = dict
            .get(b"MediaBox")
            .ok()
            .and_then(|o| deref(doc, o).as_array().ok())
            .filter(|b| b.len() == 4)
        {
            let v: Vec<f32> = b
                .iter()
                .map(|o| deref(doc, o).as_float().unwrap_or(0.0))
                .collect();
            return (v[2] - v[0]).abs().max((v[3] - v[1]).abs()).max(1.0);
        }
        node = dict
            .get(b"Parent")
            .and_then(Object::as_reference)
            .ok()
            .and_then(|id| doc.get_dictionary(id).ok());
    }
    842.0
}

/// Components per pixel for the colour spaces whose samples can be read as they are.
fn components(doc: &Document, dict: &Dictionary) -> Option<usize> {
    let space = deref(doc, dict.get(b"ColorSpace").ok()?);
    if let Ok(name) = space.as_name() {
        return match name {
            b"DeviceRGB" => Some(3),
            b"DeviceGray" => Some(1),
            _ => None,
        };
    }
    let parts = space.as_array().ok()?;
    match parts.first()?.as_name().ok()? {
        b"CalRGB" => Some(3),
        b"CalGray" => Some(1),
        b"ICCBased" => {
            let profile = deref(doc, parts.get(1)?).as_stream().ok()?;
            match int(doc, &profile.dict, b"N") {
                1 => Some(1),
                3 => Some(3),
                _ => None,
            }
        }
        _ => None,
    }
}

enum Pixels {
    Colour(RgbImage),
    /// `true` is black.
    BlackWhite(Map<bool>),
}

/// Decode an image, or `None` when it can't be read faithfully and has to stay as it is.
fn decode(doc: &Document, s: &Stream, min_pixels: usize) -> Option<Pixels> {
    let d = &s.dict;
    if [&b"Mask"[..], b"ImageMask", b"Decode"]
        .iter()
        .any(|k| d.has(k))
    {
        return None;
    }
    let (w, h) = (
        usize::try_from(int(doc, d, b"Width")).ok()?,
        usize::try_from(int(doc, d, b"Height")).ok()?,
    );
    if !(min_pixels..=MAX_PIXELS).contains(&w.checked_mul(h)?) {
        return None;
    }
    let n = components(doc, d)?;
    let bits = int(doc, d, b"BitsPerComponent");
    let filter = match d.get(b"Filter").ok().map(|o| deref(doc, o)) {
        None => None,
        Some(Object::Name(f)) => Some(f.as_slice()),
        Some(Object::Array(f)) if f.len() == 1 => Some(f[0].as_name().ok()?),
        Some(_) => return None,
    };
    if filter == Some(b"DCTDecode") {
        use image::ImageDecoder;
        let jpeg = JpegDecoder::new(Cursor::new(&s.content)).ok()?;
        if jpeg.original_color_type() == image::ExtendedColorType::Cmyk8
            || jpeg.dimensions() != (w as u32, h as u32)
        {
            return None;
        }
        let img = image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg).ok()?;
        return Some(Pixels::Colour(img.to_rgb8()));
    }
    let raw = match filter {
        None => s.content.clone(),
        Some(b"FlateDecode" | b"LZWDecode") => s.decompressed_content().ok()?,
        _ => return None,
    };
    if bits == 1 && n == 1 {
        let stride = w.div_ceil(8);
        if raw.len() < stride * h {
            return None;
        }
        let mut map = Map::new(w, h);
        for (i, v) in map.px.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            *v = raw[y * stride + x / 8] >> (7 - x % 8) & 1 == 0;
        }
        return Some(Pixels::BlackWhite(map));
    }
    if bits != 8 || raw.len() < w * h * n {
        return None;
    }
    let rgb = if n == 3 {
        raw[..w * h * 3].to_vec()
    } else {
        raw[..w * h].iter().flat_map(|v| [*v; 3]).collect()
    };
    RgbImage::from_raw(w as u32, h as u32, rgb).map(Pixels::Colour)
}

/// What replaces an image.
enum Replacement {
    Image(Box<Stream>),
    Layers {
        paper: Box<Stream>,
        ink: Option<Box<(Stream, Stream)>>,
    },
    Transparent {
        colour: Box<Stream>,
        /// The new mask, or the reference to the one that stays.
        soft: std::result::Result<Box<Stream>, Object>,
    },
}

/// Shrink a picture with soft transparency. It stays a single picture: its see-through parts have
/// no paper to separate text from. The transparency itself is stored without loss.
fn compress_transparent(
    doc: &Document,
    s: &Stream,
    dpi: f32,
    cfg: LayerSettings,
) -> Option<Replacement> {
    let soft_ref = s.dict.get(b"SMask").ok()?;
    let soft = deref(doc, soft_ref).as_stream().ok()?;
    // With /Matte the colours were blended with a backdrop and must stay in step with the mask
    if soft.dict.has(b"Matte") {
        return None;
    }
    let Pixels::Colour(rgb) = decode(doc, s, MIN_PIXELS)? else {
        return None;
    };
    let (w, h) = scaled(
        rgb.width() as usize,
        rgb.height() as usize,
        dpi,
        cfg.paper_dpi,
    );
    let colour = jpeg_stream(
        &resize(&rgb, w, h),
        cfg.paper_quality,
        SamplingFactor::F_1_1,
    )?;
    let soft_before = soft.content.len();
    let smaller_soft = match decode(doc, soft, 1) {
        Some(Pixels::Colour(levels)) => {
            let (mw, mh) = (levels.width() as usize, levels.height() as usize);
            let (mw, mh) = (mw.min(w), mh.min(h));
            let level: Vec<u8> = resize(&levels, mw, mh).pixels().map(|p| p[0]).collect();
            deflate(&level)
                .filter(|data| data.len() < soft_before)
                .map(|data| image_stream(mw, mh, "DeviceGray", 8, "FlateDecode", data))
        }
        // One-bit and unusual masks are small already: keep them
        _ => None,
    };
    let soft_after = smaller_soft
        .as_ref()
        .map_or(soft_before, |m| m.content.len());
    let (before, after) = (
        s.content.len() + soft_before,
        colour.content.len() + soft_after,
    );
    ((after as f32) < before as f32 * 0.95).then(|| Replacement::Transparent {
        colour: Box::new(colour),
        soft: smaller_soft.map(Box::new).ok_or_else(|| soft_ref.clone()),
    })
}

fn deflate(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(data).ok()?;
    enc.finish().ok()
}

fn compress_image(doc: &Document, s: &Stream, dpi: f32, cfg: LayerSettings) -> Option<Replacement> {
    if s.dict.has(b"SMask") {
        return compress_transparent(doc, s, dpi, cfg);
    }
    let before = s.content.len();
    let rgb = match decode(doc, s, MIN_PIXELS)? {
        Pixels::Colour(rgb) => rgb,
        Pixels::BlackWhite(map) => {
            let new = g4_stream(&map, false)?;
            return (new.content.len() < before).then_some(Replacement::Image(Box::new(new)));
        }
    };
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let layers = split_layers(&rgb, dpi);
    let (pw, ph) = scaled(w, h, dpi, cfg.paper_dpi);
    let paper = jpeg_stream(
        &resize(&layers.paper, pw, ph),
        cfg.paper_quality,
        SamplingFactor::F_2_2,
    )?;
    let mut total = paper.content.len();
    let ink = if layers.mask.px.iter().any(|m| *m) {
        let (iw, ih) = scaled(w, h, dpi, cfg.ink_dpi);
        let mut colour = jpeg_stream(
            &ink_colour(&rgb, &layers.ink, iw, ih),
            cfg.ink_quality,
            SamplingFactor::F_1_1,
        )?;
        colour.dict.set("Interpolate", true);
        let mask = g4_stream(&layers.mask, true)?;
        total += colour.content.len() + mask.content.len();
        Some(Box::new((colour, mask)))
    } else {
        None
    };
    ((total as f32) < before as f32 * 0.95).then_some(Replacement::Layers {
        paper: Box::new(paper),
        ink,
    })
}

/// Split every suitable page image of `doc` into layers. Returns the number of images replaced.
pub(crate) fn compress_scans(doc: &mut Document, cfg: LayerSettings) -> u32 {
    let images: Vec<(ObjectId, f32)> = page_images(doc).into_iter().collect();
    let mut replaced = 0;
    for batch in images.chunks(PARALLEL_IMAGES) {
        let shared = &*doc;
        let done: Vec<(ObjectId, Replacement)> = batch
            .par_iter()
            .filter_map(|(id, dpi)| {
                let s = shared.get_object(*id).ok()?.as_stream().ok()?;
                Some((*id, compress_image(shared, s, *dpi, cfg)?))
            })
            .collect();
        for (id, new) in done {
            let stream = match new {
                Replacement::Image(s) => *s,
                Replacement::Transparent { mut colour, soft } => {
                    let soft = match soft {
                        Ok(mask) => Object::Reference(doc.add_object(*mask)),
                        Err(kept) => kept,
                    };
                    colour.dict.set("SMask", soft);
                    *colour
                }
                Replacement::Layers { paper, ink } => {
                    let mut layers = dictionary! { "Paper" => doc.add_object(*paper) };
                    let mut content = b"/Paper Do".to_vec();
                    if let Some(ink) = ink {
                        let (mut colour, mask) = *ink;
                        colour.dict.set("SMask", doc.add_object(mask));
                        layers.set("Ink", doc.add_object(colour));
                        content.extend_from_slice(b" /Ink Do");
                    }
                    let form = dictionary! {
                        "Type" => "XObject",
                        "Subtype" => "Form",
                        "BBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                        "Resources" => dictionary! { "XObject" => layers },
                    };
                    Stream::new(form, content)
                }
            };
            doc.objects.insert(id, Object::Stream(stream));
            replaced += 1;
        }
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_ignores_thin_strokes() {
        let mut m = Map::<u8>::new(40, 30);
        m.px.fill(240);
        for y in 0..30 {
            m.px[y * 40 + 20] = 10;
        }
        assert!(median(&m, 4).px.iter().all(|v| *v == 240));
    }

    #[test]
    fn median_matches_sorting() {
        let mut m = Map::<u8>::new(23, 17);
        let mut seed = 7u32;
        for v in &mut m.px {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *v = (seed >> 16) as u8;
        }
        let r = 3isize;
        let got = median(&m, r as usize);
        for y in 0..17isize {
            for x in 0..23isize {
                let mut win = Vec::new();
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (sx, sy) = ((x + dx).clamp(0, 22), (y + dy).clamp(0, 16));
                        win.push(m.px[(sy * 23 + sx) as usize]);
                    }
                }
                win.sort_unstable();
                assert_eq!(got.px[(y * 23 + x) as usize], win[win.len() / 2]);
            }
        }
    }

    #[test]
    fn group4_mask_round_trips() {
        let mut m = Map::<bool>::new(77, 31);
        for (i, v) in m.px.iter_mut().enumerate() {
            *v = (i * 7919) % 11 < 4;
        }
        let s = g4_stream(&m, true).unwrap();
        let mut rows = Vec::new();
        fax::decoder::decode_g4(s.content.iter().copied(), 77, Some(31), |line| {
            rows.extend(fax::decoder::pels(line, 77).map(|c| c == Color::Black));
        })
        .unwrap();
        assert_eq!(rows, m.px);
    }

    #[test]
    fn regions_are_eight_connected() {
        let mut m = Map::<bool>::new(6, 3);
        for i in [0, 7, 14, 5] {
            m.px[i] = true; // a diagonal and a lone pixel
        }
        assert_eq!(label(&m).1, 3);
    }
}
