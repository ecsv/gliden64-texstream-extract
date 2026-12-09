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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn raw_header(size: u32) -> Vec<u8> {
        let mut raw = Vec::new();
        raw.extend_from_slice(&3u32.to_le_bytes());
        raw.extend_from_slice(&4u32.to_le_bytes());
        raw.extend_from_slice(&0x8000_8058u32.to_le_bytes());
        raw.extend_from_slice(&0x1908u16.to_le_bytes());
        raw.extend_from_slice(&0x1401u16.to_le_bytes());
        raw.push(1);
        raw.extend_from_slice(&size.to_le_bytes());
        raw
    }

    /// Cache with one texture at offset 12 and the index behind it.
    fn cache(data: &[u8]) -> Vec<u8> {
        let mut input = 0x0010_0000u32.to_le_bytes().to_vec();
        input.extend_from_slice(&0u64.to_le_bytes());
        input.extend(raw_header(data.len() as u32));
        input.extend_from_slice(data);

        let storage_pos = input.len() as u64;
        input[4..12].copy_from_slice(&storage_pos.to_le_bytes());
        input.extend_from_slice(&1u32.to_le_bytes());
        input.extend_from_slice(&0x0102_0304_0506_0708u64.to_le_bytes());
        input.extend_from_slice(&12u64.to_le_bytes());
        input
    }

    #[test]
    fn read_cache() {
        let input = cache(&[0xaa, 0xbb]);
        let mut reader = CacheReader::new(Cursor::new(&input));
        assert_eq!(reader.read_config().unwrap(), 0x0010_0000);

        let mut index = reader.read_index().unwrap();
        let entry = reader.next_entry(&mut index).unwrap().unwrap();
        assert_eq!(
            entry,
            IndexEntry {
                checksum: 0x0102_0304_0506_0708,
                texpos: 12,
            }
        );

        let header = reader.read_header(&entry).unwrap();
        assert_eq!(
            header,
            EntryHeader {
                checksum: 0x0102_0304_0506_0708,
                width: 3,
                height: 4,
                format: 0x8000_8058,
                texture_format: 0x1908,
                pixel_type: 0x1401,
                is_hires_tex: 1,
                size: 2,
            }
        );
        assert_eq!(reader.read_data(header.size).unwrap(), vec![0xaa, 0xbb]);

        assert!(reader.next_entry(&mut index).unwrap().is_none());
        assert!(reader.next_entry(&mut index).unwrap().is_none());
    }

    #[test]
    fn index_is_read_after_each_texture() {
        let mut input = 0u32.to_le_bytes().to_vec();
        input.extend_from_slice(&12u64.to_le_bytes());
        input.extend_from_slice(&2u32.to_le_bytes());
        for (checksum, texpos) in [(1u64, 48u64), (2, 48)] {
            input.extend_from_slice(&checksum.to_le_bytes());
            input.extend_from_slice(&texpos.to_le_bytes());
        }
        input.extend(raw_header(1));
        input.push(0x55);

        let mut reader = CacheReader::new(Cursor::new(&input));
        reader.read_config().unwrap();
        let mut index = reader.read_index().unwrap();
        for checksum in [1, 2] {
            let entry = reader.next_entry(&mut index).unwrap().unwrap();
            assert_eq!(entry.checksum, checksum);
            let header = reader.read_header(&entry).unwrap();
            assert_eq!(reader.read_data(header.size).unwrap(), vec![0x55]);
        }
        assert!(reader.next_entry(&mut index).unwrap().is_none());
    }

    #[test]
    fn describe_header() {
        let header = EntryHeader {
            checksum: 0xab,
            width: 3,
            height: 4,
            format: 0x8058,
            texture_format: 0,
            pixel_type: 0x1401,
            is_hires_tex: 0,
            size: 48,
        };
        assert_eq!(
            header.describe(),
            "File header:\n\
             \tchecksum: 0x00000000000000AB\n\
             \twidth: 3\n\
             \theight: 4\n\
             \tformat: 0x8058\n\
             \ttexture_format: 0\n\
             \tpixel_type: 0x1401\n\
             \tis_hires_tex: 0\n\
             \tsize: 48\n\
             \n"
        );
    }

    #[test]
    fn truncated_config() {
        let mut reader = CacheReader::new(Cursor::new(&[1u8, 2, 3]));
        assert!(matches!(
            reader.read_config(),
            Err(ReadError::Truncated {
                what: "config header"
            })
        ));
    }

    #[test]
    fn truncated_index_names_the_field() {
        let input = cache(&[0xaa, 0xbb]);
        let index_end = input.len();
        let fields = [
            (4, "index storage offset"),
            (11, "index storage offset"),
            (index_end - 20, "index storage size"),
            (index_end - 16, "checksum"),
            (index_end - 9, "checksum"),
            (index_end - 8, "texture position"),
            (index_end - 1, "texture position"),
        ];

        for (len, field) in fields {
            let mut reader = CacheReader::new(Cursor::new(&input[..len]));
            reader.read_config().unwrap();
            let err = reader
                .read_index()
                .and_then(|mut index| reader.next_entry(&mut index))
                .unwrap_err();
            assert!(
                matches!(err, ReadError::Truncated { what } if what == field),
                "{len}: {err}"
            );
        }
    }

    #[test]
    fn truncated_header_names_the_field() {
        let fields = [
            (0, "file width"),
            (3, "file width"),
            (4, "file height"),
            (8, "file format"),
            (12, "file texture_format"),
            (14, "file pixel_type"),
            (16, "file is_hires_tex"),
            (17, "filesize"),
            (20, "filesize"),
        ];
        for (len, field) in fields {
            let raw = raw_header(0);
            let entry = IndexEntry::default();
            let err = CacheReader::new(Cursor::new(&raw[..len]))
                .read_header(&entry)
                .unwrap_err();
            assert!(
                matches!(err, ReadError::Truncated { what } if what == field),
                "{len}: {err}"
            );
        }
    }

    #[test]
    fn truncated_data() {
        let mut input = raw_header(3);
        input.extend([1, 2]);
        let mut reader = CacheReader::new(Cursor::new(&input));
        let header = reader.read_header(&IndexEntry::default()).unwrap();
        let err = reader.read_data(header.size).unwrap_err();
        assert!(matches!(
            err,
            ReadError::Truncated {
                what: "file content"
            }
        ));
        assert_eq!(
            err.to_string(),
            "Failed to read file content: File stream ended too early"
        );
    }

    #[test]
    fn huge_size_is_not_preallocated() {
        let mut input = raw_header(u32::MAX);
        input.extend([1, 2, 3]);
        let mut reader = CacheReader::new(Cursor::new(&input));
        let header = reader.read_header(&IndexEntry::default()).unwrap();
        assert!(matches!(
            reader.read_data(header.size),
            Err(ReadError::Truncated {
                what: "file content"
            })
        ));
    }

    #[test]
    fn data_larger_than_read_chunk() {
        let size = READ_CHUNK * 2 + 7;
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let mut input = raw_header(size as u32);
        input.extend(&data);

        let mut reader = CacheReader::new(Cursor::new(&input));
        let header = reader.read_header(&IndexEntry::default()).unwrap();
        assert_eq!(reader.read_data(header.size).unwrap(), data);
    }

    /// Returns data in small pieces with interruptions in between.
    struct Choppy<'a> {
        data: Cursor<&'a [u8]>,
        interrupt: bool,
    }

    impl Read for Choppy<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.interrupt = !self.interrupt;
            if self.interrupt {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = buf.len().min(3);
            self.data.read(&mut buf[..n])
        }
    }

    impl Seek for Choppy<'_> {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.data.seek(pos)
        }
    }

    #[test]
    fn short_and_interrupted_reads() {
        let input = cache(&[1, 2, 3, 4, 5]);
        let mut reader = CacheReader::new(Choppy {
            data: Cursor::new(&input),
            interrupt: false,
        });
        reader.read_config().unwrap();
        let mut index = reader.read_index().unwrap();
        let entry = reader.next_entry(&mut index).unwrap().unwrap();
        let header = reader.read_header(&entry).unwrap();
        assert_eq!(reader.read_data(header.size).unwrap(), vec![1, 2, 3, 4, 5]);
    }

    struct Failing;

    impl Read for Failing {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("broken"))
        }
    }

    impl Seek for Failing {
        fn seek(&mut self, _pos: SeekFrom) -> io::Result<u64> {
            Err(io::Error::other("no seek"))
        }
    }

    #[test]
    fn io_error() {
        let err = CacheReader::new(Failing).read_config().unwrap_err();
        assert!(matches!(
            err,
            ReadError::Io {
                what: "config header",
                ..
            }
        ));
        assert_eq!(
            err.to_string(),
            "Failed to read config header: Error while reading input: broken"
        );
    }

    /// Fails to seek beyond the end of the data.
    struct ShortSeek<'a>(Cursor<&'a [u8]>);

    impl Read for ShortSeek<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Seek for ShortSeek<'_> {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            match pos {
                SeekFrom::Start(offset) if offset > self.0.get_ref().len() as u64 => {
                    Err(io::Error::other("no seek"))
                }
                _ => self.0.seek(pos),
            }
        }
    }

    #[test]
    fn index_seek_errors() {
        let mut input = cache(&[0xaa, 0xbb]);
        input[4..12].copy_from_slice(&0x1000u64.to_le_bytes());
        let mut reader = CacheReader::new(ShortSeek(Cursor::new(&input)));
        reader.read_config().unwrap();
        assert_eq!(
            reader.read_index().unwrap_err().to_string(),
            "Failed to switch to storage index offset 0x1000: no seek"
        );

        let input = cache(&[0xaa, 0xbb]);
        let mut reader = CacheReader::new(ShortSeek(Cursor::new(&input)));
        reader.read_config().unwrap();
        let mut index = reader.read_index().unwrap();
        index.next = 0x2000;
        assert_eq!(
            reader.next_entry(&mut index).unwrap_err().to_string(),
            "Failed to switch to storage index 0x2000: no seek"
        );
    }

    #[test]
    fn seek_error() {
        let entry = IndexEntry {
            checksum: 0,
            texpos: 0x1234,
        };
        let err = CacheReader::new(Failing).read_header(&entry).unwrap_err();
        assert!(matches!(
            err,
            ReadError::Seek {
                what: "file position",
                offset: 0x1234,
                ..
            }
        ));
        assert_eq!(
            err.to_string(),
            "Failed to switch to file position 0x1234: no seek"
        );
    }
}
