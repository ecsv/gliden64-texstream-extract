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

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    /// Parse with an input file in front of `args`.
    fn run(args: &[&str]) -> Args {
        parse(["prog", "-i", "in"].into_iter().chain(args.iter().copied())).unwrap()
    }

    /// Parse with an input file in front of `args` and return the error.
    fn err(args: &[&str]) -> ErrorKind {
        parse(["prog", "-i", "in"].into_iter().chain(args.iter().copied()))
            .unwrap_err()
            .kind()
    }

    #[test]
    fn cli_definition() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    #[test]
    fn defaults() {
        assert_eq!(
            run(&[]),
            Args {
                input: PathBuf::from("in"),
                ..Args::default()
            }
        );
        assert_eq!(Options::default().input_type, InputType::Unknown);
    }

    #[test]
    fn input_is_required() {
        let e = parse(["prog", "-v"]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::MissingRequiredArgument);
        assert!(e.use_stderr());
    }

    #[test]
    fn flags() {
        for args in [
            &["-v", "-e", "-b"][..],
            &["--verbose", "--ignore-error", "--bitmapv5"],
        ] {
            let parsed = run(args);
            assert_eq!(parsed.options.verbose, 1, "{args:?}");
            assert!(parsed.options.ignore_error, "{args:?}");
            assert!(parsed.options.bitmapv5, "{args:?}");
        }
    }

    #[test]
    fn verbose_counts() {
        assert_eq!(run(&["-vv"]).options.verbose, 2);
        assert_eq!(run(&["-v", "--verbose", "-vv"]).options.verbose, 4);
    }

    #[test]
    fn grouped_short_options() {
        let args = run(&["-vbepNAME"]);
        assert_eq!(args.options.verbose, 1);
        assert!(args.options.bitmapv5);
        assert!(args.options.ignore_error);
        assert_eq!(args.options.prefix, b"NAME");
    }

    #[test]
    fn option_arguments() {
        for args in [
            &["-p", "X"][..],
            &["-pX"],
            &["-p=X"],
            &["--prefix", "X"],
            &["--prefix=X"],
            &["--pre=X"],
        ] {
            assert_eq!(run(args).options.prefix, b"X", "{args:?}");
        }

        assert_eq!(run(&["--prefix="]).options.prefix, b"");
        assert_eq!(run(&["--prefix", "a=b"]).options.prefix, b"a=b");
        assert_eq!(run(&["--prefix=a=b"]).options.prefix, b"a=b");
    }

    #[test]
    fn values_may_start_with_dash() {
        assert_eq!(run(&["-p", "-v"]).options.prefix, b"-v");
        assert_eq!(run(&["-p", "-v"]).options.verbose, 0);
        assert_eq!(run(&["-i", "-"]).input, PathBuf::from("-"));
        assert_eq!(run(&["--output", "-x"]).output, Some(PathBuf::from("-x")));
    }

    #[test]
    fn empty_file_names() {
        assert_eq!(err(&["-i", ""]), ErrorKind::InvalidValue);
        assert_eq!(err(&["--output="]), ErrorKind::InvalidValue);
    }

    #[test]
    fn last_option_wins() {
        let args = run(&[
            "-i",
            "a",
            "--input=b",
            "-o",
            "c",
            "-p",
            "x",
            "-py",
            "-t",
            "tex",
            "-thires",
        ]);
        assert_eq!(args.input, PathBuf::from("b"));
        assert_eq!(args.output, Some(PathBuf::from("c")));
        assert_eq!(args.options.prefix, b"y");
        assert_eq!(args.options.input_type, InputType::Hires);
    }

    #[test]
    fn input_type() {
        assert_eq!(run(&["-t", "hires"]).options.input_type, InputType::Hires);
        assert_eq!(run(&["-tTEX"]).options.input_type, InputType::Tex);
        assert_eq!(
            run(&["--type", "HiRes"]).options.input_type,
            InputType::Hires
        );
        assert_eq!(run(&["--type=tex"]).options.input_type, InputType::Tex);
    }

    #[test]
    fn type_does_not_set_prefix() {
        let args = run(&["--type", "tex"]);
        assert_eq!(args.options.input_type, InputType::Tex);
        assert!(args.options.prefix.is_empty());
    }

    #[test]
    fn invalid_type() {
        assert_eq!(err(&["-t", "foo"]), ErrorKind::InvalidValue);
        assert_eq!(err(&["-t", ""]), ErrorKind::InvalidValue);
    }

    #[test]
    fn help() {
        // help needs no input file
        for args in [&["-h"][..], &["--help"], &["--he"], &["-vh"]] {
            let e = parse(std::iter::once("prog").chain(args.iter().copied())).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::DisplayHelp, "{args:?}");
            assert!(!e.use_stderr());
        }
    }

    #[test]
    fn no_version_option() {
        // --v and --ver must stay abbreviations of --verbose
        assert_eq!(run(&["--v"]).options.verbose, 1);
        assert_eq!(run(&["--ver"]).options.verbose, 1);
        assert_eq!(err(&["-V"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn unknown_options() {
        assert_eq!(err(&["-x"]), ErrorKind::UnknownArgument);
        assert_eq!(err(&["-vx"]), ErrorKind::UnknownArgument);
        assert_eq!(err(&["--foo"]), ErrorKind::UnknownArgument);
        assert_eq!(err(&["--verbosee"]), ErrorKind::UnknownArgument);
        assert!(parse(["prog", "-i", "in", "-x"]).unwrap_err().use_stderr());
    }

    #[test]
    fn ambiguous_option() {
        assert_eq!(err(&["--i", "x"]), ErrorKind::UnknownArgument);
        assert_eq!(run(&["--in", "x"]).input, PathBuf::from("x"));
        assert!(run(&["--ig"]).options.ignore_error);
    }

    #[test]
    fn missing_argument() {
        assert_eq!(err(&["-p"]), ErrorKind::InvalidValue);
        assert_eq!(err(&["-vi"]), ErrorKind::InvalidValue);
        assert_eq!(err(&["--prefix"]), ErrorKind::InvalidValue);
        assert_eq!(err(&["--out"]), ErrorKind::InvalidValue);
    }

    #[test]
    fn unexpected_argument() {
        assert_eq!(err(&["--verbose=1"]), ErrorKind::TooManyValues);
        assert_eq!(err(&["--bitmapv5=1"]), ErrorKind::TooManyValues);
    }

    #[test]
    fn positional_arguments() {
        assert_eq!(err(&["file"]), ErrorKind::UnknownArgument);
        assert_eq!(err(&["-"]), ErrorKind::UnknownArgument);
        assert_eq!(err(&["-v", "--", "-v"]), ErrorKind::UnknownArgument);
        assert_eq!(run(&["-v", "--"]).options.verbose, 1);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_arguments() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};

        let arg = |bytes: &[u8]| OsString::from_vec(bytes.to_vec());

        let args = parse([arg(b"prog"), arg(b"-iin"), arg(b"-p\xff\xfe")]).unwrap();
        assert_eq!(args.options.prefix, b"\xff\xfe");

        let args = parse([arg(b"prog"), arg(b"--input=\xff")]).unwrap();
        assert_eq!(args.input.as_os_str().as_bytes(), b"\xff");

        let args = parse([arg(b"prog"), arg(b"-iin"), arg(b"-o"), arg(b"\xff")]).unwrap();
        assert_eq!(args.output.unwrap().as_os_str().as_bytes(), b"\xff");
    }
}
