use crate::{Encoding, Operation, Stop};
use serde::Serialize;
use std::{fmt, ops::Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ending {
    Lf,
    CrLf,
    Cr,
    Missing,
}

impl Ending {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
            Self::Missing => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    Stopped(Stop),
    Invalid(Encoding, usize),
    NonReversible(Encoding, usize),
    InvalidUtf8(usize),
    InvalidUtf16(usize),
    Nul(usize),
    Utf16,
}

impl From<Stop> for TextError {
    fn from(stop: Stop) -> Self {
        Self::Stopped(stop)
    }
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped(stop) => stop.fmt(f),
            Self::Invalid(enc, i) => write!(f, "invalid {enc} at byte {i}"),
            Self::NonReversible(enc, i) => write!(f, "non-reversible {enc} sequence at byte {i}"),
            Self::InvalidUtf8(i) => write!(f, "invalid UTF-8 at byte {i}"),
            Self::InvalidUtf16(i) => write!(f, "invalid UTF-16 at byte {i}"),
            Self::Nul(i) => write!(f, "binary input (NUL at byte {i})"),
            Self::Utf16 => f.write_str("expected UTF-8, found UTF-16 BOM"),
        }
    }
}

impl std::error::Error for TextError {}

/// Strict decoding is reversible. Offsets index decoded UTF-8, excluding the BOM.
#[derive(Debug)]
pub struct Document {
    text: String,
    offsets: Vec<usize>,
    encoding: Encoding,
}

impl Document {
    pub fn decode(bytes: Vec<u8>) -> Result<Self, TextError> {
        Self::decode_in(bytes, &Operation::default())
    }

    pub fn decode_in(bytes: Vec<u8>, op: &Operation) -> Result<Self, TextError> {
        Self::decode_as_in(bytes, None, op)
    }

    pub fn decode_as(bytes: Vec<u8>, encoding: Encoding) -> Result<Self, TextError> {
        Self::decode_as_in(bytes, Some(encoding), &Operation::default())
    }

    pub fn decode_as_in(
        bytes: Vec<u8>,
        requested: Option<Encoding>,
        op: &Operation,
    ) -> Result<Self, TextError> {
        op.check()?;
        use Encoding::*;
        let bom = match bytes.get(..2) {
            Some([0xff, 0xfe]) => Some(Utf16Le),
            Some([0xfe, 0xff]) => Some(Utf16Be),
            _ => None,
        };
        let encoding = match requested.or(bom) {
            None | Some(Utf8 | Utf8Bom) => return Self::utf8_in(bytes, op),
            Some(enc) if !enc.is_utf16() => {
                if let Some(pos) = bytes.iter().position(|&b| b == 0) {
                    return Err(TextError::Nul(pos));
                }
                let text = enc.decode_legacy(&bytes, op)?;
                return Ok(Self::index(text, enc, false, op)?);
            }
            Some(enc) => {
                let little = matches!(enc, Utf16Le | Utf16LeNoBom);
                match bom {
                    Some(found) if (found == Utf16Le) != little => {
                        return Err(TextError::Invalid(enc, 0));
                    }
                    Some(found) => found,
                    None if little => Utf16LeNoBom,
                    None => Utf16BeNoBom,
                }
            }
        };
        op.reserve(bytes.len().saturating_mul(5) / 2)?;
        if !bytes.len().is_multiple_of(2) {
            return Err(TextError::InvalidUtf16(bytes.len() - 1));
        }
        let units = bytes[encoding.bom().len()..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| {
                if matches!(encoding, Utf16Le | Utf16LeNoBom) {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            });
        let mut text = String::new();
        let mut pos = encoding.bom().len();
        for (index, result) in char::decode_utf16(units).enumerate() {
            op.checkpoint(index)?;
            let ch = result.map_err(|_| TextError::InvalidUtf16(pos))?;
            if ch == '\0' {
                return Err(TextError::Nul(pos));
            }
            text.push(ch);
            pos += ch.len_utf16() * 2;
        }
        Ok(Self::index(text, encoding, false, op)?)
    }

    pub fn from_utf8(bytes: Vec<u8>) -> Result<Self, TextError> {
        Self::utf8_in(bytes, &Operation::default())
    }

    fn utf8_in(bytes: Vec<u8>, op: &Operation) -> Result<Self, TextError> {
        op.reserve(bytes.len())?;
        if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) {
            return Err(TextError::Utf16);
        }
        let mut text = String::from_utf8(bytes)
            .map_err(|e| TextError::InvalidUtf8(e.utf8_error().valid_up_to()))?;
        if let Some(i) = text.find('\0') {
            return Err(TextError::Nul(i));
        }
        let encoding = if text.starts_with('\u{feff}') {
            text.drain(..3);
            Encoding::Utf8Bom
        } else {
            Encoding::Utf8
        };
        Ok(Self::index(text, encoding, false, op)?)
    }

    fn index(
        text: String,
        encoding: Encoding,
        lf_only: bool,
        op: &Operation,
    ) -> Result<Self, Stop> {
        op.reserve(size_of::<usize>())?;
        let mut offsets = vec![0];
        let bytes = text.as_bytes();
        for (i, &byte) in bytes.iter().enumerate() {
            if i.is_multiple_of(65536) {
                op.check()?;
            }
            if byte == b'\n' || (!lf_only && byte == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
                op.reserve(size_of::<usize>())?;
                offsets.push(i + 1);
            }
        }
        if offsets.last() != Some(&text.len()) {
            op.reserve(size_of::<usize>())?;
            offsets.push(text.len());
        }
        op.check()?;
        Ok(Self {
            text,
            offsets,
            encoding,
        })
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    pub fn has_bom(&self) -> bool {
        !self.encoding.bom().is_empty()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        // Patch views keep a UTF-8 signature as ordinary payload.
        if self.encoding == Encoding::Utf8 {
            return self.text.as_bytes().to_vec();
        }
        self.encoding
            .encode(&self.text)
            .expect("only reversible documents are indexed")
    }

    /// Git patch coordinates count LF only. Retain the UTF-8 BOM as payload.
    /// For non-UTF-8 encodings this returns a transcoded UTF-8 preview.
    pub fn into_patch_view(self) -> Self {
        self.into_patch_view_in(&Operation::default())
            .expect("unlimited patch view")
    }

    pub fn into_patch_view_in(mut self, op: &Operation) -> Result<Self, Stop> {
        op.check()?;
        if self.encoding == Encoding::Utf8Bom {
            self.text.insert(0, '\u{feff}');
        } else if !self.text.contains('\r') {
            self.encoding = Encoding::Utf8;
            return Ok(self);
        }
        Self::index(self.text, Encoding::Utf8, true, op)
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn line_count(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Decoded text, including line terminators.
    pub fn slice(&self, lines: Range<usize>) -> &str {
        &self.text[self.offsets[lines.start]..self.offsets[lines.end]]
    }

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = &str> + ExactSizeIterator + Clone {
        self.offsets.windows(2).map(|p| &self.text[p[0]..p[1]])
    }

    /// The decoded contents of a single indexed line, excluding its own ending.
    pub fn line_text(&self, line: usize) -> &str {
        let raw = self.slice(line..line + 1);
        &raw[..raw.len() - Self::line_ending(raw).as_str().len()]
    }

    pub fn ending(&self, line: usize) -> Ending {
        Self::line_ending(self.slice(line..line + 1))
    }

    fn line_ending(raw: &str) -> Ending {
        if raw.ends_with("\r\n") {
            Ending::CrLf
        } else if raw.ends_with('\n') {
            Ending::Lf
        } else if raw.ends_with('\r') {
            Ending::Cr
        } else {
            Ending::Missing
        }
    }
}
