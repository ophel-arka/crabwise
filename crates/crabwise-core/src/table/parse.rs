use super::{Cell, Delimiter, Record, Table};
use crate::{Document, Operation};

/// Score complete logical records, ignoring delimiters inside quoted fields.
/// The extension breaks ties and covers single-column or empty inputs.
fn detect(text: &str, tab_hint: bool) -> char {
    let choices = if tab_hint { *b"\t,;|" } else { *b",;\t|" };
    let mut best = (0, 0, 0);
    let mut result = choices[0];
    for sep in choices {
        let mut counts = [0usize; 32];
        let (mut n, mut quoted, mut start, mut data) = (0, false, true, false);
        for &c in text.as_bytes().iter().take(128 * 1024) {
            if c == b'"' && (quoted || start) {
                quoted = !quoted;
                start = !quoted;
            } else if !quoted && matches!(c, b'\r' | b'\n') {
                if data {
                    n += 1;
                    if n == counts.len() {
                        break;
                    }
                }
                data = false;
                start = true;
                continue;
            } else {
                start = !quoted && c == sep;
                counts[n] += usize::from(start);
            }
            data = true;
        }
        let present = counts.iter().filter(|&&k| k > 0).count();
        let score = counts
            .iter()
            .copied()
            .filter(|&k| k > 0)
            .map(|k| (counts.iter().filter(|&&v| v == k).count(), present, k))
            .max()
            .unwrap_or_default();
        if score > best {
            best = score;
            result = sep;
        }
    }
    result as char
}

fn newline(bytes: &[u8], at: usize) -> usize {
    if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
        2
    } else {
        1
    }
}

pub(super) fn read(
    doc: &Document,
    delimiter: Delimiter,
    tab_hint: bool,
    op: &Operation,
) -> Result<Table, String> {
    let text = doc.as_str();
    let encoding = doc.encoding();
    let sep = match delimiter {
        Delimiter::Auto => detect(text, tab_hint),
        Delimiter::Char(ch) if ch.is_ascii() && !matches!(ch, '\0' | '\r' | '\n' | '"') => ch,
        _ => return Err("invalid table delimiter".into()),
    };
    let bytes = text.as_bytes();
    let mut raw = encoding.bom().len();
    let mut records = Vec::new();
    let (mut i, mut line, mut width) = (0, 1, 0);
    while i < bytes.len() {
        op.reserve(2 * size_of::<Record>())?;
        let mut record = Record {
            line,
            cells: Vec::new(),
        };
        loop {
            op.checkpoint(record.cells.len())?;
            op.reserve(2 * size_of::<Cell>())?;
            let start = i;
            let first_line = line;
            let quoted = bytes.get(i) == Some(&b'"');
            if quoted {
                i += 1;
                loop {
                    op.checkpoint(i / 2)?;
                    match bytes.get(i) {
                        None => {
                            return Err(format!("line {first_line}: unterminated quoted field"));
                        }
                        Some(b'"') if bytes.get(i + 1) == Some(&b'"') => i += 2,
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\r' | b'\n') => {
                            line += 1;
                            i += newline(bytes, i);
                        }
                        _ => i += 1,
                    }
                }
                if let Some(&next) = bytes.get(i)
                    && next != sep as u8
                    && !matches!(next, b'\r' | b'\n')
                {
                    return Err(format!(
                        "line {line}: unexpected character after closing quote"
                    ));
                }
            } else {
                while let Some(&c) = bytes.get(i) {
                    if c == sep as u8 || matches!(c, b'\r' | b'\n') {
                        break;
                    }
                    if c == b'"' {
                        return Err(format!("line {line}: quote inside unquoted field"));
                    }
                    op.checkpoint(i)?;
                    i += 1;
                }
            }
            let lexeme = &text[start..i];
            op.reserve(lexeme.len())?;
            let end = raw + encoding.byte_len(lexeme);
            let value = if quoted {
                lexeme[1..lexeme.len() - 1].replace("\"\"", "\"")
            } else {
                lexeme.to_owned()
            };
            record.cells.push(Cell {
                value,
                quoted,
                line: first_line,
                source_bytes: raw..end,
            });
            raw = end;
            if i == bytes.len() {
                break;
            }
            let more = bytes[i] == sep as u8;
            let len = if more { 1 } else { newline(bytes, i) };
            raw += encoding.byte_len(&text[i..i + len]);
            i += len;
            if !more {
                line += 1;
                break;
            }
        }
        width = width.max(record.cells.len());
        records.push(record);
    }
    Ok(Table {
        delimiter: sep,
        encoding,
        width,
        header: None,
        records,
    })
}

pub(super) fn looks_like_header(t: &Table) -> bool {
    let Some(top) = t.records.first() else {
        return false;
    };
    if top.cells.is_empty()
        || top.cells.iter().any(|c| {
            let s = c.value.trim();
            s.is_empty() || !s.chars().any(char::is_alphabetic) || s.contains(['\n', '\r'])
        })
    {
        return false;
    }
    // A type transition is stronger evidence than uniqueness of the first row.
    t.records.iter().skip(1).take(16).any(|r| {
        r.cells
            .iter()
            .take(top.cells.len())
            .any(|c| c.value.trim().parse::<f64>().is_ok())
    })
}
