// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Conversion of cached textures to Windows Bitmap files.

use std::fmt;

use flate2::{Decompress, FlushDecompress, Status};

use crate::cache::CHex;

pub const GR_RGBA8: u32 = 0x8058;
pub const GR_RGB: u32 = 0x1907;
pub const GR_RGBA4: u32 = 0x8056;
pub const GR_RGB5_A1: u32 = 0x8057;
pub const GR_BGRA: u32 = 0x80e1;
pub const GR_TEXFMT_GZ: u32 = 0x8000_0000;

const BMP_HEADER_SIZE: usize = 54;
const BMP_HEADER_V5_SIZE: usize = 138;
const BMP_FILE_HEADER_SIZE: usize = 14;

fn bmp_header_size(v5: bool) -> usize {
    if v5 {
        BMP_HEADER_V5_SIZE
    } else {
        BMP_HEADER_SIZE
    }
}

/// Reasons why a single texture could not be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    InvalidFilesize,
    UnsupportedFormat(u32),
    TooLarge,
    SizeMismatch,
    Decompress,
    DecompressedSize,
    OutOfMemory,
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConvertError::InvalidFilesize => write!(f, "Invalid filesize"),
            ConvertError::UnsupportedFormat(format) => {
                write!(f, "Unsupported format {}", CHex((*format).into()))
            }
            ConvertError::TooLarge => write!(f, "Too large texture for bmp export"),
            ConvertError::SizeMismatch => {
                write!(f, "Expected size of file is not the actual file size")
            }
            ConvertError::Decompress => write!(f, "Failure during decompressing"),
            ConvertError::DecompressedSize => write!(f, "Decompressed file has wrong filesize"),
            ConvertError::OutOfMemory => write!(f, "Could not allocate memory for the image"),
        }
    }
}

impl std::error::Error for ConvertError {}

/// Allocate a buffer without aborting the process when memory is exhausted.
fn alloc(capacity: usize) -> Result<Vec<u8>, ConvertError> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(capacity)
        .map_err(|_| ConvertError::OutOfMemory)?;
    Ok(buf)
}

/// Texture as stored in the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Texture<'a> {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub data: &'a [u8],
}

fn bytes_per_pixel(format: u32) -> Option<u64> {
    match format {
        GR_RGBA8 => Some(4),
        GR_RGB | GR_RGBA4 | GR_RGB5_A1 => Some(2),
        _ => None,
    }
}

/// Size of the uncompressed image data for a texture format.
pub fn content_length(format: u32, width: u32, height: u32) -> Result<u64, ConvertError> {
    let bpp =
        bytes_per_pixel(format & !GR_TEXFMT_GZ).ok_or(ConvertError::UnsupportedFormat(format))?;
    u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(bpp))
        .ok_or(ConvertError::TooLarge)
}

/// Size of a 32 bit BMP file, if it can be stored.
fn bmp_file_size(width: u32, height: u32, v5: bool) -> Result<u32, ConvertError> {
    u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|size| size.checked_add(bmp_header_size(v5) as u64))
        .and_then(|size| u32::try_from(size).ok())
        .ok_or(ConvertError::TooLarge)
}

/// Inflate zlib data which must decompress to exactly `expected` bytes.
pub fn decompress(input: &[u8], expected: u64) -> Result<Vec<u8>, ConvertError> {
    let mut inflate = Decompress::new(true);
    let mut out = Vec::new();
    // fixed size chunks keep the allocation proportional to the real output
    // instead of trusting the size from the header
    let mut chunk = vec![0u8; 64 * 1024];

    loop {
        let in_before = inflate.total_in();
        let out_before = inflate.total_out();
        let consumed = usize::try_from(in_before).map_err(|_| ConvertError::Decompress)?;

        let status = inflate
            .decompress(&input[consumed..], &mut chunk, FlushDecompress::None)
            .map_err(|_| ConvertError::Decompress)?;

        let produced = (inflate.total_out() - out_before) as usize;
        out.try_reserve(produced)
            .map_err(|_| ConvertError::OutOfMemory)?;
        out.extend_from_slice(&chunk[..produced]);
        if out.len() as u64 > expected {
            return Err(ConvertError::DecompressedSize);
        }

        match status {
            Status::StreamEnd => break,
            _ if produced == 0 && inflate.total_in() == in_before => {
                return Err(ConvertError::Decompress);
            }
            _ => {}
        }
    }

    if out.len() as u64 != expected {
        return Err(ConvertError::DecompressedSize);
    }

    Ok(out)
}

fn expand_16bit(src: &[u8], out: &mut Vec<u8>, to_argb: impl Fn(u32) -> u32) {
    out.extend(
        src.chunks_exact(2)
            .flat_map(|px| to_argb(u32::from(u16::from_le_bytes([px[0], px[1]]))).to_le_bytes()),
    );
}

fn r5g6b5_to_argb(raw: u32) -> u32 {
    let mut r = (raw & 0xf800) >> 8;
    r |= r >> 5;
    let mut g = (raw & 0x07e0) >> 3;
    g |= g >> 6;
    let mut b = (raw & 0x001f) << 3;
    b |= b >> 5;
    (0xff << 24) | (r << 16) | (g << 8) | b
}

fn r5g5b5a1_to_argb(raw: u32) -> u32 {
    let mut r = (raw & 0xf800) >> 8;
    r |= r >> 5;
    let mut g = (raw & 0x07c0) >> 3;
    g |= g >> 5;
    let mut b = (raw & 0x003e) << 2;
    b |= b >> 5;
    let a = (raw & 0x0001) * 0xff;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn r4g4b4a4_to_argb(raw: u32) -> u32 {
    let mut r = (raw & 0xf000) >> 8;
    r |= r >> 4;
    let mut g = (raw & 0x0f00) >> 4;
    g |= g >> 4;
    let mut b = raw & 0x00f0;
    b |= b >> 4;
    let mut a = (raw & 0x000f) << 4;
    a |= a >> 4;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Append image data converted to 32 bit BGRA (little endian ARGB).
pub fn to_bgra(format: u32, src: &[u8], out: &mut Vec<u8>) -> Result<(), ConvertError> {
    match format {
        GR_RGB => expand_16bit(src, out, r5g6b5_to_argb),
        GR_RGB5_A1 => expand_16bit(src, out, r5g5b5a1_to_argb),
        GR_RGBA4 => expand_16bit(src, out, r4g4b4a4_to_argb),
        GR_RGBA8 => out.extend(
            src.chunks_exact(4)
                .flat_map(|px| [px[2], px[1], px[0], px[3]]),
        ),
        _ => return Err(ConvertError::UnsupportedFormat(format)),
    }
    Ok(())
}

fn put_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Build a bottom-up 32 bit Windows Bitmap from top-down, uncompressed
/// image data.
///
/// The V5 header adds the bit masks needed by ImageMagick to pick up the
/// alpha channel.
pub fn bmp(
    width: u32,
    height: u32,
    format: u32,
    data: &[u8],
    v5: bool,
) -> Result<Vec<u8>, ConvertError> {
    let header_size = bmp_header_size(v5);
    let file_size = bmp_file_size(width, height, v5)?;
    let data_size = file_size - header_size as u32;

    if format & GR_TEXFMT_GZ != 0 {
        return Err(ConvertError::UnsupportedFormat(format));
    }
    let expected = content_length(format, width, height)?;
    if data.len() as u64 != expected {
        return Err(ConvertError::SizeMismatch);
    }

    let mut buf = alloc(file_size as usize)?;
    put_u16(&mut buf, 0x4d42); // "BM"
    put_u32(&mut buf, file_size);
    put_u32(&mut buf, 0); // reserved
    put_u32(&mut buf, header_size as u32); // data offset
    put_u32(&mut buf, (header_size - BMP_FILE_HEADER_SIZE) as u32);
    put_u32(&mut buf, width);
    put_u32(&mut buf, height);
    put_u16(&mut buf, 1); // planes
    put_u16(&mut buf, 32); // bits per pixel
    put_u32(&mut buf, if v5 { 3 } else { 0 }); // BI_BITFIELDS or BI_RGB
    put_u32(&mut buf, data_size);
    put_u32(&mut buf, 2835); // horizontal resolution, 72 DPI
    put_u32(&mut buf, 2835); // vertical resolution, 72 DPI
    put_u32(&mut buf, 0); // colors
    put_u32(&mut buf, 0); // important colors

    if v5 {
        for value in [
            0x00ff_0000, // red mask
            0x0000_ff00, // green mask
            0x0000_00ff, // blue mask
            0xff00_0000, // alpha mask
            0x7352_4742, // color space "sRGB"
            0x0000_0000, // CIEXYZ red
            0x0000_0000,
            0xfc1e_b854,
            0x0000_0000, // CIEXYZ green
            0x0000_0000,
            0xfc66_6666,
            0x0000_0000, // CIEXYZ blue
            0x0000_0000,
            0xff28_f5c4,
            0, // gamma red
            0, // gamma green
            0, // gamma blue
            4, // intent
            4, // profile data offset
            4, // profile data size
            0, // reserved
        ] {
            put_u32(&mut buf, value);
        }
    }
    debug_assert_eq!(buf.len(), header_size);

    if !data.is_empty() {
        // fits because each line is at most as large as the whole image
        let line_size = (expected / u64::from(height)) as usize;
        for line in data.chunks_exact(line_size).rev() {
            to_bgra(format, line, &mut buf)?;
        }
    }
    debug_assert_eq!(buf.len(), file_size as usize);

    Ok(buf)
}

/// Convert a cached texture to a Windows Bitmap file.
pub fn prepare(texture: &Texture<'_>, bitmapv5: bool) -> Result<Vec<u8>, ConvertError> {
    let expected = content_length(texture.format, texture.width, texture.height)?;

    // checked before decompressing or converting to avoid building huge
    // buffers for nothing. The BMP is never smaller than the image data.
    bmp_file_size(texture.width, texture.height, bitmapv5)?;

    let mut format = texture.format;
    let decompressed;
    let data = if format & GR_TEXFMT_GZ != 0 {
        format &= !GR_TEXFMT_GZ;
        decompressed = decompress(texture.data, expected)?;
        &decompressed[..]
    } else {
        if expected != texture.data.len() as u64 {
            return Err(ConvertError::SizeMismatch);
        }
        texture.data
    };

    bmp(texture.width, texture.height, format, data, bitmapv5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    fn convert(format: u32, src: &[u8]) -> Result<Vec<u8>, ConvertError> {
        let mut out = Vec::new();
        to_bgra(format, src, &mut out)?;
        Ok(out)
    }

    fn u32_at(buf: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap())
    }

    fn u16_at(buf: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes(buf[offset..offset + 2].try_into().unwrap())
    }

    #[test]
    fn alloc_failure_is_an_error() {
        assert_eq!(alloc(usize::MAX), Err(ConvertError::OutOfMemory));
        assert!(alloc(16).unwrap().capacity() >= 16);
    }

    #[test]
    fn content_length_per_format() {
        assert_eq!(content_length(GR_RGBA8, 3, 5), Ok(60));
        assert_eq!(content_length(GR_RGB, 3, 5), Ok(30));
        assert_eq!(content_length(GR_RGBA4, 3, 5), Ok(30));
        assert_eq!(content_length(GR_RGB5_A1, 3, 5), Ok(30));
        assert_eq!(content_length(GR_RGBA8 | GR_TEXFMT_GZ, 3, 5), Ok(60));
        assert_eq!(content_length(GR_RGBA8, 0, 5), Ok(0));
    }

    #[test]
    fn content_length_does_not_overflow() {
        assert_eq!(
            content_length(GR_RGB, u32::MAX, 0x7fff_ffff),
            Ok(u64::from(u32::MAX) * 0x7fff_ffff * 2)
        );
        assert_eq!(
            content_length(GR_RGBA8, u32::MAX, u32::MAX),
            Err(ConvertError::TooLarge)
        );
    }

    #[test]
    fn content_length_unsupported() {
        assert_eq!(
            content_length(GR_BGRA, 1, 1),
            Err(ConvertError::UnsupportedFormat(GR_BGRA))
        );
        assert_eq!(
            content_length(0x1234 | GR_TEXFMT_GZ, 1, 1),
            Err(ConvertError::UnsupportedFormat(0x8000_1234))
        );
    }

    #[test]
    fn r5g6b5() {
        assert_eq!(r5g6b5_to_argb(0x0000), 0xff00_0000);
        assert_eq!(r5g6b5_to_argb(0xffff), 0xffff_ffff);
        assert_eq!(r5g6b5_to_argb(0xf800), 0xffff_0000);
        assert_eq!(r5g6b5_to_argb(0x07e0), 0xff00_ff00);
        assert_eq!(r5g6b5_to_argb(0x001f), 0xff00_00ff);
        assert_eq!(r5g6b5_to_argb(0x8410), 0xff84_8284);
    }

    #[test]
    fn r5g5b5a1() {
        assert_eq!(r5g5b5a1_to_argb(0x0000), 0x0000_0000);
        assert_eq!(r5g5b5a1_to_argb(0x0001), 0xff00_0000);
        assert_eq!(r5g5b5a1_to_argb(0xffff), 0xffff_ffff);
        assert_eq!(r5g5b5a1_to_argb(0xf800), 0x00ff_0000);
        assert_eq!(r5g5b5a1_to_argb(0x07c0), 0x0000_ff00);
        assert_eq!(r5g5b5a1_to_argb(0x003e), 0x0000_00ff);
    }

    #[test]
    fn r4g4b4a4() {
        assert_eq!(r4g4b4a4_to_argb(0x0000), 0x0000_0000);
        assert_eq!(r4g4b4a4_to_argb(0xffff), 0xffff_ffff);
        assert_eq!(r4g4b4a4_to_argb(0x1234), 0x4411_2233);
    }

    #[test]
    fn to_bgra_byte_order() {
        assert_eq!(
            convert(GR_RGBA8, &[1, 2, 3, 4, 5, 6, 7, 8]),
            Ok(vec![3, 2, 1, 4, 7, 6, 5, 8])
        );
        assert_eq!(
            convert(GR_RGBA4, &[0x34, 0x12]),
            Ok(vec![0x33, 0x22, 0x11, 0x44])
        );
        assert_eq!(
            convert(GR_RGB, &[0x00, 0xf8]),
            Ok(vec![0x00, 0x00, 0xff, 0xff])
        );
        assert_eq!(
            convert(GR_RGB5_A1, &[0x3f, 0x00]),
            Ok(vec![0xff, 0x00, 0x00, 0xff])
        );
        assert_eq!(convert(GR_RGB, &[]), Ok(vec![]));
        assert_eq!(
            convert(GR_BGRA, &[0; 4]),
            Err(ConvertError::UnsupportedFormat(GR_BGRA))
        );
    }

    #[test]
    fn bmp_v3_header() {
        let data: Vec<u8> = (0..2 * 3 * 4).collect();
        let bmp = bmp(2, 3, GR_RGBA8, &data, false).unwrap();

        assert_eq!(bmp.len(), 54 + 24);
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u32_at(&bmp, 2), 78); // file size
        assert_eq!(u32_at(&bmp, 6), 0);
        assert_eq!(u32_at(&bmp, 10), 54); // data offset
        assert_eq!(u32_at(&bmp, 14), 40); // BITMAPINFOHEADER
        assert_eq!(u32_at(&bmp, 18), 2);
        assert_eq!(u32_at(&bmp, 22), 3);
        assert_eq!(u16_at(&bmp, 26), 1);
        assert_eq!(u16_at(&bmp, 28), 32);
        assert_eq!(u32_at(&bmp, 30), 0); // BI_RGB
        assert_eq!(u32_at(&bmp, 34), 24);
        assert_eq!(u32_at(&bmp, 38), 2835);
        assert_eq!(u32_at(&bmp, 42), 2835);
        assert_eq!(u32_at(&bmp, 46), 0);
        assert_eq!(u32_at(&bmp, 50), 0);
    }

    #[test]
    fn bmp_v5_header() {
        let bmp = bmp(1, 1, GR_RGBA8, &[1, 2, 3, 4], true).unwrap();

        assert_eq!(bmp.len(), 138 + 4);
        assert_eq!(u32_at(&bmp, 2), 142);
        assert_eq!(u32_at(&bmp, 10), 138);
        assert_eq!(u32_at(&bmp, 14), 124); // BITMAPV5HEADER
        assert_eq!(u32_at(&bmp, 30), 3); // BI_BITFIELDS
        assert_eq!(u32_at(&bmp, 54), 0x00ff_0000);
        assert_eq!(u32_at(&bmp, 58), 0x0000_ff00);
        assert_eq!(u32_at(&bmp, 62), 0x0000_00ff);
        assert_eq!(u32_at(&bmp, 66), 0xff00_0000);
        assert_eq!(&bmp[70..74], b"BGRs");
        assert_eq!(u32_at(&bmp, 118), 0); // gamma blue
        assert_eq!(u32_at(&bmp, 122), 4); // intent
        assert_eq!(u32_at(&bmp, 134), 0); // reserved
        assert_eq!(&bmp[138..], &[3, 2, 1, 4]);
    }

    #[test]
    fn bmp_is_bottom_up() {
        let data = [
            1, 1, 1, 1, 2, 2, 2, 2, // top line
            3, 3, 3, 3, 4, 4, 4, 4, // bottom line
        ];
        let bmp = bmp(2, 2, GR_RGBA8, &data, false).unwrap();
        assert_eq!(&bmp[54..62], &[3, 3, 3, 3, 4, 4, 4, 4]);
        assert_eq!(&bmp[62..70], &[1, 1, 1, 1, 2, 2, 2, 2]);
    }

    #[test]
    fn bmp_16bit_is_bottom_up() {
        let data = [
            0x00, 0xf8, 0x1f, 0x00, 0xe0, 0x07, // top line: red, blue, green
            0xff, 0xff, 0x00, 0x00, 0xff, 0xff, // bottom line: white, black, white
        ];
        let bmp = bmp(3, 2, GR_RGB, &data, false).unwrap();
        assert_eq!(bmp.len(), 54 + 24);
        assert_eq!(
            &bmp[54..],
            &[
                0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, //
                0x00, 0x00, 0xff, 0xff, 0xff, 0x00, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff,
            ]
        );
    }

    #[test]
    fn bmp_needs_uncompressed_data() {
        assert_eq!(
            bmp(1, 1, GR_RGB | GR_TEXFMT_GZ, &[0, 0], false),
            Err(ConvertError::UnsupportedFormat(GR_RGB | GR_TEXFMT_GZ))
        );
        assert_eq!(
            bmp(1, 1, GR_BGRA, &[0; 4], false),
            Err(ConvertError::UnsupportedFormat(GR_BGRA))
        );
    }

    #[test]
    fn bmp_empty_image() {
        for (w, h) in [(0, 0), (0, 7), (7, 0), (u32::MAX, 0), (0, u32::MAX)] {
            let bmp = bmp(w, h, GR_RGBA8, &[], false).unwrap();
            assert_eq!(bmp.len(), 54);
            assert_eq!(u32_at(&bmp, 18), w);
            assert_eq!(u32_at(&bmp, 22), h);
        }
    }

    #[test]
    fn bmp_wrong_data_size() {
        assert_eq!(
            bmp(2, 2, GR_RGBA8, &[0; 12], false),
            Err(ConvertError::SizeMismatch)
        );
    }

    #[test]
    fn decompress_ok() {
        let data: Vec<u8> = (0..=255).collect();
        assert_eq!(decompress(&zlib(&data), 256), Ok(data));
        assert_eq!(decompress(&zlib(&[]), 0), Ok(vec![]));
    }

    #[test]
    fn decompress_larger_than_chunk() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        assert_eq!(decompress(&zlib(&data), data.len() as u64), Ok(data));
    }

    #[test]
    fn decompress_ignores_trailing_data() {
        let mut compressed = zlib(b"abcd");
        compressed.extend_from_slice(b"trailing");
        assert_eq!(decompress(&compressed, 4), Ok(b"abcd".to_vec()));
    }

    #[test]
    fn decompress_wrong_size() {
        let compressed = zlib(b"abcd");
        assert_eq!(
            decompress(&compressed, 5),
            Err(ConvertError::DecompressedSize)
        );
        assert_eq!(
            decompress(&compressed, 3),
            Err(ConvertError::DecompressedSize)
        );
        assert_eq!(
            decompress(&compressed, 0),
            Err(ConvertError::DecompressedSize)
        );
    }

    #[test]
    fn decompress_stops_at_expected_size() {
        // output beyond the expected size is an error, even if the stream is fine
        let compressed = zlib(&vec![0u8; 4 * 1024 * 1024]);
        assert_eq!(
            decompress(&compressed, 16),
            Err(ConvertError::DecompressedSize)
        );
    }

    #[test]
    fn decompress_broken() {
        let compressed = zlib(b"abcdefgh");
        assert_eq!(
            decompress(&compressed[..compressed.len() - 6], 8),
            Err(ConvertError::Decompress)
        );
        assert_eq!(decompress(b"not zlib", 8), Err(ConvertError::Decompress));
        assert_eq!(decompress(&[], 8), Err(ConvertError::Decompress));
    }

    #[test]
    fn prepare_uncompressed() {
        let texture = Texture {
            width: 1,
            height: 2,
            format: GR_RGBA8,
            data: &[1, 2, 3, 4, 5, 6, 7, 8],
        };
        let bmp = prepare(&texture, false).unwrap();
        assert_eq!(bmp.len(), 54 + 8);
        assert_eq!(&bmp[54..], &[7, 6, 5, 8, 3, 2, 1, 4]);
    }

    #[test]
    fn prepare_compressed() {
        let compressed = zlib(&[0x34, 0x12]);
        let texture = Texture {
            width: 1,
            height: 1,
            format: GR_RGBA4 | GR_TEXFMT_GZ,
            data: &compressed,
        };
        let bmp = prepare(&texture, true).unwrap();
        assert_eq!(&bmp[138..], &[0x33, 0x22, 0x11, 0x44]);
    }

    #[test]
    fn prepare_size_mismatch() {
        let texture = Texture {
            width: 2,
            height: 2,
            format: GR_RGB,
            data: &[0; 7],
        };
        assert_eq!(prepare(&texture, false), Err(ConvertError::SizeMismatch));
    }

    #[test]
    fn prepare_unsupported() {
        let texture = Texture {
            width: 1,
            height: 1,
            format: GR_BGRA,
            data: &[0; 4],
        };
        assert_eq!(
            prepare(&texture, false),
            Err(ConvertError::UnsupportedFormat(GR_BGRA))
        );
    }

    #[test]
    fn prepare_too_large_before_decompressing() {
        // 16 bit image data still fits in 4 GiB, the BMP does not
        let texture = Texture {
            width: 32768,
            height: 32768,
            format: GR_RGB | GR_TEXFMT_GZ,
            data: b"not zlib",
        };
        assert_eq!(prepare(&texture, false), Err(ConvertError::TooLarge));

        let texture = Texture {
            width: u32::MAX,
            height: u32::MAX,
            format: GR_RGBA8,
            data: &[],
        };
        assert_eq!(prepare(&texture, false), Err(ConvertError::TooLarge));
    }

    #[test]
    fn prepare_size_limit_depends_on_header() {
        // 0x3fff_fff0 pixels: BMP v3 just fits, v5 does not
        let texture = Texture {
            width: 0x3fff_fff0,
            height: 1,
            format: GR_RGBA8,
            data: &[],
        };
        assert_eq!(prepare(&texture, false), Err(ConvertError::SizeMismatch));
        assert_eq!(prepare(&texture, true), Err(ConvertError::TooLarge));
    }
}
