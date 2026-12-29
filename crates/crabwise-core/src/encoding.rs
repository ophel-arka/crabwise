//! Explicit text encodings. Each document remembers its actual BOM. Only
//! reversible decoding is accepted: source offsets and saved bytes must agree.
use crate::{Operation, TextError};
use serde::Serialize;
use std::{fmt, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Utf16LeNoBom,
    Utf16BeNoBom,
    #[serde(rename = "windows_1252")]
    Windows1252,
    #[serde(rename = "iso_8859_1")]
    Latin1,
    #[serde(rename = "iso_8859_15")]
    Latin9,
    #[serde(rename = "windows_1250")]
    Windows1250,
    #[serde(rename = "windows_1251")]
    Windows1251,
    Cp850,
    Cp437,
    ShiftJis,
    Gb18030,
}

impl FromStr for Encoding {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        Ok(
            match name
                .to_ascii_lowercase()
                .replace(['-', '_', ' '], "")
                .as_str()
            {
                "utf8" | "utf8nobom" | "65001" => Self::Utf8,
                "utf8bom" => Self::Utf8Bom,
                "utf16le" | "utf16lebom" | "1200" => Self::Utf16Le,
                "utf16be" | "utf16bebom" | "1201" => Self::Utf16Be,
                "utf16lenobom" => Self::Utf16LeNoBom,
                "utf16benobom" => Self::Utf16BeNoBom,
                "windows1252" | "cp1252" | "1252" => Self::Windows1252,
                "latin1" | "iso88591" | "28591" => Self::Latin1,
                "latin9" | "iso885915" | "28605" => Self::Latin9,
                "windows1250" | "cp1250" | "1250" => Self::Windows1250,
                "windows1251" | "cp1251" | "1251" => Self::Windows1251,
                "cp850" | "850" => Self::Cp850,
                "cp437" | "437" => Self::Cp437,
                "shiftjis" | "sjis" | "cp932" | "932" => Self::ShiftJis,
                "gb18030" | "54936" => Self::Gb18030,
                _ => {
                    return Err(format!(
                        "unknown encoding '{name}'. Use utf8, utf8-bom, utf16-le, utf16-be, utf16-le-no-bom, utf16-be-no-bom, windows-1252/1250/1251, iso-8859-1/15, cp850, cp437, shift_jis or gb18030"
                    ));
                }
            },
        )
    }
}

/// A missing per-file flag inherits the common choice. Explicit 'auto'
/// restores BOM detection and strict UTF-8 for just that file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputEncoding(pub Option<Encoding>);

impl FromStr for InputEncoding {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        if name.eq_ignore_ascii_case("auto") {
            Ok(Self(None))
        } else {
            Ok(Self(Some(name.parse()?)))
        }
    }
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE BOM",
            Self::Utf16Be => "UTF-16 BE BOM",
            Self::Utf16LeNoBom => "UTF-16 LE no BOM",
            Self::Utf16BeNoBom => "UTF-16 BE no BOM",
            Self::Windows1252 => "Windows-1252",
            Self::Latin1 => "ISO-8859-1",
            Self::Latin9 => "ISO-8859-15",
            Self::Windows1250 => "Windows-1250",
            Self::Windows1251 => "Windows-1251",
            Self::Cp850 => "CP850",
            Self::Cp437 => "CP437",
            Self::ShiftJis => "Shift_JIS",
            Self::Gb18030 => "GB18030",
        }
    }

    pub fn bom(self) -> &'static [u8] {
        match self {
            Self::Utf8Bom => b"\xef\xbb\xbf",
            Self::Utf16Le => b"\xff\xfe",
            Self::Utf16Be => b"\xfe\xff",
            _ => &[],
        }
    }

    pub fn is_utf16(self) -> bool {
        matches!(
            self,
            Self::Utf16Le | Self::Utf16Be | Self::Utf16LeNoBom | Self::Utf16BeNoBom
        )
    }

    pub fn is_utf8(self) -> bool {
        matches!(self, Self::Utf8 | Self::Utf8Bom)
    }

    /// Exact for decoded text. For output this is an allocation estimate
    /// until append checks that the characters can be represented.
    pub fn byte_len(self, text: &str) -> usize {
        if self.is_utf16() {
            text.encode_utf16().count() * 2
        } else if self.is_utf8() || text.is_ascii() {
            text.len()
        } else if matches!(self, Self::ShiftJis | Self::Gb18030) {
            self.codec().unwrap().encode(text).0.len()
        } else {
            text.chars().count()
        }
    }

    fn codec(self) -> Option<&'static encoding_rs::Encoding> {
        use encoding_rs::*;
        Some(match self {
            Self::Windows1252 => WINDOWS_1252,
            Self::Windows1250 => WINDOWS_1250,
            Self::Windows1251 => WINDOWS_1251,
            Self::Latin9 => ISO_8859_15,
            Self::ShiftJis => SHIFT_JIS,
            Self::Gb18030 => GB18030,
            _ => return None,
        })
    }

    fn dos(self) -> Option<&'static [char; 128]> {
        match self {
            Self::Cp437 => Some(&CP437),
            Self::Cp850 => Some(&CP850),
            _ => None,
        }
    }

    pub(crate) fn decode_legacy(self, bytes: &[u8], op: &Operation) -> Result<String, TextError> {
        op.reserve(bytes.len().saturating_mul(4))?;
        let mut text = String::new();
        if let Some(codec) = self.codec() {
            use encoding_rs::DecoderResult;
            let mut decoder = codec.new_decoder_without_bom_handling();
            let mut pos = 0;
            let mut verified = 0;
            for chunk in bytes.chunks(65536) {
                op.check()?;
                let start = text.len();
                text.reserve(
                    decoder
                        .max_utf8_buffer_length_without_replacement(chunk.len())
                        .ok_or(crate::Stop::Memory)?,
                );
                let last = pos + chunk.len() == bytes.len();
                let (status, used) =
                    decoder.decode_to_string_without_replacement(chunk, &mut text, last);
                pos += used;
                match status {
                    DecoderResult::InputEmpty => {}
                    DecoderResult::Malformed(n, after) => {
                        return Err(TextError::Invalid(
                            self,
                            pos.saturating_sub(n as usize + after as usize),
                        ));
                    }
                    DecoderResult::OutputFull => return Err(crate::Stop::Memory.into()),
                }
                // A decoder may accept different byte sequences for the same
                // character. Never silently canonicalize a file on save.
                if matches!(self, Self::ShiftJis | Self::Gb18030) {
                    let (back, _, errors) = codec.encode(&text[start..]);
                    if errors || !bytes[verified..].starts_with(&back) {
                        let same = bytes[verified..]
                            .iter()
                            .zip(back.iter())
                            .take_while(|(a, b)| a == b)
                            .count();
                        return Err(TextError::NonReversible(self, verified + same));
                    }
                    verified += back.len();
                    if last && verified != bytes.len() {
                        return Err(TextError::NonReversible(self, verified));
                    }
                }
            }
        } else {
            // Latin-1 is the literal ISO mapping, not the web label alias.
            let table = self.dos();
            for (i, &byte) in bytes.iter().enumerate() {
                op.checkpoint(i)?;
                text.push(match table {
                    Some(t) if byte >= 128 => t[(byte - 128) as usize],
                    _ => char::from(byte),
                });
            }
        }
        Ok(text)
    }

    pub fn encode(self, text: &str) -> Result<Vec<u8>, String> {
        let mut bytes = self.bom().to_vec();
        self.append(&mut bytes, text, 0)?;
        self.validate_output(&bytes)?;
        Ok(bytes)
    }

    /// The leading character of a selection can become a signature only
    /// after splicing. Never let a reload silently eat it or change endian.
    pub(crate) fn validate_output(self, bytes: &[u8]) -> Result<(), String> {
        if self == Self::Utf8 && bytes.starts_with(Self::Utf8Bom.bom())
            || self.is_utf16()
                && self.bom().is_empty()
                && (bytes.starts_with(Self::Utf16Le.bom())
                    || bytes.starts_with(Self::Utf16Be.bom()))
        {
            return Err(format!(
                "The first character looks like a BOM in {self}. Choose UTF-8 BOM."
            ));
        }
        Ok(())
    }

    pub(crate) fn append(
        self,
        bytes: &mut Vec<u8>,
        text: &str,
        offset: usize,
    ) -> Result<(), String> {
        let invalid = |i: usize, ch: char| {
            format!(
                "U+{:04X} at UTF-8 byte {} cannot be represented in {self}. Choose UTF-8.",
                ch as u32,
                offset + i
            )
        };
        match self {
            Self::Utf16Le | Self::Utf16LeNoBom => {
                bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes))
            }
            Self::Utf16Be | Self::Utf16BeNoBom => {
                bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes))
            }
            _ if self.is_utf8() || text.is_ascii() => bytes.extend_from_slice(text.as_bytes()),
            _ if let Some(codec) = self.codec() => {
                let (encoded, _, errors) = codec.encode(text);
                // Reject best-fit mappings too (e.g. yen to backslash in Shift_JIS).
                if errors
                    || codec
                        .decode_without_bom_handling_and_without_replacement(&encoded)
                        .as_deref()
                        != Some(text)
                {
                    for (i, ch) in text.char_indices() {
                        let part = &text[i..i + ch.len_utf8()];
                        let (raw, _, errors) = codec.encode(part);
                        if errors
                            || codec
                                .decode_without_bom_handling_and_without_replacement(&raw)
                                .as_deref()
                                != Some(part)
                        {
                            return Err(invalid(i, ch));
                        }
                    }
                    return Err(format!("Cannot round-trip {self}. Choose UTF-8."));
                }
                bytes.extend_from_slice(&encoded);
            }
            _ => {
                let table = self.dos();
                for (i, ch) in text.char_indices() {
                    let byte = match table {
                        Some(t) if !ch.is_ascii() => {
                            t.iter().position(|&x| x == ch).map(|p| p as u8 + 128)
                        }
                        _ => u8::try_from(ch as u32).ok(),
                    };
                    bytes.push(byte.ok_or_else(|| invalid(i, ch))?);
                }
            }
        }
        Ok(())
    }
}

// Upper halves of IBM 437 and 850. Reproducible with Python's standard
// codecs: bytes(range(128, 256)).decode('cp437') or decode('cp850').
const CP437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ',
    'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ',
    'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕',
    '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐',
    '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±',
    '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];
const CP850: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ',
    'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ',
    'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©',
    '╣', '║', '╗', '╝', '¢', '¥', '┐', '└', '┴', '┬', '├', '─', '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '¤', 'ð', 'Ð', 'Ê', 'Ë', 'È', 'ı', 'Í', 'Î', 'Ï', '┘', '┌', '█', '▄', '¦', 'Ì',
    '▀', 'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´', '\u{ad}',
    '±', '‗', '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{a0}',
];
