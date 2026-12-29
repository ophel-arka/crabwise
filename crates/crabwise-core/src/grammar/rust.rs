//! Rust's hash-delimited raw strings and nested comments require a counter.
use super::Element;
use crate::{Operation, Stop};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Lexer {
    block_depth: usize,
    string: Option<Delimiter>,
}

struct Delimiter {
    end: String,
    raw: bool,
    multiline: bool,
}

impl Lexer {
    pub fn scan(
        &mut self,
        line: &str,
        op: &Operation,
        mut emit: impl FnMut(Range<usize>, Element) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let bytes = line.as_bytes();
        let mut i = 0;
        let mut start = 0;
        // Only ASCII delimiter bytes are inspected. Every emitted boundary
        // is either at a delimiter or at the end of the line.
        while i < bytes.len() {
            op.checkpoint(i)?;
            let from = i;
            let element;
            if self.block_depth > 0 {
                element = Element::Comment;
            } else if self.string.is_some() {
                element = Element::String;
            } else if matches!(bytes[i], b' ' | b'\t') {
                while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
                    op.checkpoint(i)?;
                    i += 1;
                }
                element = match (from == 0, i == bytes.len()) {
                    (true, true) => Element::BlankSpace,
                    (true, false) => Element::LeadingSpace,
                    (false, true) => Element::TrailingSpace,
                    _ => Element::InnerSpace,
                };
            } else if bytes[i..].starts_with(b"//") {
                element = Element::Comment;
                i = bytes.len();
            } else if bytes[i..].starts_with(b"/*") {
                self.block_depth = 1;
                element = Element::Comment;
                i += 2;
            } else if let Some((n, delimiter)) = delimiter(&bytes[i..]) {
                self.string = Some(delimiter);
                element = Element::String;
                i += n;
            } else {
                i += 1;
                continue;
            }
            if self.block_depth > 0 {
                while i < bytes.len() {
                    op.checkpoint(i)?;
                    if bytes[i..].starts_with(b"*/") {
                        i += 2;
                        self.block_depth -= 1;
                        if self.block_depth == 0 {
                            break;
                        }
                    } else if bytes[i..].starts_with(b"/*") {
                        i += 2;
                        self.block_depth += 1;
                    } else {
                        i += 1;
                    }
                }
            } else if let Some(d) = &self.string {
                let mut continued = false;
                while i < bytes.len() {
                    op.checkpoint(i)?;
                    if bytes[i..].starts_with(d.end.as_bytes()) {
                        i += d.end.len();
                        self.string = None;
                        break;
                    }
                    if !d.raw && bytes[i] == b'\\' {
                        continued = i + 1 == bytes.len();
                        i += 1;
                    }
                    i = (i + 1).min(bytes.len());
                }
                if !continued && self.string.as_ref().is_some_and(|s| !s.multiline) {
                    self.string = None;
                }
            }
            if start < from {
                emit(start..from, Element::Text)?;
            }
            emit(from..i, element)?;
            start = i;
        }
        if start < i {
            emit(start..i, Element::Text)?;
        }
        Ok(())
    }
}

fn delimiter(bytes: &[u8]) -> Option<(usize, Delimiter)> {
    let quote = bytes[0];
    if quote == b'r' {
        let hashes = bytes[1..].iter().take_while(|&&b| b == b'#').count();
        if hashes <= 255 && bytes.get(hashes + 1) == Some(&b'"') {
            return Some((
                hashes + 2,
                Delimiter {
                    end: format!("\"{}", "#".repeat(hashes)),
                    raw: true,
                    multiline: true,
                },
            ));
        }
    }
    if !matches!(quote, b'"' | b'\'') {
        return None;
    }
    if quote == b'\'' {
        // Lifetimes and labels are not character literals.
        let first = *bytes.get(1)?;
        let size = match first {
            0..=127 => 1,
            128..=223 => 2,
            224..=239 => 3,
            _ => 4,
        };
        if first != b'\\' && bytes.get(1 + size) != Some(&quote) {
            return None;
        }
    }
    Some((
        1,
        Delimiter {
            end: (quote as char).to_string(),
            raw: false,
            multiline: quote == b'"',
        },
    ))
}
