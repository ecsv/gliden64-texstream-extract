// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Reader for the GLideN64 TexStream cache.
//!
//! All values are stored little endian:
//!
//! ```text
//! u32 config
//! u64 storage_pos
//!
//! at storage_pos:
//!   u32 storage_size
//!   repeated storage_size times:
//!     u64 checksum
//!     u64 texpos
//!
//! at each texpos:
//!   u32 width
//!   u32 height
//!   u32 format
//!   u16 texture_format
//!   u16 pixel_type
//!   u8  is_hires_tex
//!   u32 size
//!   u8  data[size]
//! ```

use std::fmt::{self, Write as _};
use std::io::{self, Read, Seek, SeekFrom};

/// Header in front of each texture, with the checksum from the index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntryHeader {
    pub checksum: u64,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub texture_format: u16,
    pub pixel_type: u16,
    pub is_hires_tex: u8,
    pub size: u32,
}

/// Formats like C's `%#x`: no prefix for zero.
pub struct CHex(pub u64);

impl fmt::Display for CHex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == 0 {
            f.write_str("0")
        } else {
            write!(f, "{:#x}", self.0)
        }
    }
}

impl EntryHeader {
    /// Human readable description of the header.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        // writing to a String cannot fail
        let _ = write!(
            out,
            "File header:\n\
             \tchecksum: 0x{:016X}\n\
             \twidth: {}\n\
             \theight: {}\n\
             \tformat: {}\n\
             \ttexture_format: {}\n\
             \tpixel_type: {}\n\
             \tis_hires_tex: {}\n\
             \tsize: {}\n\
             \n",
            self.checksum,
            self.width,
            self.height,
            CHex(self.format.into()),
            CHex(self.texture_format.into()),
            CHex(self.pixel_type.into()),
            self.is_hires_tex,
            self.size,
        );
        out
    }
}

/// Entry of the storage index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndexEntry {
    pub checksum: u64,
    /// Offset of the texture header.
    pub texpos: u64,
}

/// Position in the storage index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Index {
    /// Offset of the next index entry.
    next: u64,
    remaining: u32,
}

/// Errors while reading the cache.
#[derive(Debug)]
pub enum ReadError {
    Io {
        what: &'static str,
        source: io::Error,
    },
    Truncated {
        what: &'static str,
    },
    OutOfMemory {
        what: &'static str,
    },
    Seek {
        what: &'static str,
        offset: u64,
        source: io::Error,
    },
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Io { what, source } => {
                write!(
                    f,
                    "Failed to read {what}: Error while reading input: {source}"
                )
            }
            ReadError::Truncated { what } => {
                write!(f, "Failed to read {what}: File stream ended too early")
            }
            ReadError::OutOfMemory { what } => {
                write!(f, "Failed to read {what}: Could not allocate memory")
            }
            ReadError::Seek {
                what,
                offset,
                source,
            } => {
                write!(f, "Failed to switch to {what} {}: {source}", CHex(*offset))
            }
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ReadError::Io { source, .. } | ReadError::Seek { source, .. } => Some(source),
            ReadError::Truncated { .. } | ReadError::OutOfMemory { .. } => None,
        }
    }
}

/// Fill `buf` as far as possible and return the number of bytes read. Less
/// than `buf.len()` means end of stream.
fn read_full<R: Read>(input: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match input.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

const READ_CHUNK: usize = 64 * 1024;
const INDEX_ENTRY_SIZE: u64 = 16;

/// Reader for a TexStream cache.
pub struct CacheReader<R: Read + Seek> {
    input: R,
}

impl<R: Read + Seek> CacheReader<R> {
    pub fn new(input: R) -> Self {
        CacheReader { input }
    }

    fn read_exact(&mut self, buf: &mut [u8], what: &'static str) -> Result<usize, ReadError> {
        read_full(&mut self.input, buf).map_err(|source| ReadError::Io { what, source })
    }

    fn read_array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], ReadError> {
        let mut raw = [0u8; N];
        if self.read_exact(&mut raw, what)? != N {
            return Err(ReadError::Truncated { what });
        }
        Ok(raw)
    }

    fn read_u16(&mut self, what: &'static str) -> Result<u16, ReadError> {
        self.read_array(what).map(u16::from_le_bytes)
    }

    fn read_u32(&mut self, what: &'static str) -> Result<u32, ReadError> {
        self.read_array(what).map(u32::from_le_bytes)
    }

    fn read_u64(&mut self, what: &'static str) -> Result<u64, ReadError> {
        self.read_array(what).map(u64::from_le_bytes)
    }

    fn seek(&mut self, offset: u64, what: &'static str) -> Result<(), ReadError> {
        self.input
            .seek(SeekFrom::Start(offset))
            .map(|_| ())
            .map_err(|source| ReadError::Seek {
                what,
                offset,
                source,
            })
    }

    /// Read the config header at the start of the cache.
    pub fn read_config(&mut self) -> Result<u32, ReadError> {
        self.read_u32("config header")
    }

    /// Find the storage index. It is referenced by the offset behind the
    /// config header, so this must be called right after
    /// [`CacheReader::read_config`].
    pub fn read_index(&mut self) -> Result<Index, ReadError> {
        let storage_pos = self.read_u64("index storage offset")?;
        self.seek(storage_pos, "storage index offset")?;
        let remaining = self.read_u32("index storage size")?;

        Ok(Index {
            // the 4 bytes were read, the offset cannot overflow
            next: storage_pos + 4,
            remaining,
        })
    }

    /// Read the next entry of the storage index. Returns `None` after the
    /// last entry.
    pub fn next_entry(&mut self, index: &mut Index) -> Result<Option<IndexEntry>, ReadError> {
        if index.remaining == 0 {
            return Ok(None);
        }

        self.seek(index.next, "storage index")?;
        let checksum = self.read_u64("checksum")?;
        let texpos = self.read_u64("texture position")?;

        // the entry was read, the offset cannot overflow
        index.next += INDEX_ENTRY_SIZE;
        index.remaining -= 1;

        Ok(Some(IndexEntry { checksum, texpos }))
    }

    /// Read the header of the texture of an index entry.
    ///
    /// The texture data must be read with [`CacheReader::read_data`]
    /// directly afterwards.
    pub fn read_header(&mut self, entry: &IndexEntry) -> Result<EntryHeader, ReadError> {
        self.seek(entry.texpos, "file position")?;

        Ok(EntryHeader {
            checksum: entry.checksum,
            width: self.read_u32("file width")?,
            height: self.read_u32("file height")?,
            format: self.read_u32("file format")?,
            texture_format: self.read_u16("file texture_format")?,
            pixel_type: self.read_u16("file pixel_type")?,
            is_hires_tex: self.read_array::<1>("file is_hires_tex")?[0],
            size: self.read_u32("filesize")?,
        })
    }

    /// Read the texture data following a header.
    pub fn read_data(&mut self, size: u32) -> Result<Vec<u8>, ReadError> {
        let what = "file content";
        let mut data = Vec::new();
        let mut remaining = size as usize;

        // the buffer grows with the data actually read instead of trusting
        // the size from the header
        while remaining > 0 {
            let start = data.len();
            let chunk = remaining.min(READ_CHUNK);
            data.try_reserve(chunk)
                .map_err(|_| ReadError::OutOfMemory { what })?;
            data.resize(start + chunk, 0);

            let n = self.read_exact(&mut data[start..], what)?;
            if n != chunk {
                return Err(ReadError::Truncated { what });
            }
            remaining -= chunk;
        }

        Ok(data)
    }
}
