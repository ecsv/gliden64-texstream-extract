// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! GLideN64 TexStream Extraction tool for debugging
//!
//! Example usage:
//! gliden64_texstream_extract --input MUPEN64PLUS.hts -vv -p MUPEN64PLUS > mupen64plus.tar

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::process::ExitCode;

use gliden64_texstream_extract::cli;
use gliden64_texstream_extract::extract;

const EXIT_USAGE: u8 = 1;
const EXIT_CONVERSION: u8 = 2;

/// Like eprintln!, but without panicking when stderr is broken.
fn report(msg: impl std::fmt::Display) {
    let _ = writeln!(io::stderr(), "{msg}");
}

fn main() -> ExitCode {
    let args = match cli::parse(std::env::args_os()) {
        Ok(args) => args,
        // help is printed to stdout
        Err(e) if !e.use_stderr() => {
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(EXIT_USAGE);
        }
    };

    let input = match File::open(&args.input) {
        Ok(file) => file,
        Err(e) => {
            report(format_args!(
                "Could not open input file {}: {e}",
                args.input.display()
            ));
            return ExitCode::from(EXIT_USAGE);
        }
    };

    let output: Box<dyn Write> = match &args.output {
        Some(path) => match File::create(path) {
            Ok(file) => Box::new(file),
            Err(e) => {
                report(format_args!(
                    "Could not open output file {}: {e}",
                    path.display()
                ));
                return ExitCode::from(EXIT_USAGE);
            }
        },
        None => Box::new(io::stdout().lock()),
    };

    let input = BufReader::new(input);
    let output = BufWriter::new(output);

    match extract(input, output, io::stderr().lock(), &args.options) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            report(e);
            ExitCode::from(EXIT_CONVERSION)
        }
    }
}
