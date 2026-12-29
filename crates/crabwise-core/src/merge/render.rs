use super::{ConflictKind, Merge, Origin, Ranges, Resolution, Section};
use crate::{Document, Encoding, Ending, Operation, Stage};

#[derive(Clone, Copy, Debug)]
pub struct RenderOptions<'a> {
    pub markers: bool,
    pub left_label: &'a str,
    pub right_label: &'a str,
    /// Counts encoded bytes, including the BOM and generated delimiters.
    pub max_bytes: Option<usize>,
}

impl Default for RenderOptions<'_> {
    fn default() -> Self {
        Self {
            markers: false,
            left_label: "LEFT",
            right_label: "RIGHT",
            max_bytes: None,
        }
    }
}

/// Alternatives for a single review block. A conflict spans all of its sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fragment {
    Automatic,
    Pick(Resolution),
    RightThenLeft,
    Markers,
}

struct Output<'a> {
    op: &'a Operation,
    bytes: Vec<u8>,
    encoding: Encoding,
    separator: Ending,
    limit: usize,
    unterminated: bool,
    utf8_offset: usize,
}

impl<'a> Output<'a> {
    fn new(
        encoding: Encoding,
        separator: Ending,
        limit: Option<usize>,
        op: &'a Operation,
    ) -> Result<Self, String> {
        let limit = limit.unwrap_or(usize::MAX);
        if encoding.bom().len() > limit {
            return Err("merge output byte limit exceeded".into());
        }
        op.reserve(encoding.bom().len())?;
        Ok(Self {
            op,
            bytes: encoding.bom().to_vec(),
            encoding,
            separator,
            limit,
            unterminated: false,
            utf8_offset: 0,
        })
    }

    fn write(&mut self, mut text: &str) -> Result<(), String> {
        while !text.is_empty() {
            self.op.check()?;
            let (chunk, tail) = text.split_at(text.floor_char_boundary(65536));
            let n = self.encoding.byte_len(chunk);
            if n > self.limit - self.bytes.len() {
                return Err("merge output byte limit exceeded".into());
            }
            self.op.reserve(n)?;
            self.bytes
                .try_reserve(n)
                .map_err(|_| "cannot allocate merge output")?;
            self.encoding
                .append(&mut self.bytes, chunk, self.utf8_offset)?;
            self.utf8_offset += chunk.len();
            text = tail;
        }
        Ok(())
    }

    fn piece(&mut self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        if self.unterminated {
            self.write(self.separator.as_str())?;
        }
        self.write(text)?;
        self.unterminated = !text.ends_with(['\r', '\n']);
        Ok(())
    }

    fn selected(
        &mut self,
        docs: [&Document; 3],
        s: &Ranges,
        choice: Resolution,
    ) -> Result<(), String> {
        match choice {
            Resolution::Base => self.piece(docs[0].slice(s.base.clone())),
            Resolution::Left => self.piece(docs[1].slice(s.left.clone())),
            Resolution::Right => self.piece(docs[2].slice(s.right.clone())),
            Resolution::Both => {
                self.piece(docs[1].slice(s.left.clone()))?;
                self.piece(docs[2].slice(s.right.clone()))
            }
            Resolution::Combine => Err("combine requires individual merge sections".into()),
        }
    }

    fn automatic(&mut self, docs: [&Document; 3], item: &Section) -> Result<Resolution, String> {
        let choice = match item.origin {
            Origin::Base => Resolution::Base,
            Origin::Both | Origin::Left => Resolution::Left,
            Origin::Right => Resolution::Right,
            Origin::Conflict => return Err("missing conflict resolution".into()),
        };
        self.selected(docs, &item.ranges, choice)?;
        Ok(choice)
    }

    fn conflict(
        &mut self,
        docs: [&Document; 3],
        s: &Ranges,
        options: RenderOptions<'_>,
    ) -> Result<(), String> {
        let nl = self.separator.as_str();
        for label in [options.left_label, options.right_label] {
            if label.contains(['\r', '\n', '\0']) {
                return Err("invalid marker label".into());
            }
        }
        self.piece(&format!("<<<<<<< {}{nl}", options.left_label))?;
        self.selected(docs, s, Resolution::Left)?;
        self.piece(&format!("======={nl}"))?;
        self.selected(docs, s, Resolution::Right)?;
        self.piece(&format!(">>>>>>> {}{nl}", options.right_label))
    }
}

impl Merge<'_> {
    /// UTF-8 preview of one block without a BOM. Use the same selection and
    /// marker writers as full rendering, including separators at EOF.
    pub fn fragment(
        &self,
        section: usize,
        action: Fragment,
        options: RenderOptions<'_>,
        op: &Operation,
    ) -> Result<String, String> {
        self.fragment_with_sources(section, action, options, op, |_, _, _| {})
    }

    /// As `fragment`, reporting each source (left, base or right), its first
    /// alignment row and its exclusive UTF-8 end offset in the returned text.
    /// Empty sources do not advance the offset. Marker output has no source map.
    pub fn fragment_with_sources(
        &self,
        section: usize,
        action: Fragment,
        options: RenderOptions<'_>,
        op: &Operation,
        mut source: impl FnMut(Resolution, usize, usize),
    ) -> Result<String, String> {
        op.check()?;
        let item = self.sections.get(section).ok_or("unknown merge section")?;
        let docs = self.inputs();
        let mut out = Output::new(Encoding::Utf8, self.marker_ending, None, op)?;
        if let Some(id) = item.conflict {
            let conflict = &self.conflicts[id - 1];
            if section != conflict.sections.start {
                return Err("expected the first section of the conflict".into());
            }
            let ranges = &conflict.ranges;
            match action {
                Fragment::Pick(Resolution::Combine) if conflict.kind == ConflictKind::Nearby => {
                    for (n, item) in self.sections[conflict.sections.clone()].iter().enumerate() {
                        op.checkpoint(n)?;
                        let side = out.automatic(docs, item)?;
                        source(side, item.rows.start, out.bytes.len());
                    }
                }
                Fragment::Pick(Resolution::Both) | Fragment::RightThenLeft => {
                    let mut sides = [Resolution::Left, Resolution::Right];
                    if action == Fragment::RightThenLeft {
                        sides.reverse();
                    }
                    for side in sides {
                        out.selected(docs, ranges, side)?;
                        source(side, item.rows.start, out.bytes.len());
                    }
                }
                Fragment::Pick(choice) => {
                    out.selected(docs, ranges, choice)?;
                    source(choice, item.rows.start, out.bytes.len());
                }
                Fragment::Markers if options.markers => out.conflict(docs, ranges, options)?,
                _ => return Err("unresolved merge conflict".into()),
            }
        } else if action == Fragment::Automatic {
            let side = out.automatic(docs, item)?;
            source(side, item.rows.start, out.bytes.len());
        } else {
            return Err("expected an automatic section".into());
        }
        String::from_utf8(out.bytes).map_err(|e| e.to_string())
    }

    /// Encode reviewed text, inserting the same separator between unterminated
    /// pieces as merge rendering. Empty pieces have no effect on a boundary.
    pub fn encode_fragments<'s>(
        &self,
        parts: impl IntoIterator<Item = &'s str>,
        encoding: Encoding,
        op: &Operation,
    ) -> Result<Vec<u8>, String> {
        op.stage(Stage::Rendering)?;
        let mut out = Output::new(encoding, self.marker_ending, None, op)?;
        for (i, p) in parts.into_iter().enumerate() {
            op.checkpoint(i)?;
            out.piece(p)?;
        }
        op.check()?;
        out.encoding.validate_output(&out.bytes)?;
        Ok(out.bytes)
    }

    /// Produce the complete byte stream before exposing it to any file or pipe.
    pub fn render(&self, options: RenderOptions<'_>) -> Result<Vec<u8>, String> {
        self.render_in(options, &Operation::default())
    }

    pub fn render_in(&self, options: RenderOptions<'_>, op: &Operation) -> Result<Vec<u8>, String> {
        op.stage(Stage::Rendering)?;
        if self.unresolved > 0 && !options.markers {
            return Err(format!("{} unresolved merge conflict(s)", self.unresolved));
        }
        let mut out = Output::new(self.encoding, self.marker_ending, options.max_bytes, op)?;
        let mut i = 0;
        while i < self.sections.len() {
            op.checkpoint(i)?;
            let item = &self.sections[i];
            if let Some(id) = item.conflict {
                let conflict = &self.conflicts[id - 1];
                if conflict.resolution != Some(Resolution::Combine) {
                    if let Some(choice) = conflict.resolution {
                        out.selected(self.inputs(), &conflict.ranges, choice)?;
                    } else {
                        out.conflict(self.inputs(), &conflict.ranges, options)?;
                    }
                    i = conflict.sections.end;
                    continue;
                }
            }
            out.automatic(self.inputs(), item)?;
            i += 1;
        }
        op.check()?;
        out.encoding.validate_output(&out.bytes)?;
        Ok(out.bytes)
    }
}
