//! Translate the GUI presentation of shared-engine errors. Never rewrite the
//! original used for file recovery, encoding retries or the CLI contract.
use super::*;

pub fn diagnostic(text: &str) -> String {
    if let Some(full) = known(text) {
        return full;
    }
    // Inputs and grammar files are qualified by the engine. Keep the exact path.
    for (i, _) in text.match_indices(": ") {
        if let Some(detail) = known(&text[i + 2..]) {
            return msg!(error_detail, title = &text[..i], detail = detail);
        }
    }
    text.to_owned()
}

fn alignment_limit(text: &str) -> Option<u64> {
    text.strip_prefix("alignment work limit exceeded (")?
        .strip_suffix(')')?
        .parse()
        .ok()
}

fn known(text: &str) -> Option<String> {
    if let Some(limit) = alignment_limit(text) {
        return Some(msg!(error_alignment_limit, limit = limit.to_string()));
    }
    if let Some(s) = text.strip_prefix("invalid grammar JSON: ") {
        return Some(msg!(error_invalid_json, detail = s));
    }
    if let Some((codec, offset)) = text
        .strip_prefix("invalid ")
        .and_then(|v| v.rsplit_once(" at byte "))
    {
        return Some(msg!(error_invalid_encoding, codec = codec, offset = offset));
    }
    if let Some((codec, offset)) = text
        .strip_prefix("non-reversible ")
        .and_then(|v| v.rsplit_once(" sequence at byte "))
    {
        return Some(msg!(error_irreversible, codec = codec, offset = offset));
    }
    if let Some(offset) = text
        .strip_prefix("binary input (NUL at byte ")
        .and_then(|v| v.strip_suffix(')'))
    {
        return Some(msg!(error_binary_input, offset = offset));
    }
    if let Some(msg) = text.strip_suffix(". Choose UTF-8.") {
        if let Some(codec) = msg.strip_prefix("Cannot round-trip ") {
            return Some(msg!(error_roundtrip, codec = codec));
        }
        if let Some((point, rest)) = msg.split_once(" at UTF-8 byte ")
            && let Some((offset, codec)) = rest.split_once(" cannot be represented in ")
        {
            return Some(msg!(
                error_unrepresentable,
                point = point,
                offset = offset,
                codec = codec
            ));
        }
    }
    if let Some(codec) = text
        .strip_prefix("The first character looks like a BOM in ")
        .and_then(|s| s.strip_suffix(". Choose UTF-8 BOM."))
    {
        return Some(msg!(error_initial_bom, codec = codec));
    }
    if text == "One unresolved conflict" {
        return Some(msg!(merge_unresolved, count = 1));
    }
    if let Some(n) = text
        .strip_suffix(" unresolved conflicts")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(msg!(merge_unresolved, count = n));
    }
    if let Some((reason, name)) = text.split_once(" '")
        && let Some(value) = name.strip_suffix('\'')
    {
        return Some(match reason {
            "invalid or duplicate profile name" => msg!(error_invalid_profile, name = value),
            "unknown profile" => msg!(error_unknown_profile, name = value),
            "invalid extension" => msg!(error_invalid_extension, name = value),
            "ambiguous custom extension" => msg!(error_duplicate_extension, name = value),
            "expected the standalone original profile" => {
                msg!(error_grammar_original, name = value)
            }
            "missing, cyclic or out-of-order grammar dependency" => {
                msg!(error_grammar_parent, name = value)
            }
            _ => return None,
        });
    }
    if let Some(path) = text
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix("' already exists"))
    {
        return Some(msg!(error_file_exists, path = path));
    }
    let label = message(text);
    (label != text).then(|| label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostic_preserves_paths_offsets_and_unknown_system_errors() {
        select("it");
        let s = diagnostic(r"C:\a\日本語.txt: invalid UTF-8 at byte 212");
        let detail = msg!(error_invalid_encoding, codec = "UTF-8", offset = "212");
        assert_eq!(
            s,
            msg!(error_detail, title = r"C:\a\日本語.txt", detail = detail)
        );
        assert_eq!(diagnostic("sys: 32 (raw)"), "sys: 32 (raw)");
        assert_eq!(
            alignment_limit("alignment work limit exceeded (99)"),
            Some(99)
        );
        assert_eq!(
            alignment_limit("alignment work limit exceeded (99): file"),
            None
        );
        assert!(diagnostic("alignment work limit exceeded (99)").contains("99"));
        let detail = msg!(error_invalid_profile, name = "notes");
        assert_eq!(
            diagnostic("n.json: invalid or duplicate profile name 'notes'"),
            msg!(error_detail, title = "n.json", detail = detail)
        );
        assert_eq!(
            diagnostic(
                "U+2603 at UTF-8 byte 8 cannot be represented in Windows-1252. Choose UTF-8."
            ),
            msg!(
                error_unrepresentable,
                point = "U+2603",
                offset = "8",
                codec = "Windows-1252"
            )
        );
        select("en");
    }
}
