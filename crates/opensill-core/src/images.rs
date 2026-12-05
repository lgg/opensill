//! Local image processing, independent of the desktop shell.
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::{
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    path::Path,
};
const MAX_PIXELS: u64 = 40_000_000;
const MAX_ENCODED: usize = 256 * 1024 * 1024;
const MAX_PDF: usize = 128 * 1024 * 1024;
const MAX_INPUT: u64 = 100 * 1024 * 1024;

// Keep decoder reads and seeks inside the length observed on the opened
// handle, even if another application appends to the image during decoding.
// This avoids buffering a second full encoded copy just to enforce the limit.
struct BoundedInput<R> {
    inner: R,
    len: u64,
    pos: u64,
}
impl<R: Read> Read for BoundedInput<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = (self.len.saturating_sub(self.pos)).min(buf.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        let read = self.inner.read(&mut buf[..count])?;
        self.pos += read as u64;
        Ok(read)
    }
}
impl<R: Seek> Seek for BoundedInput<R> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.pos) + i128::from(n),
            SeekFrom::End(n) => i128::from(self.len) + i128::from(n),
        };
        if next < 0 || next > i128::from(self.len) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Image seek outside input bounds",
            ));
        }
        self.pos = self.inner.seek(SeekFrom::Start(next as u64))?;
        Ok(self.pos)
    }
}

// Enforce the budget before extending the buffer, including encoders that seek.
struct BoundedOutput {
    cursor: Cursor<Vec<u8>>,
    limit: usize,
}
impl BoundedOutput {
    fn new(limit: usize) -> Self {
        Self {
            cursor: Cursor::new(Vec::new()),
            limit,
        }
    }
    fn into_inner(self) -> Vec<u8> {
        self.cursor.into_inner()
    }
    fn len(&self) -> usize {
        self.cursor.get_ref().len()
    }
}
fn output_limit() -> io::Error {
    io::Error::other("Encoded output exceeds size limit")
}
impl Write for BoundedOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self
            .cursor
            .position()
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.limit as u64)
        {
            return Err(output_limit());
        }
        self.cursor.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.cursor.flush()
    }
}
impl Seek for BoundedOutput {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let old = self.cursor.position();
        let next = self.cursor.seek(pos)?;
        if next > self.limit as u64 {
            self.cursor.set_position(old);
            return Err(output_limit());
        }
        Ok(next)
    }
}
pub fn load(path: &Path) -> Result<DynamicImage, String> {
    load_with_size(path).map(|(image, _)| image)
}
/// Return the encoded byte length observed on the very same opened input
/// handle used by the bounded decoder, for accurate compression reporting.
pub fn load_with_size(path: &Path) -> Result<(DynamicImage, u64), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("Choose a regular image file".into());
    }
    let len = metadata.len();
    if len == 0 || len > MAX_INPUT {
        return Err("Image is empty or exceeds 100 MB".into());
    }
    let input = BoundedInput {
        inner: file,
        len,
        pos: 0,
    };
    decode_input(std::io::BufReader::new(input)).map(|image| (image, len))
}
fn decode_input(input: impl io::BufRead + Seek) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::new(input)
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > MAX_PIXELS
        || decoder.total_bytes() > 256 * 1024 * 1024
    {
        return Err("Image exceeds decoded size limit".into());
    }
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    Ok(img)
}
pub fn validate_resize(max_width: u32, max_height: u32) -> Result<(), String> {
    if !(1..=16000).contains(&max_width)
        || !(1..=16000).contains(&max_height)
        || u64::from(max_width) * u64::from(max_height) > MAX_PIXELS
    {
        return Err("Invalid output size".into());
    }
    Ok(())
}
/// Format conversion/compression does not implicitly rescale a source.
pub fn prepare(img: DynamicImage, bounds: Option<(u32, u32)>) -> Result<DynamicImage, String> {
    match bounds {
        Some((width, height)) => resize(img, width, height),
        None => Ok(img),
    }
}
pub fn resize(img: DynamicImage, max_width: u32, max_height: u32) -> Result<DynamicImage, String> {
    validate_resize(max_width, max_height)?;
    if img.width() <= max_width && img.height() <= max_height {
        return Ok(img);
    }
    Ok(img.resize(max_width, max_height, image::imageops::FilterType::Lanczos3))
}
/// Flatten alpha explicitly for formats with no transparency.
fn opaque_rgb(img: &DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    // DynamicImage exposes RGBA8 pixels directly. Avoid allocating an entire
    // intermediate RGBA image before the RGB output (notably for screenshots).
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0;
        let a = u32::from(p[3]);
        image::Rgb([0, 1, 2].map(|i| ((u32::from(p[i]) * a + 255 * (255 - a) + 127) / 255) as u8))
    })
}
pub fn encode(img: &DynamicImage, format: &str, quality: u8) -> Result<Vec<u8>, String> {
    if !(1..=100).contains(&quality) {
        return Err("Quality must be 1–100".into());
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err("Invalid image dimensions".into());
    }
    let mut bytes = BoundedOutput::new(MAX_ENCODED);
    match format {
        "jpg" => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(&opaque_rgb(img))
            .map_err(|e| e.to_string())?,
        "png" => {
            // PNG supports integer samples up to 16 bits, not floating
            // point TIFF samples. Keep integer precision whenever possible.
            match img {
                DynamicImage::ImageRgb32F(_) => {
                    DynamicImage::ImageRgb16(img.to_rgb16()).write_to(&mut bytes, ImageFormat::Png)
                }
                DynamicImage::ImageRgba32F(_) => DynamicImage::ImageRgba16(img.to_rgba16())
                    .write_to(&mut bytes, ImageFormat::Png),
                _ => img.write_to(&mut bytes, ImageFormat::Png),
            }
            .map_err(|e| e.to_string())?;
        }
        "webp" | "bmp" => {
            let codec = if format == "webp" {
                ImageFormat::WebP
            } else {
                ImageFormat::Bmp
            };
            // WebP and BMP encoders expect 8-bit RGB(A) samples. Normalize
            // high bit-depth/float/grayscale inputs rather than failing a
            // supported conversion. Avoid a full clone for RGB8/RGBA8.
            match img {
                DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_) => {
                    img.write_to(&mut bytes, codec)
                }
                _ if img.color().has_alpha() => {
                    DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut bytes, codec)
                }
                _ => DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut bytes, codec),
            }
            .map_err(|e| e.to_string())?;
        }
        _ => return Err("Unsupported format".into()),
    }
    Ok(bytes.into_inner())
}
/// Single-page-per-image PDF, with JPEG streams and an explicit cross-reference table.
/// Uses bounded page sizes and writes no source filenames or metadata.
pub fn pdf(images: &[DynamicImage], quality: u8) -> Result<Vec<u8>, String> {
    pdf_iter(images.len(), images.iter().map(Ok::<_, String>), quality)
}
/// Consume pages incrementally so a batch need not retain all decoded images.
pub fn pdf_iter<T: std::borrow::Borrow<DynamicImage>>(
    count: usize,
    images: impl IntoIterator<Item = Result<T, String>>,
    quality: u8,
) -> Result<Vec<u8>, String> {
    if !(1..=20).contains(&count) {
        return Err("Choose 1–20 images".into());
    }
    if !(1..=100).contains(&quality) {
        return Err("Invalid PDF quality".into());
    }
    let mut out = BoundedOutput::new(MAX_PDF);
    out.write_all(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")
        .map_err(|e| e.to_string())?;
    let mut offsets = vec![0usize];
    fn object(
        out: &mut BoundedOutput,
        offsets: &mut Vec<usize>,
        id: usize,
        parts: &[&[u8]],
    ) -> Result<(), String> {
        if id != offsets.len() {
            return Err("PDF object order".into());
        }
        // Reserve conservatively for the object delimiters before writing any body.
        let size = parts
            .iter()
            .try_fold(64usize, |n, p| n.checked_add(p.len()))
            .ok_or("PDF size overflow")?;
        if size > MAX_PDF.saturating_sub(out.len()) {
            return Err("PDF exceeds output limit".into());
        }
        offsets.push(out.len());
        write!(out, "{id} 0 obj\n").map_err(|e| e.to_string())?;
        for part in parts {
            out.write_all(part).map_err(|e| e.to_string())?;
        }
        out.write_all(b"\nendobj\n").map_err(|e| e.to_string())
    }
    object(
        &mut out,
        &mut offsets,
        1,
        &[b"<< /Type /Catalog /Pages 2 0 R >>"],
    )?;
    let kids = (0..count)
        .map(|i| format!("{} 0 R", 3 + i * 3))
        .collect::<Vec<_>>()
        .join(" ");
    object(
        &mut out,
        &mut offsets,
        2,
        &[format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>").as_bytes()],
    )?;
    let mut pages = images.into_iter();
    let mut pixels = 0u64;
    for i in 0..count {
        let owned = pages.next().ok_or("Missing PDF page")??;
        let img = owned.borrow();
        let id = 3 + i * 3;
        let (w, h) = img.dimensions();
        pixels = pixels
            .checked_add(u64::from(w) * u64::from(h))
            .ok_or("PDF dimensions overflow")?;
        if w == 0 || h == 0 || pixels > MAX_PIXELS {
            return Err("Invalid PDF image dimensions or total pixel limit".into());
        }
        let scale = (595.0 / f64::from(w)).min(842.0 / f64::from(h)).min(1.0);
        let (pw, ph) = (f64::from(w) * scale, f64::from(h) * scale);
        let page=format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",id+1,id+2);
        object(&mut out, &mut offsets, id, &[page.as_bytes()])?;
        let jpeg = encode(img, "jpg", quality)?;
        let header=format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",jpeg.len());
        object(
            &mut out,
            &mut offsets,
            id + 1,
            &[header.as_bytes(), &jpeg, b"\nendstream"],
        )?;
        let content = format!("q {pw:.3} 0 0 {ph:.3} 0 0 cm /Im0 Do Q\n");
        let stream = format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        );
        object(&mut out, &mut offsets, id + 2, &[stream.as_bytes()])?;
    }
    if pages.next().is_some() {
        return Err("Unexpected extra PDF page".into());
    }
    let xref = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", offsets.len()).map_err(|e| e.to_string())?;
    for offset in &offsets[1..] {
        writeln!(out, "{offset:010} 00000 n ").map_err(|e| e.to_string())?;
    }
    write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        offsets.len()
    )
    .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_preserves_aspect() {
        let i = DynamicImage::new_rgb8(100, 50);
        let r = resize(i, 20, 20).unwrap();
        assert_eq!(r.dimensions(), (20, 10));
    }
    #[test]
    fn converts_high_bit_depth_and_grayscale_to_compatible_formats() {
        let rgba = DynamicImage::ImageRgba16(image::ImageBuffer::from_pixel(
            2,
            2,
            image::Rgba([65535u16, 0, 32768, 32768]),
        ));
        let gray = DynamicImage::ImageLuma16(image::ImageBuffer::from_pixel(
            2,
            2,
            image::Luma([32768u16]),
        ));
        for source in [&rgba, &gray] {
            for format in ["webp", "bmp"] {
                let decoded =
                    image::load_from_memory(&encode(source, format, 100).unwrap()).unwrap();
                assert_eq!(decoded.dimensions(), (2, 2));
                assert_eq!(
                    decoded.to_rgb8().get_pixel(0, 0),
                    source.to_rgb8().get_pixel(0, 0),
                    "{format}"
                );
            }
            let decoded = image::load_from_memory(&encode(source, "png", 100).unwrap()).unwrap();
            assert_eq!(decoded.color(), source.color());
            assert_eq!(decoded.to_rgba16(), source.to_rgba16());
        }
        let float = DynamicImage::ImageRgb32F(image::ImageBuffer::from_pixel(
            2,
            2,
            image::Rgb([1.0f32, 0.0, 0.5]),
        ));
        let decoded = image::load_from_memory(&encode(&float, "png", 100).unwrap()).unwrap();
        assert_eq!(decoded.to_rgb16(), float.to_rgb16());
    }
    #[test]
    fn codec_roundtrip() {
        let i = DynamicImage::new_rgb8(16, 8);
        for f in ["jpg", "png", "webp", "bmp"] {
            let b = encode(&i, f, 80).unwrap();
            assert_eq!(image::load_from_memory(&b).unwrap().dimensions(), (16, 8));
        }
        assert!(encode(&i, "exe", 80).is_err());
    }
    #[test]
    fn pdf_cross_reference() {
        let b = pdf(&[DynamicImage::new_rgb8(20, 10)], 80).unwrap();
        assert!(b.starts_with(b"%PDF-1.4"));
        let s = String::from_utf8_lossy(&b);
        assert!(s.contains("/Count 1"));
        assert!(s.ends_with("%%EOF\n"));
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;
    #[test]
    fn transparent_pixels_flatten_to_white() {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([1, 2, 3, 0]),
        ));
        assert_eq!(opaque_rgb(&img).get_pixel(0, 0).0, [255, 255, 255]);
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([255, 0, 0, 128]),
        ));
        assert_eq!(opaque_rgb(&img).get_pixel(0, 0).0, [255, 127, 127]);
    }
    #[test]
    fn invalid_bounds_are_rejected() {
        assert!(validate_resize(0, 100).is_err());
        assert!(validate_resize(16000, 16000).is_err());
        assert!(pdf(&[DynamicImage::new_rgb8(0, 1)], 80).is_err());
    }
}

#[cfg(test)]
mod streamed_pdf_tests {
    use super::*;
    #[test]
    fn validates_page_count_and_propagates_decode_errors() {
        let page = || Ok(DynamicImage::new_rgb8(10, 10));
        assert!(pdf_iter(2, [page()], 80).is_err());
        assert!(pdf_iter(1, [page(), page()], 80).is_err());
        assert_eq!(
            pdf_iter(2, [page(), Err("decode failed".into())], 80).unwrap_err(),
            "decode failed"
        );
        let out = pdf_iter(2, [page(), page()], 80).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("/Count 2"));
    }
}

#[cfg(test)]
mod output_budget_tests {
    use super::*;
    #[test]
    fn bounded_writer_rejects_growth_before_allocation() {
        let mut out = BoundedOutput::new(8);
        out.write_all(b"1234").unwrap();
        assert!(out.write_all(b"56789").is_err());
        assert_eq!(out.len(), 4);
        assert_eq!(out.seek(SeekFrom::Current(0)).unwrap(), 4);
        assert!(out.seek(SeekFrom::Start(9)).is_err());
        assert_eq!(out.seek(SeekFrom::Current(0)).unwrap(), 4);
        out.seek(SeekFrom::Start(7)).unwrap();
        out.write_all(b"x").unwrap();
        assert!(out.write_all(b"y").is_err());
        assert_eq!(out.into_inner(), b"1234\0\0\0x");
    }
    #[test]
    fn rejects_empty_image_before_encoding() {
        assert!(encode(&DynamicImage::new_rgb8(0, 1), "png", 100).is_err());
    }
    #[test]
    fn pdf_offsets_point_to_actual_objects() {
        let b = pdf(
            &[DynamicImage::new_rgb8(2, 2), DynamicImage::new_rgb8(3, 3)],
            80,
        )
        .unwrap();
        let marker = b"startxref\n";
        let pos = b.windows(marker.len()).rposition(|w| w == marker).unwrap() + marker.len();
        let end = b[pos..].iter().position(|&x| x == b'\n').unwrap() + pos;
        let xref: usize = std::str::from_utf8(&b[pos..end]).unwrap().parse().unwrap();
        let table = std::str::from_utf8(&b[xref..]).unwrap();
        assert!(table.starts_with("xref\n0 9\n"));
        for (i, line) in table.lines().skip(3).take(8).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(b[offset..].starts_with(format!("{} 0 obj\n", i + 1).as_bytes()));
        }
    }
}

#[cfg(test)]
mod optional_resize_tests {
    use super::*;
    #[test]
    fn conversion_can_preserve_dimensions_and_resize_is_explicit() {
        let image = DynamicImage::new_rgba8(320, 200);
        assert_eq!(
            prepare(image.clone(), None).unwrap().dimensions(),
            (320, 200)
        );
        assert_eq!(
            prepare(image.clone(), Some((160, 160)))
                .unwrap()
                .dimensions(),
            (160, 100)
        );
        assert_eq!(
            prepare(image.clone(), Some((640, 640)))
                .unwrap()
                .dimensions(),
            (320, 200)
        );
        assert!(prepare(image, Some((0, 160))).is_err());
    }
}

#[cfg(test)]
mod bounded_input_tests {
    use super::*;
    #[test]
    fn decoder_cannot_read_appended_bytes_or_seek_past_observed_length() {
        let mut input = BoundedInput {
            inner: Cursor::new(b"abcdAPPENDED".to_vec()),
            len: 4,
            pos: 0,
        };
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"abcd");
        assert_eq!(input.seek(SeekFrom::End(-2)).unwrap(), 2);
        assert!(input.seek(SeekFrom::Current(3)).is_err());
        assert!(input.seek(SeekFrom::Start(u64::MAX)).is_err());
        assert!(input.seek(SeekFrom::End(i64::MIN)).is_err());
        assert_eq!(input.seek(SeekFrom::Current(0)).unwrap(), 2);
        bytes.clear();
        input.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"cd");
    }
    #[test]
    fn short_input_and_empty_reads_remain_well_defined() {
        let mut input = BoundedInput {
            inner: Cursor::new(b"ab".to_vec()),
            len: 4,
            pos: 0,
        };
        assert_eq!(input.read(&mut []).unwrap(), 0);
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"ab");
        assert_eq!(input.seek(SeekFrom::Current(0)).unwrap(), 2);
    }
    #[test]
    fn supported_formats_decode_through_the_bounded_reader() {
        let original = DynamicImage::new_rgba8(16, 8);
        for format in ["jpg", "png", "webp", "bmp"] {
            let mut encoded = encode(&original, format, 80).unwrap();
            let len = encoded.len() as u64;
            encoded.extend_from_slice(b"ignored append");
            let input = BoundedInput {
                inner: Cursor::new(encoded),
                len,
                pos: 0,
            };
            assert_eq!(
                decode_input(io::BufReader::new(input))
                    .unwrap()
                    .dimensions(),
                (16, 8),
                "{format}"
            );
        }
        let png = encode(&original, "png", 80).unwrap();
        let input = BoundedInput {
            inner: Cursor::new(png),
            len: 8,
            pos: 0,
        };
        assert!(decode_input(io::BufReader::new(input)).is_err());
    }
    #[test]
    fn pixel_conversion_preserves_alpha_flattening_for_non_rgba8() {
        let img = DynamicImage::ImageLumaA8(image::GrayAlphaImage::from_pixel(
            1,
            1,
            image::LumaA([0, 128]),
        ));
        assert_eq!(opaque_rgb(&img).get_pixel(0, 0).0, [127, 127, 127]);
    }
}
