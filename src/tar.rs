// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Minimal writer for v7 tar archives.

use std::io::{self, Write};

pub const BLOCK_SIZE: usize = 512;

const NAME_LEN: usize = 100;
const MODE_OFFSET: usize = 100;
const UID_OFFSET: usize = 108;
const GID_OFFSET: usize = 116;
const SIZE_OFFSET: usize = 124;
const MTIME_OFFSET: usize = 136;
const CHKSUM_OFFSET: usize = 148;
const CHKSUM_LEN: usize = 8;

const ZERO_BLOCK: [u8; BLOCK_SIZE] = [0; BLOCK_SIZE];

/// Name of a texture in the Rice hires texture naming scheme.
///
/// Textures with a palette checksum in the upper 32 bits are stored as
/// "ciByRGBA" textures. The format/size fields are not known and are always
/// set to 3/0.
pub fn entry_name(prefix: &[u8], checksum: u64) -> Vec<u8> {
    let texture_crc = checksum as u32;
    let palette_crc = (checksum >> 32) as u32;

    let suffix = if palette_crc != 0 {
        format!("#{texture_crc:08X}#3#0#{palette_crc:08X}_ciByRGBA.bmp")
    } else {
        format!("#{texture_crc:08X}#3#0_all.bmp")
    };

    let mut name = prefix.to_vec();
    name.extend_from_slice(suffix.as_bytes());
    name
}

fn put_octal(block: &mut [u8], offset: usize, digits: usize, value: u32) {
    let text = format!("{value:0digits$o}");
    block[offset..offset + text.len()].copy_from_slice(text.as_bytes());
}

/// Build the header block of a regular file.
///
/// The name is cut to 99 bytes so that it always stays NUL terminated.
pub fn header(name: &[u8], size: u32) -> [u8; BLOCK_SIZE] {
    let mut block = [0u8; BLOCK_SIZE];

    let name_len = name.len().min(NAME_LEN - 1);
    block[..name_len].copy_from_slice(&name[..name_len]);

    block[MODE_OFFSET..MODE_OFFSET + 7].copy_from_slice(b"0000644");
    block[UID_OFFSET..UID_OFFSET + 7].copy_from_slice(b"0000000");
    block[GID_OFFSET..GID_OFFSET + 7].copy_from_slice(b"0000000");
    put_octal(&mut block, SIZE_OFFSET, 11, size);
    put_octal(&mut block, MTIME_OFFSET, 11, 1);

    // checksum is calculated with the checksum field filled with spaces
    block[CHKSUM_OFFSET..CHKSUM_OFFSET + CHKSUM_LEN].fill(b' ');
    let checksum = block.iter().map(|&b| u32::from(b)).sum::<u32>();
    put_octal(&mut block, CHKSUM_OFFSET, 6, checksum);
    block[CHKSUM_OFFSET + 6] = 0;

    block
}

/// Writes tar entries to an output stream.
pub struct TarWriter<W: Write> {
    out: W,
}

impl<W: Write> TarWriter<W> {
    pub fn new(out: W) -> Self {
        TarWriter { out }
    }

    /// Append a regular file. Data larger than 4 GiB cannot be stored.
    pub fn append(&mut self, name: &[u8], data: &[u8]) -> io::Result<()> {
        let size = u32::try_from(data.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "file too large for tar"))?;

        self.out.write_all(&header(name, size))?;
        self.out.write_all(data)?;

        let padding = (BLOCK_SIZE - data.len() % BLOCK_SIZE) % BLOCK_SIZE;
        self.out.write_all(&ZERO_BLOCK[..padding])
    }

    /// Write the end-of-archive marker and flush the output.
    pub fn finish(mut self) -> io::Result<W> {
        self.out.write_all(&ZERO_BLOCK)?;
        self.out.write_all(&ZERO_BLOCK)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(block: &[u8], offset: usize, len: usize) -> &[u8] {
        &block[offset..offset + len]
    }

    #[test]
    fn name_without_palette() {
        assert_eq!(
            entry_name(b"GAME", 0x0000_0000_0a1b_2c3d),
            b"GAME#0A1B2C3D#3#0_all.bmp"
        );
        assert_eq!(entry_name(b"", 0), b"#00000000#3#0_all.bmp");
    }

    #[test]
    fn name_with_palette() {
        assert_eq!(
            entry_name(b"GAME", 0xdead_beef_0102_0304),
            b"GAME#01020304#3#0#DEADBEEF_ciByRGBA.bmp"
        );
    }

    #[test]
    fn header_fields() {
        let block = header(b"file.bmp", 1234);

        assert_eq!(field(&block, 0, 9), b"file.bmp\0");
        assert_eq!(field(&block, MODE_OFFSET, 8), b"0000644\0");
        assert_eq!(field(&block, UID_OFFSET, 8), b"0000000\0");
        assert_eq!(field(&block, GID_OFFSET, 8), b"0000000\0");
        assert_eq!(field(&block, SIZE_OFFSET, 12), b"00000002322\0");
        assert_eq!(field(&block, MTIME_OFFSET, 12), b"00000000001\0");
        assert_eq!(block[156], 0, "typeflag of a regular v7 file");
        assert!(block[157..].iter().all(|&b| b == 0), "no ustar fields");
    }

    #[test]
    fn header_checksum() {
        let block = header(b"file.bmp", 1234);
        let chksum = field(&block, CHKSUM_OFFSET, CHKSUM_LEN);
        assert_eq!(&chksum[6..], b"\0 ");

        let stored = u32::from_str_radix(std::str::from_utf8(&chksum[..6]).unwrap(), 8).unwrap();
        let mut copy = block;
        copy[CHKSUM_OFFSET..CHKSUM_OFFSET + CHKSUM_LEN].fill(b' ');
        let calculated: u32 = copy.iter().map(|&b| u32::from(b)).sum();
        assert_eq!(stored, calculated);
    }

    #[test]
    fn header_max_size() {
        let block = header(b"x", u32::MAX);
        assert_eq!(field(&block, SIZE_OFFSET, 12), b"37777777777\0");
    }

    #[test]
    fn header_name_is_truncated() {
        let name = [b'a'; 150];
        let block = header(&name, 0);
        assert_eq!(field(&block, 0, 99), &name[..99]);
        assert_eq!(block[99], 0);
        assert_eq!(field(&block, MODE_OFFSET, 7), b"0000644");

        let block = header(&name[..99], 0);
        assert_eq!(field(&block, 0, 99), &name[..99]);
        assert_eq!(block[99], 0);
    }

    #[test]
    fn append_pads_to_block() {
        let mut tar = TarWriter::new(Vec::new());
        tar.append(b"a", &[1; 3]).unwrap();
        tar.append(b"b", &[2; 512]).unwrap();
        tar.append(b"c", &[]).unwrap();
        let out = tar.finish().unwrap();

        assert_eq!(out.len(), 512 * 7);
        assert_eq!(out[0], b'a');
        assert_eq!(&out[512..515], &[1, 1, 1]);
        assert!(out[515..1024].iter().all(|&b| b == 0));
        assert_eq!(out[1024], b'b');
        assert!(out[1536..2048].iter().all(|&b| b == 2));
        assert_eq!(out[2048], b'c');
        assert!(out[2560..].iter().all(|&b| b == 0));
    }

    #[test]
    fn empty_archive() {
        let out = TarWriter::new(Vec::new()).finish().unwrap();
        assert_eq!(out, vec![0; 1024]);
    }
}
