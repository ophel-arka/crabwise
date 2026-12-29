use super::{Element, Grammar, GrammarRule, rust};
use crate::{Operation, Stop};
use regex::{CaptureLocations, Regex};
use std::{collections::HashSet, ops::Range};

struct End {
    pattern: Regex,
    multiline: bool,
    escape: Option<char>,
    doubled: bool,
    fence: Option<char>,
}

impl End {
    fn fence_width(&self, delimiter: &str) -> usize {
        self.fence.map_or(0, |ch| {
            delimiter.chars().rev().take_while(|c| *c == ch).count()
        })
    }

    fn close(&self, line: &str, from: usize, width: usize) -> Option<usize> {
        let mut pos = from;
        while let Some(m) = self.pattern.find_at(line, pos) {
            pos = m.end();
            if self.fence_width(m.as_str()) != width {
                continue;
            }
            if let Some(ch) = self.escape {
                let n = line[from..m.start()]
                    .chars()
                    .rev()
                    .take_while(|c| *c == ch)
                    .count();
                if n % 2 == 1 {
                    continue;
                }
            }
            if self.doubled && line[pos..].starts_with(m.as_str()) {
                pos += m.len();
                continue;
            }
            return Some(pos);
        }
        None
    }
}

struct Action {
    capture: usize,
    element: Element,
    end: Option<End>,
    dictionary: Option<Dictionary>,
}

struct Dictionary {
    terms: HashSet<String>,
    insensitive: bool,
}

impl Dictionary {
    fn contains(&self, word: &str) -> bool {
        if self.insensitive {
            self.terms.contains(&word.to_lowercase())
        } else {
            self.terms.contains(word)
        }
    }
}

pub(crate) struct CompiledGrammar {
    pattern: Option<Regex>,
    actions: Vec<Action>,
    columns: Vec<(Range<usize>, Element)>,
    pub ignored: Vec<Element>,
    pub folded: Vec<Element>,
    rust: bool,
    xml: bool,
}

fn validate(pattern: &str) -> Result<(), String> {
    let hir = regex_syntax::Parser::new()
        .parse(pattern)
        .map_err(|e| e.to_string())?;
    if hir.properties().minimum_len().unwrap_or(0) == 0 {
        return Err(format!("grammar regex must consume text: {pattern:?}"));
    }
    Ok(())
}

impl CompiledGrammar {
    pub fn new(grammar: &Grammar) -> Result<Self, String> {
        let mut alternatives = Vec::new();
        let mut actions = Vec::new();
        let mut columns = Vec::new();
        for rule in &grammar.rules {
            let mut dictionary = None;
            let (element, pattern, end) = match rule {
                GrammarRule::Columns {
                    element,
                    first,
                    last,
                } => {
                    if *first == 0 || last < first {
                        return Err("columns must be a nonempty one-based interval".into());
                    }
                    columns.push((*first - 1..*last, *element));
                    continue;
                }
                GrammarRule::Token { element, pattern } => (*element, pattern.clone(), None),
                GrammarRule::Words {
                    element,
                    pattern,
                    words,
                    insensitive,
                } => {
                    if words.is_empty() || words.iter().any(|s| s.is_empty()) {
                        return Err("empty keyword or word list".into());
                    }
                    dictionary = Some(Dictionary {
                        terms: words
                            .iter()
                            .map(|w| {
                                if *insensitive {
                                    w.to_lowercase()
                                } else {
                                    w.clone()
                                }
                            })
                            .collect(),
                        insensitive: *insensitive,
                    });
                    (*element, pattern.clone(), None)
                }
                GrammarRule::Region {
                    element,
                    start,
                    end,
                    multiline,
                    escape,
                    doubled,
                    fence,
                } => {
                    validate(end)?;
                    let pattern = Regex::new(end).map_err(|e| e.to_string())?;
                    (
                        *element,
                        start.clone(),
                        Some(End {
                            pattern,
                            multiline: *multiline,
                            escape: *escape,
                            doubled: *doubled,
                            fence: *fence,
                        }),
                    )
                }
            };
            validate(&pattern)?;
            // Each outer capture maps to one action. Inner captures are legal.
            let index = actions.len();
            alternatives.push(format!("(?P<cw{index}>{pattern})"));
            actions.push(Action {
                capture: 0,
                element,
                end,
                dictionary,
            });
        }
        columns.sort_by_key(|(r, _)| r.start);
        if columns.windows(2).any(|w| w[0].0.end > w[1].0.start) {
            return Err("overlapping column rules".into());
        }
        let pattern = if alternatives.is_empty() {
            None
        } else {
            alternatives.push(r"[ \t]+".into());
            let pattern = Regex::new(&alternatives.join("|")).map_err(|e| e.to_string())?;
            for (i, action) in actions.iter_mut().enumerate() {
                let name = format!("cw{i}");
                action.capture = pattern
                    .capture_names()
                    .position(|v| v == Some(&name))
                    .ok_or("lost grammar rule capture")?;
            }
            Some(pattern)
        };
        Ok(Self {
            pattern,
            actions,
            columns,
            ignored: grammar.ignored().to_vec(),
            folded: grammar.fold_case.clone().unwrap_or_default(),
            rust: grammar.name == "rust",
            xml: grammar.xml_markup.unwrap_or_default(),
        })
    }
}

#[derive(Clone, Copy, Default)]
enum XmlContext {
    #[default]
    Content,
    Tag,
    Quoted(u8),
    Cdata,
}

impl XmlContext {
    // Attribute names and apostrophes in ordinary prose must remain plain.
    // Keep tag context across lines, including a '>' inside a quoted value.
    fn classify(&mut self, text: &str, role: Element) -> Element {
        use Element::*;
        match (*self, role, text) {
            // Comment markers stay literal in double-quoted attributes.
            // In CDATA and malformed single-quoted values they start comments.
            (Self::Quoted(b'"'), Comment, _) => return String,
            (_, Comment, _) => return Comment,
            (Self::Quoted(quote), _, _) => {
                if text.as_bytes() == [quote] {
                    *self = Self::Tag;
                }
                return String;
            }
            (Self::Cdata, Directive, "]]>") => *self = Self::Content,
            (Self::Cdata, Keyword | Directive | Operator, _) => return Text,
            (_, Directive, "<![CDATA[") => *self = Self::Cdata,
            (_, Keyword | Directive, s) if s.starts_with('<') => *self = Self::Tag,
            (Self::Tag, Operator, ">" | "/>" | "?>") => *self = Self::Content,
            (Self::Tag, Operator, "'" | "\"") => {
                *self = Self::Quoted(text.as_bytes()[0]);
                return String;
            }
            (Self::Tag, Text, _) => return Attribute,
            (Self::Content, Operator, "'" | "\"" | "=") => return Text,
            _ => {}
        }
        role
    }
}

/// Lexical state belongs to one document. Reuse scratch space across lines.
pub(crate) struct Lexer<'a> {
    grammar: &'a CompiledGrammar,
    // Action index and opening fence width, carried across lines of this document.
    open: Option<(usize, usize)>,
    captures: Option<CaptureLocations>,
    rust: rust::Lexer,
    xml: XmlContext,
    columns: Vec<(Range<usize>, Element)>,
}

impl<'a> Lexer<'a> {
    pub fn new(grammar: &'a CompiledGrammar) -> Self {
        Self {
            grammar,
            open: None,
            captures: grammar.pattern.as_ref().map(Regex::capture_locations),
            rust: rust::Lexer::default(),
            xml: XmlContext::default(),
            columns: Vec::new(),
        }
    }

    pub fn scan(
        &mut self,
        line: &str,
        op: &Operation,
        mut emit: impl FnMut(Range<usize>, Element) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        if self.grammar.rust {
            // The stateful scanner owns literals and nested comments. Apply
            // the profile's token rules only to the intervening Rust code.
            let mut rust = std::mem::take(&mut self.rust);
            let result = rust.scan(line, op, |range, element| {
                if element != Element::Text {
                    return emit(range, element);
                }
                let offset = range.start;
                self.tokenize(&line[range], op, &mut |r, kind| {
                    emit(offset + r.start..offset + r.end, kind)
                })
            });
            self.rust = rust;
            return result;
        }
        if self.grammar.xml {
            let mut xml = self.xml;
            let result = self.scan_fields(line, op, |range, role| {
                let role = xml.classify(&line[range.clone()], role);
                emit(range, role)
            });
            self.xml = xml;
            return result;
        }
        self.scan_fields(line, op, emit)
    }

    fn scan_fields(
        &mut self,
        line: &str,
        op: &Operation,
        mut emit: impl FnMut(Range<usize>, Element) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        if self.grammar.columns.is_empty() {
            return self.tokenize(line, op, &mut emit);
        }
        // A region opened before the field (e.g. a COBOL comment) owns its
        // contents. Column boundaries use scalar positions, never byte offsets.
        let mut columns = std::mem::take(&mut self.columns);
        columns.clear();
        let mut positions = line.char_indices().map(|(i, _)| i).enumerate().peekable();
        let mut offset = |index| {
            while positions.peek().is_some_and(|(i, _)| *i < index) {
                positions.next();
            }
            positions.peek().map_or(line.len(), |(_, i)| *i)
        };
        for (r, element) in &self.grammar.columns {
            columns.push((offset(r.start)..offset(r.end), *element));
        }
        let mut current = 0;
        self.tokenize(line, op, &mut |r, e| {
            if matches!(e, Element::Comment | Element::String) {
                return emit(r, e);
            }
            let mut start = r.start;
            while let Some((col, role)) = columns.get(current) {
                if col.start >= r.end {
                    break;
                }
                if start < col.start {
                    emit(start..col.start, e)?;
                    start = col.start;
                }
                if start < col.end {
                    let end = r.end.min(col.end);
                    emit(start..end, *role)?;
                    start = end;
                }
                if start < col.end {
                    break;
                }
                current += 1;
            }
            if start < r.end {
                emit(start..r.end, e)?;
            }
            Ok(())
        })?;
        self.columns = columns;
        Ok(())
    }

    fn tokenize(
        &mut self,
        line: &str,
        op: &Operation,
        emit: &mut impl FnMut(Range<usize>, Element) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let Some(pattern) = &self.grammar.pattern else {
            return plain(line, op, emit);
        };
        let mut pos = 0;
        let loc = self.captures.as_mut().unwrap();
        while pos < line.len() {
            let (start, id) = if let Some((id, _)) = self.open {
                (pos, id)
            } else {
                let Some(m) = pattern.captures_read_at(loc, line, pos) else {
                    emit(pos..line.len(), Element::Text)?;
                    break;
                };
                if pos < m.start() {
                    emit(pos..m.start(), Element::Text)?;
                }
                pos = m.end();
                let Some(id) = self
                    .grammar
                    .actions
                    .iter()
                    .position(|a| loc.get(a.capture).is_some())
                else {
                    emit(m.range(), space(m.start(), pos, line.len()))?;
                    continue;
                };
                (m.start(), id)
            };
            let action = &self.grammar.actions[id];
            if let Some(end) = &action.end {
                let width = self
                    .open
                    .map_or_else(|| end.fence_width(&line[start..pos]), |(_, w)| w);
                if let Some(stop) = end.close(line, pos, width) {
                    self.open = None;
                    pos = stop;
                } else {
                    self.open = end.multiline.then_some((id, width));
                    pos = line.len();
                }
            }
            let element = if action
                .dictionary
                .as_ref()
                .is_some_and(|d| !d.contains(&line[start..pos]))
            {
                Element::Identifier
            } else {
                action.element
            };
            emit(start..pos, element)?;
        }
        Ok(())
    }
}

fn space(start: usize, end: usize, len: usize) -> Element {
    match (start == 0, end == len) {
        (true, true) => Element::BlankSpace,
        (true, false) => Element::LeadingSpace,
        (false, true) => Element::TrailingSpace,
        _ => Element::InnerSpace,
    }
}

fn plain(
    line: &str,
    op: &Operation,
    emit: &mut impl FnMut(Range<usize>, Element) -> Result<(), Stop>,
) -> Result<(), Stop> {
    let bytes = line.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        let start = pos;
        let blank = matches!(bytes[start], b' ' | b'\t');
        pos += 1;
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') == blank {
            op.checkpoint(pos)?;
            pos += 1;
        }
        emit(
            start..pos,
            if blank {
                space(start, pos, line.len())
            } else {
                Element::Text
            },
        )?;
    }
    Ok(())
}
