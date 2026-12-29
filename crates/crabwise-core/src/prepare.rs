use crate::{
    Document, Encoding, Ending, Operation, Stage, Stop,
    grammar::{CompiledGrammar, Element, GrammarRegistry, Lexer, Profile},
};
use regex::Regex;
use serde::Serialize;
use std::{borrow::Cow, ops::Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Wp1,
    Wp2,
    Wp3,
    Wp4,
    Wp5,
}

impl Priority {
    fn base(self) -> u32 {
        match self {
            Self::Wp1 => 5,
            Self::Wp2 => 100,
            Self::Wp3 => 500,
            Self::Wp4 => 1000,
            Self::Wp5 => 5000,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Options {
    pub profile: Profile,
    pub keep_comments: bool,
    pub ignore_case: bool,
    pub ignore_leading_space: bool,
    pub ignore_inner_space: bool,
    pub ignore_trailing_space: bool,
    pub ignore_eol: bool,
    pub ignore_blank_lines: bool,
    pub ignore_unimportant_orphans: bool,
    pub weights: Vec<(Priority, String)>,
    pub substitutions: Vec<(String, String)>,
}

impl Options {
    pub fn set_ignore_whitespace(&mut self, enabled: bool) {
        self.ignore_leading_space = enabled;
        self.ignore_inner_space = enabled;
        self.ignore_trailing_space = enabled;
    }

    fn significant(&self, element: Element, grammar: &CompiledGrammar) -> bool {
        if element == Element::Comment && self.keep_comments {
            return true;
        }
        if grammar.ignored.contains(&element) {
            return false;
        }
        match element {
            Element::LeadingSpace | Element::Indent => !self.ignore_leading_space,
            Element::InnerSpace => !self.ignore_inner_space,
            Element::TrailingSpace => !self.ignore_trailing_space,
            Element::BlankSpace => {
                !(self.ignore_leading_space
                    || self.ignore_trailing_space
                    || self.ignore_blank_lines)
            }
            _ => true,
        }
    }
}

/// A compiled, immutable set of rules, shared by both inputs.
pub struct Rules {
    pub(crate) options: Options,
    grammar: CompiledGrammar,
    weights: Vec<Regex>,
    substitutions: Vec<Regex>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub element: Element,
    pub significant: bool,
}

#[derive(Debug, Serialize)]
pub struct Substitution {
    pub range: Range<usize>,
    pub rule: usize,
}

#[derive(Debug, Serialize)]
pub struct PreparedLine<'a> {
    pub text: &'a str,
    pub ending: Ending,
    pub source_bytes: Range<usize>,
    pub spans: Vec<Span>,
    pub substitutions: Vec<Substitution>,
    pub weight: u32,
    pub weight_rule: Option<usize>,
    pub significant: bool,
    /// The alignment key borrows the line unless normalization changes it.
    pub key: Cow<'a, str>,
    pub crc: u32,
    // Used only to classify changes. Replacements never create alignment anchors.
    #[serde(skip)]
    replaced: Option<String>,
}

impl PreparedLine<'_> {
    pub fn similarity_text(&self) -> String {
        if !self.significant {
            return self.text.to_owned();
        }
        self.spans
            .iter()
            .filter(|s| s.significant)
            .map(|s| &self.text[s.range.clone()])
            .collect()
    }
    pub fn canonical(&self) -> &str {
        if self.significant { &self.key } else { "" }
    }
    pub fn effective(&self) -> &str {
        self.replaced.as_deref().unwrap_or_else(|| self.canonical())
    }
}

#[derive(Debug, Serialize)]
pub struct Prepared<'a> {
    pub encoding: Encoding,
    pub bom: bool,
    pub lines: Vec<PreparedLine<'a>>,
}

impl Prepared<'_> {
    /// Move the tokens into an owned view without repeating the lexical scan.
    pub fn into_spans(self, op: &Operation) -> Result<Vec<Vec<Span>>, Stop> {
        op.check()?;
        op.reserve(self.lines.len().saturating_mul(size_of::<Vec<Span>>()))?;
        let mut spans = Vec::with_capacity(self.lines.len());
        for (i, line) in self.lines.into_iter().enumerate() {
            op.checkpoint(i)?;
            spans.push(line.spans);
        }
        Ok(spans)
    }
}

impl Rules {
    pub fn new(options: Options) -> Result<Self, String> {
        Self::with_registry(options, &GrammarRegistry::default())
    }

    pub fn with_registry(mut options: Options, registry: &GrammarRegistry) -> Result<Self, String> {
        let spec = registry.get(options.profile.name())?;
        let grammar = CompiledGrammar::new(spec)?;
        options.weights.extend_from_slice(&spec.weights);
        let mut weights = Vec::new();
        for (i, (_, pattern)) in options.weights.iter().enumerate() {
            weights.push(Regex::new(pattern).map_err(|e| format!("weight rule {}: {e}", i + 1))?);
        }
        let mut substitutions = Vec::new();
        for (i, (pattern, _)) in options.substitutions.iter().enumerate() {
            let re = Regex::new(pattern).map_err(|e| format!("substitution {}: {e}", i + 1))?;
            if re.is_match("") {
                return Err(format!("substitution {} can match empty text", i + 1));
            }
            substitutions.push(re);
        }
        Ok(Self {
            options,
            grammar,
            weights,
            substitutions,
        })
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    pub fn prepare<'a>(&self, doc: &'a Document) -> Prepared<'a> {
        self.prepare_in(doc, &Operation::default())
            .expect("unlimited preparation")
    }

    fn scan_line(
        &self,
        lexer: &mut Lexer<'_>,
        text: &str,
        op: &Operation,
    ) -> Result<Vec<Span>, Stop> {
        let mut spans = Vec::new();
        lexer.scan(text, op, |range, element| {
            op.checkpoint(spans.len())?;
            op.reserve(size_of::<Span>())?;
            spans.push(Span {
                range,
                element,
                significant: self.options.significant(element, &self.grammar),
            });
            Ok(())
        })?;
        Ok(spans)
    }

    /// Scan display lines without computing comparison keys, weights or substitutions.
    /// Each call starts a new document and carries lexical state across its lines.
    pub fn highlight_lines<'a>(
        &self,
        lines: impl IntoIterator<Item = &'a str>,
        op: &Operation,
    ) -> Result<Vec<Vec<Span>>, Stop> {
        let mut lexer = Lexer::new(&self.grammar);
        let mut result = Vec::new();
        for (i, text) in lines.into_iter().enumerate() {
            op.checkpoint(i)?;
            op.reserve(size_of::<Vec<Span>>())?;
            result.push(self.scan_line(&mut lexer, text, op)?);
        }
        Ok(result)
    }

    pub fn prepare_in<'a>(&self, doc: &'a Document, op: &Operation) -> Result<Prepared<'a>, Stop> {
        op.stage(Stage::Preparing)?;
        op.reserve(doc.line_count().saturating_mul(size_of::<PreparedLine>()))?;
        let encoding = doc.encoding();
        let mut pos = encoding.bom().len();
        let mut lexer = Lexer::new(&self.grammar);
        let mut lines = Vec::with_capacity(doc.line_count());
        for (i, raw) in doc.lines().enumerate() {
            op.checkpoint(i)?;
            let start = pos;
            pos += encoding.byte_len(raw);
            let ending = doc.ending(i);
            let text = &raw[..raw.len() - ending.as_str().len()];
            let spans = self.scan_line(&mut lexer, text, op)?;
            let (key, significant) = self.alignment_key(text, &spans, op)?;
            let weight_rule = self.weights.iter().position(|re| re.is_match(text));
            let base = weight_rule.map(|i| self.options.weights[i].0.base());
            let weight = if text.is_empty() {
                2
            } else if significant {
                2 * base.unwrap_or(10) + 50
            } else {
                base.unwrap_or(1) + 30
            };
            let substitutions = self.find_substitutions(text, &spans, op)?;
            if !substitutions.is_empty() {
                op.reserve(key.len())?;
            }
            let replaced =
                (!substitutions.is_empty()).then(|| self.replace(text, &spans, &substitutions));
            lines.push(PreparedLine {
                text,
                ending,
                source_bytes: start..pos,
                spans,
                weight,
                weight_rule,
                significant,
                crc: checked_crc(&key, op)?,
                key,
                substitutions,
                replaced,
            });
        }
        op.check()?;
        Ok(Prepared {
            encoding,
            bom: doc.has_bom(),
            lines,
        })
    }

    fn folded(&self, element: Element) -> bool {
        (self.options.ignore_case && element != Element::String)
            || self.grammar.folded.contains(&element)
    }

    fn alignment_key<'a>(
        &self,
        text: &'a str,
        spans: &[Span],
        op: &Operation,
    ) -> Result<(Cow<'a, str>, bool), Stop> {
        // The scanner covers each line in order. Entirely ignored lines
        // still use the raw text as an anchor, but have no canonical text.
        let mut significant = false;
        let mut unchanged = true;
        for (i, span) in spans.iter().enumerate() {
            op.checkpoint(i)?;
            significant |= span.significant;
            unchanged &= span.significant && !self.folded(span.element);
            if significant && !unchanged {
                op.reserve(text.len())?;
                let mut key = String::with_capacity(text.len());
                for (j, s) in spans.iter().enumerate() {
                    op.checkpoint(j)?;
                    self.append(&mut key, &text[s.range.clone()], s);
                }
                op.reserve(key.len().saturating_sub(text.len()))?;
                return Ok((Cow::Owned(key), true));
            }
        }
        Ok((Cow::Borrowed(text), significant))
    }

    fn append(&self, out: &mut String, text: &str, span: &Span) {
        if !span.significant {
            return;
        }
        if self.folded(span.element) {
            out.extend(text.chars().flat_map(char::to_uppercase));
        } else {
            out.push_str(text);
        }
    }

    fn find_substitutions(
        &self,
        text: &str,
        spans: &[Span],
        op: &Operation,
    ) -> Result<Vec<Substitution>, Stop> {
        // Earlier rules win. Reject a match touching an ignored region in its entirety.
        let mut found = Vec::<Substitution>::new();
        for (rule, re) in self.substitutions.iter().enumerate() {
            for (index, m) in re.find_iter(text).enumerate() {
                op.checkpoint(index)?;
                if m.is_empty() {
                    continue;
                }
                let first = spans.partition_point(|s| s.range.end <= m.start());
                if spans[first..]
                    .iter()
                    .take_while(|s| s.range.start < m.end())
                    .any(|s| !s.significant)
                {
                    continue;
                }
                let index = found.partition_point(|s| s.range.end <= m.start());
                if found.get(index).is_none_or(|s| s.range.start >= m.end()) {
                    op.reserve(
                        size_of::<Substitution>() + self.options.substitutions[rule].1.len(),
                    )?;
                    found.insert(
                        index,
                        Substitution {
                            range: m.range(),
                            rule,
                        },
                    );
                }
            }
        }
        Ok(found)
    }

    fn replace(&self, text: &str, spans: &[Span], matches: &[Substitution]) -> String {
        let mut result = String::new();
        let mut pending = matches.iter().peekable();
        let mut pos = 0;
        for span in spans {
            let end = span.range.end;
            while let Some(m) = pending.next_if(|m| m.range.start < end) {
                self.append(&mut result, &text[pos..m.range.start], span);
                self.append(&mut result, &self.options.substitutions[m.rule].1, span);
                pos = m.range.end;
            }
            if pos < end {
                self.append(&mut result, &text[pos..end], span);
                pos = end;
            }
        }
        result
    }
}

// Reflected CRC-32 internal state over UTF-16LE, without final inversion.
pub fn crc32(text: &str) -> u32 {
    update_crc(u32::MAX, text)
}

fn checked_crc(mut text: &str, op: &Operation) -> Result<u32, Stop> {
    let mut crc = u32::MAX;
    while text.len() > 65536 {
        op.check()?;
        let (part, rest) = text.split_at(text.floor_char_boundary(65536));
        crc = update_crc(crc, part);
        text = rest;
    }
    Ok(update_crc(crc, text))
}

fn update_crc(initial: u32, text: &str) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut x = i as u32;
            let mut bit = 0;
            while bit < 8 {
                x = (x >> 1) ^ if x & 1 != 0 { 0xedb88320 } else { 0 };
                bit += 1;
            }
            table[i] = x;
            i += 1;
        }
        table
    };
    text.encode_utf16()
        .flat_map(u16::to_le_bytes)
        .fold(initial, |crc, b| {
            (crc >> 8) ^ TABLE[(crc as u8 ^ b) as usize]
        })
}
