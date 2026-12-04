use exif::{In, Tag, Value};
use img_parts::jpeg::{Jpeg, markers};
use img_parts::png::Png;
use img_parts::{Bytes, ImageEXIF};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// Maximum accepted width or height, checked before any pixel work.
const MAX_DIMENSION: u32 = 8192;

/// Fully processed canonical bytes and their derived metadata.
pub struct Prepared {
    pub canonical: Vec<u8>,
    pub hash: String,
    pub size_bytes: u64,
    pub mime_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Strips sensitive metadata and returns canonical bytes ready for storage.
///
/// The canonical bytes are what get hashed, so deduplication is stable even
/// for sources that differ only in metadata.
pub fn process(raw: Vec<u8>) -> Result<Prepared> {
    let kind = infer::get(&raw).ok_or(Error::UnsupportedMedia)?;

    match kind.mime_type() {
        "image/jpeg" => process_jpeg(raw),
        "image/png" => process_png(raw),
        _ => Err(Error::UnsupportedMedia),
    }
}

fn process_jpeg(raw: Vec<u8>) -> Result<Prepared> {
    let mut jpeg = Jpeg::from_bytes(raw.into())?;

    let (width, height) = jpeg.dimensions().ok_or(Error::InvalidImage)?;
    let (width, height) = (width as u32, height as u32);
    check_dimensions(width, height)?;

    let orientation = read_orientation(jpeg.exif());

    // Drop EXIF/XMP (APP1), IPTC/Photoshop (APP13), and comments, keeping the
    // color-relevant APP0, APP2 (ICC), and APP14 segments intact.
    jpeg.segments_mut().retain(|segment| {
        !matches!(
            segment.marker(),
            markers::APP1 | markers::APP13 | markers::COM
        )
    });

    if let Some(orientation) = orientation {
        jpeg.set_exif(Some(Bytes::from(minimal_exif(orientation)?)));
    }

    let mut canonical = Vec::new();
    jpeg.encoder().write_to(&mut canonical)?;

    finish(canonical, "image/jpeg", width, height)
}

fn process_png(raw: Vec<u8>) -> Result<Prepared> {
    let mut png = Png::from_bytes(raw.into())?;

    let (width, height) = png.dimensions().ok_or(Error::InvalidImage)?;
    check_dimensions(width, height)?;

    let orientation = read_orientation(png.exif());

    png.remove_chunks_by_type(*b"eXIf");
    png.remove_chunks_by_type(*b"tEXt");
    png.remove_chunks_by_type(*b"zTXt");
    png.remove_chunks_by_type(*b"iTXt");

    if let Some(orientation) = orientation {
        png.set_exif(Some(Bytes::from(minimal_exif(orientation)?)));
    }

    let mut canonical = Vec::new();
    png.encoder().write_to(&mut canonical)?;

    finish(canonical, "image/png", width, height)
}

fn check_dimensions(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidImage);
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::ImageTooLarge);
    }
    Ok(())
}

fn read_orientation(exif: Option<Bytes>) -> Option<u16> {
    let data = exif?;
    let parsed = exif::Reader::new().read_raw(data.to_vec()).ok()?;
    let field = parsed.get_field(Tag::Orientation, In::PRIMARY)?;
    field.value.get_uint(0).map(|value| value as u16)
}

fn minimal_exif(orientation: u16) -> Result<Vec<u8>> {
    let field = exif::Field {
        tag: Tag::Orientation,
        ifd_num: In::PRIMARY,
        value: Value::Short(vec![orientation]),
    };

    let mut writer = exif::experimental::Writer::new();
    writer.push_field(&field);

    let mut buf = std::io::Cursor::new(Vec::new());
    writer.write(&mut buf, false)?;
    Ok(buf.into_inner())
}

fn finish(
    canonical: Vec<u8>,
    mime_type: &'static str,
    width: u32,
    height: u32,
) -> Result<Prepared> {
    let digest = Sha256::digest(&canonical);
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();

    Ok(Prepared {
        size_bytes: canonical.len() as u64,
        canonical,
        hash,
        mime_type,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use img_parts::png::PngChunk;

    #[test]
    fn hash_is_lowercase_hex_of_canonical_bytes() {
        let prepared = finish(b"canonical".to_vec(), "image/png", 1, 1).unwrap();
        let expected = {
            let digest = Sha256::digest(b"canonical");
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(prepared.hash, expected);
        assert_eq!(prepared.hash.len(), 64);
        assert!(prepared.hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn jpeg_strips_metadata_and_keeps_orientation() {
        let prepared = process(test_jpeg()).unwrap();
        let canonical = prepared.canonical;

        let jpeg = Jpeg::from_bytes(canonical.clone().into()).unwrap();
        let exif = jpeg.exif().expect("minimal EXIF should be re-injected");
        let parsed = exif::Reader::new().read_raw(exif.to_vec()).unwrap();

        let orientation = parsed.get_field(Tag::Orientation, In::PRIMARY).unwrap();
        assert_eq!(orientation.value.get_uint(0), Some(6));
        assert!(
            parsed
                .fields()
                .all(|field| field.tag.context() != exif::Context::Gps)
        );

        assert!(!contains(&canonical, b"XMP_SECRET"));
        assert!(!contains(&canonical, b"IPTC_SECRET"));
        assert!(!contains(&canonical, b"COMMENT_SECRET"));
        assert!(canonical.ends_with(b"\x01\x02\x03\xff\xd9"));
    }

    #[test]
    fn png_strips_text_and_exif_metadata() {
        let prepared = process(test_png()).unwrap();
        let canonical = prepared.canonical;

        let png = Png::from_bytes(canonical.clone().into()).unwrap();
        let exif = png.exif().expect("minimal EXIF should be re-injected");
        let parsed = exif::Reader::new().read_raw(exif.to_vec()).unwrap();

        let orientation = parsed.get_field(Tag::Orientation, In::PRIMARY).unwrap();
        assert_eq!(orientation.value.get_uint(0), Some(6));
        assert!(
            parsed
                .fields()
                .all(|field| field.tag.context() != exif::Context::Gps)
        );

        assert!(!contains(&canonical, b"TEXT_SECRET"));
        assert!(!contains(&canonical, b"ZTXT_SECRET"));
        assert!(!contains(&canonical, b"ITXT_SECRET"));
        assert!(contains(&canonical, b"pixeldata"));
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0xFF, marker];
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn test_exif_tiff() -> Vec<u8> {
        // IFD0: Orientation = 6 and a GPSInfo pointer to a GPS IFD.
        let gps_offset = 38u32;
        let mut tiff = b"MM\x00\x2a".to_vec();
        tiff.extend_from_slice(&8u32.to_be_bytes());

        tiff.extend_from_slice(&2u16.to_be_bytes());
        tiff.extend_from_slice(&0x0112u16.to_be_bytes());
        tiff.extend_from_slice(&3u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&[0x00, 0x06, 0x00, 0x00]);
        tiff.extend_from_slice(&0x8825u16.to_be_bytes());
        tiff.extend_from_slice(&4u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&gps_offset.to_be_bytes());
        tiff.extend_from_slice(&0u32.to_be_bytes());

        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x0001u16.to_be_bytes());
        tiff.extend_from_slice(&2u16.to_be_bytes());
        tiff.extend_from_slice(&2u32.to_be_bytes());
        tiff.extend_from_slice(b"N\x00\x00\x00");
        tiff.extend_from_slice(&0u32.to_be_bytes());

        tiff
    }

    fn test_jpeg() -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        out.extend(segment(
            0xE0,
            b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00",
        ));

        let mut exif = b"Exif\x00\x00".to_vec();
        exif.extend(test_exif_tiff());
        out.extend(segment(0xE1, &exif));
        out.extend(segment(
            0xE1,
            b"http://ns.adobe.com/xap/1.0/\x00<x:xmpmeta>XMP_SECRET</x:xmpmeta>",
        ));
        out.extend(segment(0xED, b"Photoshop 3.0\x00IPTC_SECRET"));
        out.extend(segment(0xFE, b"COMMENT_SECRET"));

        let sof = b"\x08\x00\x01\x00\x01\x03\x01\x11\x00\x02\x11\x01\x03\x11\x01";
        out.extend(segment(0xC0, sof));
        out.extend(segment(0xDA, b"\x03\x01\x00\x02\x11\x03\x11\x00\x3f\x00"));
        out.extend_from_slice(b"\x01\x02\x03\xff\xd9");
        out
    }

    fn png_chunk(kind: [u8; 4], contents: &[u8]) -> Vec<u8> {
        let chunk = PngChunk::new(kind, Bytes::copy_from_slice(contents));
        let mut out = Vec::new();
        chunk.encoder().write_to(&mut out).unwrap();
        out
    }

    fn test_png() -> Vec<u8> {
        let mut out = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
        out.extend(png_chunk(
            *b"IHDR",
            b"\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00",
        ));
        out.extend(png_chunk(*b"eXIf", &test_exif_tiff()));
        out.extend(png_chunk(*b"tEXt", b"Comment\x00TEXT_SECRET"));
        out.extend(png_chunk(*b"zTXt", b"Comment\x00\x00ZTXT_SECRET"));
        out.extend(png_chunk(
            *b"iTXt",
            b"Comment\x00\x00\x00\x00\x00ITXT_SECRET",
        ));
        out.extend(png_chunk(*b"IDAT", b"pixeldata"));
        out.extend(png_chunk(*b"IEND", b""));
        out
    }
}
