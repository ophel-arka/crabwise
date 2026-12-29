//! Offsets used by both the single-line fields and the merge editor.
use std::ops::Range;

// GPUI text input uses UTF-16 offsets, while editor and find ranges are UTF-8.
pub(super) fn byte_offset(s: &str, units: usize) -> usize {
    let mut total = 0;
    for (i, ch) in s.char_indices() {
        total += ch.len_utf16();
        if total > units {
            return i;
        }
    }
    s.len()
}

/// GPUI can send offsets inside a surrogate pair, beyond EOF or in reverse
/// order. A reversed range is an insertion at the first offset.
pub(super) fn byte_range(text: &str, units: Range<usize>) -> Range<usize> {
    let start = byte_offset(text, units.start);
    let end = if units.end <= units.start {
        start
    } else {
        byte_offset(text, units.end)
    };
    start..end
}

pub(super) fn unit_range(text: &str, bytes: Range<usize>) -> Range<usize> {
    let start = text[..bytes.start].encode_utf16().count();
    start..start + text[bytes].encode_utf16().count()
}

pub(super) fn replacement_range(
    text: &str,
    requested: Option<Range<usize>>,
    marked: Option<Range<usize>>,
    selection: Range<usize>,
) -> Range<usize> {
    requested
        .map(|r| byte_range(text, r))
        .or(marked)
        .unwrap_or(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_editors_use_utf8_boundaries_for_native_offsets() {
        let text = "é🦀中";
        assert_eq!(unit_range(text, 2..6), 1..3);
        assert_eq!(byte_range(text, 1..3), 2..6);
        assert_eq!(byte_range(text, 2..usize::MAX), 2..text.len());
        let backwards = Range { start: 3, end: 1 };
        assert_eq!(byte_range(text, backwards), 6..6);
        for (start, _) in text.char_indices() {
            let bytes = start..text.len();
            assert_eq!(byte_range(text, unit_range(text, bytes.clone())), bytes);
        }
    }

    #[test]
    fn explicit_ime_range_precedes_marked_text_then_selection() {
        let which = |requested, marked| replacement_range("🦀xy", requested, marked, 5..6);
        assert_eq!(which(Some(0..2), Some(4..5)), 0..4);
        assert_eq!(which(None, Some(4..5)), 4..5);
        assert_eq!(which(None, None), 5..6);
    }
}
