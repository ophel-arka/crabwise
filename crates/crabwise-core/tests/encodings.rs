use crabwise_core::{Document, Encoding, Encoding::*, TextError};

#[test]
fn round_trips_mixed_endings_without_final_newline() {
    for (enc, word) in [
        (Utf8, "🦀"),
        (Utf8Bom, "🦀"),
        (Utf16Le, "🦀"),
        (Utf16Be, "🦀"),
        (Utf16LeNoBom, "🦀"),
        (Utf16BeNoBom, "🦀"),
        (Windows1252, "sauté €"),
        (Latin1, "sauté \u{80}"),
        (Latin9, "sauté €"),
        (Windows1250, "Łódź"),
        (Windows1251, "Файл"),
        (Cp850, "ø"),
        (Cp437, "α"),
        (ShiftJis, "漢字"),
        (Gb18030, "文件🦀"),
    ] {
        let text = format!("{word}\r\na\r{word}\nz");
        let bytes = enc.encode(&text).unwrap();
        assert_eq!(enc.byte_len(&text) + enc.bom().len(), bytes.len());
        let doc = Document::decode_as(bytes.clone(), enc).unwrap();
        assert_eq!(doc.encoding(), enc);
        assert_eq!(doc.as_str(), text);
        assert_eq!(doc.line_count(), 4);
        assert_eq!(doc.to_bytes(), bytes);
        assert_eq!(enc.label().parse::<Encoding>().unwrap(), enc);
    }
}

#[test]
fn single_byte_tables_are_reversible_and_not_web_aliases() {
    for enc in [
        Windows1250,
        Windows1251,
        Windows1252,
        Latin1,
        Latin9,
        Cp850,
        Cp437,
    ] {
        let raw: Vec<_> = (1..=255).collect();
        let d = Document::decode_as(raw.clone(), enc).unwrap();
        assert_eq!(d.to_bytes(), raw, "{enc}");
    }
    for (enc, byte, ch) in [
        (Latin1, 0x80, '\u{80}'),
        (Windows1252, 0x80, '€'),
        (Latin9, 0xa4, '€'),
        (Latin1, 0xa4, '¤'),
        (Cp850, 0x9b, 'ø'),
        (Cp437, 0x9b, '¢'),
        (Windows1250, 0xa3, 'Ł'),
        (Windows1251, 0xdf, 'Я'),
    ] {
        assert_eq!(enc.encode(&ch.to_string()).unwrap(), [byte]);
        assert_eq!(
            Document::decode_as(vec![byte], enc).unwrap().as_str(),
            ch.to_string()
        );
    }
    assert!(Document::decode(vec![0x80]).is_err());
    assert!(Latin1.encode("€").is_err());
    assert!(Latin9.encode("¤").is_err());
    assert!(ShiftJis.encode("¥").is_err());
    assert!(
        Windows1252
            .encode("é🦀")
            .unwrap_err()
            .contains("U+1F980 at UTF-8 byte 2")
    );
}

#[test]
fn malformed_sequences_report_original_offsets_even_across_chunks() {
    for (enc, bytes) in [
        (ShiftJis, vec![0x82, 0xa0]),
        (Gb18030, vec![0x94, 0x39, 0xfc, 0x36]),
    ] {
        for offset in [1, 65533, 65534, 65535, 65536] {
            let mut raw = vec![b'a'; offset];
            raw.extend_from_slice(&bytes);
            let d = Document::decode_as(raw.clone(), enc).unwrap();
            assert_eq!(d.to_bytes(), raw);
            for len in 1..bytes.len() {
                assert_eq!(
                    Document::decode_as(raw[..offset + len].to_vec(), enc).unwrap_err(),
                    TextError::Invalid(enc, offset)
                );
            }
        }
    }
    assert!(matches!(
        Document::decode_as(vec![0x87, 0x90], ShiftJis),
        Err(TextError::NonReversible(ShiftJis, 0))
    ));
    assert_eq!(
        Document::decode(b"ab\xe2\x82".to_vec()).unwrap_err(),
        TextError::InvalidUtf8(2)
    );
    assert_eq!(
        Document::decode_as(vec![65, 0, 66], Utf16Le).unwrap_err(),
        TextError::InvalidUtf16(2)
    );
    assert_eq!(
        Document::decode(vec![255, 254, 0, 216]).unwrap_err(),
        TextError::InvalidUtf16(2)
    );
    assert!(Document::decode_as(vec![255, 254, 65, 0], Utf16Be).is_err());
    for enc in [Latin1, Cp850, Windows1252, ShiftJis, Gb18030] {
        assert_eq!(
            Document::decode_as(vec![65, 0], enc).unwrap_err(),
            TextError::Nul(1)
        );
    }
}

#[test]
fn unicode_override_preserves_actual_bom_and_auto_never_guesses_endianness() {
    for (with, without) in [
        (Utf8Bom, Utf8),
        (Utf16Le, Utf16LeNoBom),
        (Utf16Be, Utf16BeNoBom),
    ] {
        for enc in [with, without] {
            let bytes = enc.encode("ABC").unwrap();
            if enc == without && enc.is_utf16() {
                assert!(Document::decode(bytes.clone()).is_err());
            } else {
                assert_eq!(Document::decode(bytes.clone()).unwrap().encoding(), enc);
            }
            for hint in [with, without] {
                assert_eq!(
                    Document::decode_as(bytes.clone(), hint).unwrap().encoding(),
                    enc
                );
            }
        }
    }
}

#[test]
fn leading_content_cannot_be_silently_removed_as_a_signature() {
    for enc in [Utf8, Utf16LeNoBom, Utf16BeNoBom] {
        assert!(
            enc.encode("\u{feff}title")
                .unwrap_err()
                .contains("UTF-8 BOM")
        );
    }
    let raw = Utf8Bom.encode("\u{feff}title").unwrap();
    let doc = Document::decode(raw.clone()).unwrap();
    assert_eq!(doc.as_str(), "\u{feff}title");
    assert_eq!(doc.into_patch_view().to_bytes(), raw);
}
