// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Config header at the start of a texture cache.

use std::fmt::Write;

pub const HIRESTEXTURES_MASK: u32 = 0x000f_0000;
pub const NO_HIRESTEXTURES: u32 = 0x0000_0000;
pub const GHQ_HIRESTEXTURES: u32 = 0x0001_0000;
pub const RICE_HIRESTEXTURES: u32 = 0x0002_0000;
pub const JABO_HIRESTEXTURES: u32 = 0x0003_0000;

pub const TILE_HIRESTEX: u32 = 0x0400_0000;
pub const FORCE16BPP_HIRESTEX: u32 = 0x1000_0000;
pub const GZ_HIRESTEXCACHE: u32 = 0x0080_0000;
pub const LET_TEXARTISTS_FLY: u32 = 0x4000_0000;

pub const FILTER_MASK: u32 = 0x0000_00ff;
pub const NO_FILTER: u32 = 0x0000_0000;
pub const SMOOTH_FILTER_1: u32 = 0x0000_0001;
pub const SMOOTH_FILTER_2: u32 = 0x0000_0002;
pub const SMOOTH_FILTER_3: u32 = 0x0000_0003;
pub const SMOOTH_FILTER_4: u32 = 0x0000_0004;
pub const SHARP_FILTER_1: u32 = 0x0000_0010;
pub const SHARP_FILTER_2: u32 = 0x0000_0020;

pub const ENHANCEMENT_MASK: u32 = 0x0000_0f00;
pub const NO_ENHANCEMENT: u32 = 0x0000_0000;
pub const X2_ENHANCEMENT: u32 = 0x0000_0100;
pub const X2SAI_ENHANCEMENT: u32 = 0x0000_0200;
pub const HQ2X_ENHANCEMENT: u32 = 0x0000_0300;
pub const LQ2X_ENHANCEMENT: u32 = 0x0000_0400;
pub const HQ4X_ENHANCEMENT: u32 = 0x0000_0500;
pub const HQ2XS_ENHANCEMENT: u32 = 0x0000_0600;
pub const LQ2XS_ENHANCEMENT: u32 = 0x0000_0700;
pub const BRZ2X_ENHANCEMENT: u32 = 0x0000_0800;
pub const BRZ3X_ENHANCEMENT: u32 = 0x0000_0900;
pub const BRZ4X_ENHANCEMENT: u32 = 0x0000_0a00;
pub const BRZ5X_ENHANCEMENT: u32 = 0x0000_0b00;

pub const FORCE16BPP_TEX: u32 = 0x2000_0000;
pub const GZ_TEXCACHE: u32 = 0x0040_0000;

pub const FILE_CACHE_MASK: u32 = 0x0030_0000;
pub const FILE_TEXCACHE: u32 = 0x0010_0000;
pub const FILE_HIRESTEXCACHE: u32 = 0x0020_0000;

const HIRES_BITS: u32 = HIRESTEXTURES_MASK
    | TILE_HIRESTEX
    | FORCE16BPP_HIRESTEX
    | GZ_HIRESTEXCACHE
    | LET_TEXARTISTS_FLY
    | FILE_CACHE_MASK;
const TEX_BITS: u32 =
    FILTER_MASK | ENHANCEMENT_MASK | FORCE16BPP_TEX | GZ_TEXCACHE | FILE_CACHE_MASK;

/// Kind of texture cache, which decides how the config header is interpreted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputType {
    #[default]
    Unknown,
    Hires,
    Tex,
}

impl InputType {
    /// Config bits which have a meaning for this kind of cache.
    pub fn known_bits(self) -> u32 {
        match self {
            InputType::Unknown => HIRES_BITS | TEX_BITS,
            InputType::Hires => HIRES_BITS,
            InputType::Tex => TEX_BITS,
        }
    }
}

/// Config bits which are not understood for the given kind of cache.
pub fn unknown_bits(config: u32, input_type: InputType) -> u32 {
    config & !input_type.known_bits()
}

/// TexStream caches are stored in a file with an index, the other caches are
/// a plain stream of textures.
pub fn is_texstream(config: u32) -> bool {
    config & FILE_CACHE_MASK != 0
}

fn bool_str(config: u32, bit: u32) -> &'static str {
    if config & bit != 0 { "True" } else { "False" }
}

const UNSUPPORTED: &str = "set to an unsupported format";

fn hires_str(config: u32) -> &'static str {
    match config & HIRESTEXTURES_MASK {
        NO_HIRESTEXTURES => "0",
        RICE_HIRESTEXTURES => "1",
        _ => UNSUPPORTED,
    }
}

fn filter_str(config: u32) -> &'static str {
    match config & FILTER_MASK {
        NO_FILTER => "0",
        SMOOTH_FILTER_1 => "1",
        SMOOTH_FILTER_2 => "2",
        SMOOTH_FILTER_3 => "3",
        SMOOTH_FILTER_4 => "4",
        SHARP_FILTER_1 => "5",
        SHARP_FILTER_2 => "6",
        _ => UNSUPPORTED,
    }
}

fn enhancement_str(config: u32) -> &'static str {
    match config & ENHANCEMENT_MASK {
        NO_ENHANCEMENT => "0",
        X2_ENHANCEMENT => "2",
        X2SAI_ENHANCEMENT => "3",
        HQ2X_ENHANCEMENT => "4",
        HQ2XS_ENHANCEMENT => "5",
        LQ2X_ENHANCEMENT => "6",
        LQ2XS_ENHANCEMENT => "7",
        HQ4X_ENHANCEMENT => "8",
        BRZ2X_ENHANCEMENT => "9",
        BRZ3X_ENHANCEMENT => "10",
        BRZ4X_ENHANCEMENT => "11",
        BRZ5X_ENHANCEMENT => "12",
        _ => UNSUPPORTED,
    }
}

fn file_cache_str(config: u32) -> &'static str {
    match config & FILE_CACHE_MASK {
        FILE_TEXCACHE => "texstream",
        FILE_HIRESTEXCACHE => "hirestexstream",
        _ => "memory cache",
    }
}

/// Human readable description of the config header, using the GLideN64
/// option names.
pub fn describe(config: u32, input_type: InputType) -> String {
    let known = input_type.known_bits();
    let has = |mask: u32| known & mask == mask;
    let mut out = String::from("Config Header:\n");

    // writing to a String cannot fail
    let mut line = |name: &str, value: &str| {
        let _ = writeln!(out, "\t{name}: {value}");
    };

    if has(HIRESTEXTURES_MASK) {
        line("txHiresEnable", hires_str(config));
    }
    if has(TILE_HIRESTEX) {
        line("ghq_hirs_tile", bool_str(config, TILE_HIRESTEX));
    }
    if has(FORCE16BPP_HIRESTEX) {
        line("txForce16bpp", bool_str(config, FORCE16BPP_HIRESTEX));
    }
    if has(GZ_HIRESTEXCACHE) {
        line("txCacheCompression", bool_str(config, GZ_HIRESTEXCACHE));
    }
    if has(LET_TEXARTISTS_FLY) {
        line(
            "txHiresFullAlphaChannel",
            bool_str(config, LET_TEXARTISTS_FLY),
        );
    }
    if has(FILTER_MASK) {
        line("txFilterMode", filter_str(config));
    }
    if has(ENHANCEMENT_MASK) {
        line("txEnhancementMode", enhancement_str(config));
    }
    if has(FORCE16BPP_TEX) {
        line("txForce16bpp", bool_str(config, FORCE16BPP_TEX));
    }
    if has(GZ_TEXCACHE) {
        line("txCacheCompression", bool_str(config, GZ_TEXCACHE));
    }
    if has(FILE_CACHE_MASK) {
        line("FileCache", file_cache_str(config));
    }

    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_bits_depend_on_type() {
        let tex_bit = SMOOTH_FILTER_1;
        let hires_bit = TILE_HIRESTEX;

        assert_eq!(unknown_bits(tex_bit | hires_bit, InputType::Unknown), 0);
        assert_eq!(unknown_bits(tex_bit | hires_bit, InputType::Tex), hires_bit);
        assert_eq!(unknown_bits(tex_bit | hires_bit, InputType::Hires), tex_bit);
        assert_eq!(unknown_bits(FILE_TEXCACHE, InputType::Tex), 0);
        assert_eq!(unknown_bits(FILE_HIRESTEXCACHE, InputType::Hires), 0);
    }

    #[test]
    fn never_used_bits_are_unknown() {
        let unused = !(HIRES_BITS | TEX_BITS);
        assert_eq!(unused, 0x8b00_f000);
        for t in [InputType::Unknown, InputType::Hires, InputType::Tex] {
            assert_eq!(unknown_bits(0xffff_ffff, t) & unused, unused);
        }
    }

    #[test]
    fn texstream_detection() {
        assert!(!is_texstream(0));
        assert!(!is_texstream(!FILE_CACHE_MASK));
        assert!(is_texstream(FILE_TEXCACHE));
        assert!(is_texstream(FILE_HIRESTEXCACHE));
        assert!(is_texstream(FILE_CACHE_MASK));
    }

    #[test]
    fn describe_tex() {
        let config = GZ_TEXCACHE | X2SAI_ENHANCEMENT | SMOOTH_FILTER_1;
        assert_eq!(
            describe(config, InputType::Tex),
            "Config Header:\n\
             \ttxFilterMode: 1\n\
             \ttxEnhancementMode: 3\n\
             \ttxForce16bpp: False\n\
             \ttxCacheCompression: True\n\
             \tFileCache: memory cache\n\
             \n"
        );
    }

    #[test]
    fn describe_hires() {
        let config = RICE_HIRESTEXTURES | TILE_HIRESTEX | LET_TEXARTISTS_FLY | FILE_HIRESTEXCACHE;
        assert_eq!(
            describe(config, InputType::Hires),
            "Config Header:\n\
             \ttxHiresEnable: 1\n\
             \tghq_hirs_tile: True\n\
             \ttxForce16bpp: False\n\
             \ttxCacheCompression: False\n\
             \ttxHiresFullAlphaChannel: True\n\
             \tFileCache: hirestexstream\n\
             \n"
        );
    }

    #[test]
    fn describe_unknown_lists_everything() {
        let text = describe(
            FORCE16BPP_HIRESTEX | FORCE16BPP_TEX | FILE_TEXCACHE,
            InputType::Unknown,
        );
        assert_eq!(text.lines().count(), 12);
        assert!(text.contains(
            "\ttxForce16bpp: True\n\ttxCacheCompression: False\n\ttxHiresFullAlphaChannel"
        ));
        assert!(text.contains(
            "\ttxForce16bpp: True\n\ttxCacheCompression: False\n\tFileCache: texstream\n"
        ));
    }

    #[test]
    fn unsupported_values() {
        let unsupported = |config, t| describe(config, t).matches(UNSUPPORTED).count();

        assert_eq!(unsupported(GHQ_HIRESTEXTURES, InputType::Hires), 1);
        assert_eq!(unsupported(JABO_HIRESTEXTURES, InputType::Hires), 1);
        assert_eq!(unsupported(0x0000_0005, InputType::Tex), 1);
        assert_eq!(unsupported(0x0000_0011, InputType::Tex), 1);
        assert_eq!(unsupported(0x0000_0c00, InputType::Tex), 1);
        assert_eq!(unsupported(0, InputType::Unknown), 0);
    }

    #[test]
    fn filter_values() {
        let expected = [
            (NO_FILTER, "0"),
            (SMOOTH_FILTER_1, "1"),
            (SMOOTH_FILTER_2, "2"),
            (SMOOTH_FILTER_3, "3"),
            (SMOOTH_FILTER_4, "4"),
            (SHARP_FILTER_1, "5"),
            (SHARP_FILTER_2, "6"),
        ];
        for (bits, value) in expected {
            assert_eq!(filter_str(bits), value, "filter {bits:#x}");
        }
    }

    #[test]
    fn enhancement_values() {
        let expected = [
            (NO_ENHANCEMENT, "0"),
            (X2_ENHANCEMENT, "2"),
            (X2SAI_ENHANCEMENT, "3"),
            (HQ2X_ENHANCEMENT, "4"),
            (HQ2XS_ENHANCEMENT, "5"),
            (LQ2X_ENHANCEMENT, "6"),
            (LQ2XS_ENHANCEMENT, "7"),
            (HQ4X_ENHANCEMENT, "8"),
            (BRZ2X_ENHANCEMENT, "9"),
            (BRZ3X_ENHANCEMENT, "10"),
            (BRZ4X_ENHANCEMENT, "11"),
            (BRZ5X_ENHANCEMENT, "12"),
        ];
        for (bits, value) in expected {
            assert_eq!(enhancement_str(bits), value, "enhancement {bits:#x}");
        }
    }

    #[test]
    fn file_cache_values() {
        assert_eq!(file_cache_str(0), "memory cache");
        assert_eq!(file_cache_str(FILE_TEXCACHE), "texstream");
        assert_eq!(file_cache_str(FILE_HIRESTEXCACHE), "hirestexstream");
        assert_eq!(file_cache_str(FILE_CACHE_MASK), "memory cache");
    }
}
