// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Extract the textures of a GLideN64 TexStream cache into a tar archive of
//! Windows Bitmap files.

pub mod cache;
pub mod cli;
pub mod config;
pub mod image;
pub mod tar;

use std::fmt;
use std::io::{self, Read, Seek, Write};

use cache::{CHex, CacheReader, ReadError};
use config::InputType;
use image::{ConvertError, Texture};
use tar::TarWriter;

/// Verbosity level which prints the config header.
pub const VERBOSITY_GLOBAL_HEADER: u32 = 1;
/// Verbosity level which prints each file header.
pub const VERBOSITY_FILE_HEADER: u32 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub verbose: u32,
    pub input_type: InputType,
    /// Skip textures which cannot be converted instead of aborting.
    pub ignore_error: bool,
    pub bitmapv5: bool,
    /// Prepended to each file name in the archive.
    pub prefix: Vec<u8>,
}

#[derive(Debug)]
pub enum Error {
    Read(ReadError),
    Write {
        what: &'static str,
        source: io::Error,
    },
    TexCache,
    Convert(ConvertError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => write!(f, "{e}"),
            Error::Write { what, source } => write!(f, "{what}: {source}"),
            Error::TexCache => write!(
                f,
                "TexCache format not supported, please use gliden64-cache-extract"
            ),
            Error::Convert(e) => write!(f, "Failed to prepare file for export: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Read(e) => Some(e),
            Error::Write { source, .. } => Some(source),
            Error::TexCache => None,
            Error::Convert(e) => Some(e),
        }
    }
}

impl From<ReadError> for Error {
    fn from(e: ReadError) -> Self {
        Error::Read(e)
    }
}

/// Convert a TexStream cache from `input` to a tar archive on `output`.
///
/// Diagnostics (verbose information, warnings and skipped textures) are
/// written to `log`. Failures to write to `log` are ignored.
pub fn extract<R, W, L>(input: R, output: W, mut log: L, opts: &Options) -> Result<W, Error>
where
    R: Read + Seek,
    W: Write,
    L: Write,
{
    let mut reader = CacheReader::new(input);
    let config = reader.read_config()?;

    if opts.verbose >= VERBOSITY_GLOBAL_HEADER {
        let _ = log.write_all(config::describe(config, opts.input_type).as_bytes());
    }

    let unknown = config::unknown_bits(config, opts.input_type);
    if unknown != 0 {
        let _ = writeln!(
            log,
            "Warning: Unknown bits {unknown:#x} set in config field"
        );
    }

    if !config::is_texstream(config) {
        return Err(Error::TexCache);
    }

    let mut index = reader.read_index()?;
    let mut tar = TarWriter::new(output);

    while let Some(entry) = reader.next_entry(&mut index)? {
        let header = reader.read_header(&entry)?;

        if opts.verbose >= VERBOSITY_FILE_HEADER {
            let _ = writeln!(log, "Offset: {}", CHex(entry.texpos));
            let _ = log.write_all(header.describe().as_bytes());
        }

        let data = reader.read_data(header.size)?;
        let texture = Texture {
            width: header.width,
            height: header.height,
            format: header.format,
            data: &data,
        };

        let bmp = if header.size == 0 {
            Err(ConvertError::InvalidFilesize)
        } else {
            image::prepare(&texture, opts.bitmapv5)
        };
        let bmp = match bmp.map_err(Error::Convert) {
            Ok(bmp) => bmp,
            Err(e) if opts.ignore_error => {
                let _ = writeln!(log, "{e}");
                continue;
            }
            Err(e) => return Err(e),
        };

        let name = tar::entry_name(&opts.prefix, header.checksum);
        tar.append(&name, &bmp).map_err(|source| Error::Write {
            what: "Could not write file content",
            source,
        })?;
    }

    tar.finish().map_err(|source| Error::Write {
        what: "Failed to write EOF tar records",
        source,
    })
}
