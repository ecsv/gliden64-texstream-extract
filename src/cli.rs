// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Command line parsing.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{ArgAction, Parser, ValueEnum};

use crate::Options;
use crate::config::InputType;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum TypeArg {
    Hires,
    Tex,
}

impl From<TypeArg> for InputType {
    fn from(t: TypeArg) -> Self {
        match t {
            TypeArg::Hires => InputType::Hires,
            TypeArg::Tex => InputType::Tex,
        }
    }
}

/// Extract the content of a GLideN64 TexStream cache to a tar archive of
/// Windows Bitmap files
//
// Option values may start with '-' and repeated options override earlier
// ones, like with getopt in the C version.
#[derive(Debug, Parser)]
#[command(
    name = "gliden64_texstream_extract",
    args_override_self = true,
    infer_long_args = true
)]
struct Cli {
    /// Use FILE as uncompressed input file
    #[arg(short, long, value_name = "FILE", allow_hyphen_values = true)]
    input: PathBuf,

    /// Use FILE as output file (default: stdout)
    #[arg(short, long, value_name = "FILE", allow_hyphen_values = true)]
    output: Option<PathBuf>,

    /// Add prefix to each file
    #[arg(short, long, value_name = "NAME", allow_hyphen_values = true)]
    prefix: Option<OsString>,

    /// Type of the input: hires or tex
    #[arg(
        short = 't',
        long = "type",
        value_name = "TYPE",
        value_enum,
        ignore_case = true,
        hide_possible_values = true
    )]
    input_type: Option<TypeArg>,

    /// Print extra information on stderr (repeat for more verbosity)
    #[arg(short, long, action = ArgAction::Count)]
    verbose: u8,

    /// Skip current file when a conversion error is detected
    #[arg(short = 'e', long)]
    ignore_error: bool,

    /// Use V5 Windows Bitmap files with ImageMagick compatible alpha channels
    #[arg(short = 'b', long)]
    bitmapv5: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    pub options: Options,
    pub input: PathBuf,
    pub output: Option<PathBuf>,
}

/// Parse the command line, including the program name.
///
/// A request for help is returned as error. Its [`clap::Error::use_stderr`]
/// is false.
pub fn parse<I, T>(args: I) -> Result<Args, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = Cli::try_parse_from(args)?;

    Ok(Args {
        options: Options {
            verbose: cli.verbose.into(),
            input_type: cli.input_type.map_or(InputType::Unknown, Into::into),
            ignore_error: cli.ignore_error,
            bitmapv5: cli.bitmapv5,
            prefix: cli.prefix.unwrap_or_default().into_encoded_bytes(),
        },
        input: cli.input,
        output: cli.output,
    })
}
