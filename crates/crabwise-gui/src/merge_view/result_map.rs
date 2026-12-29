//! A narrow overview of source positions next to the editable result.
//! Only visible decisions need curves. Decoration never changes editor rows.
use super::*;
use crate::connected::{Ribbon, WIDTH};
use crabwise_core::merge::Origin;
use std::ops::Range;

const STRIP: f32 = 12.;

pub(super) fn width() -> f32 {
    if settings::result_connected() {
        STRIP + WIDTH
    } else {
        0.
    }
}

fn ink(m: &Review, i: usize) -> u32 {
    let choice = m.blocks()[i].choice();
    if choice == Choice::Automatic {
        match m.automatic_origin(i) {
            Some(Origin::Left) => return palette().left,
            Some(Origin::Right) => return palette().right,
            _ => {}
        }
    }
    layout::colors(choice).0
}

/// One marker and one curve per contiguous contribution. Combining nearby
/// sections can skip deleted text. Ordered picks reprise the same input
/// interval twice and share a single marker.
struct Piece {
    source: Range<usize>,
    output: Range<usize>,
    color: u32,
}

fn pieces(m: &Review, i: usize, mut emit: impl FnMut(Piece)) {
    let b = &m.blocks()[i];
    if b.choice() == Choice::Pick(Resolution::Combine) && !b.text().is_empty() {
        let mut run: Option<Piece> = None;
        for (section, part) in m.sections()[b.sections.clone()]
            .iter()
            .zip(b.source_parts())
        {
            let color = layout::colors(part.choice).0;
            if let Some(piece) = &mut run
                && piece.color == color
                && piece.output.is_empty() == part.rows.is_empty()
            {
                piece.output.end = part.rows.end;
                piece.source.end = section.rows.end;
            } else {
                if let Some(previous) = run.take() {
                    emit(previous);
                }
                run = Some(Piece {
                    source: section.rows.clone(),
                    output: part.rows,
                    color,
                });
            }
        }
        if let Some(piece) = run {
            emit(piece);
        }
    } else {
        emit(Piece {
            source: b.rows.clone(),
            output: b.output_start()..b.output_start() + b.output_rows(),
            color: ink(m, i),
        });
    }
}

/// Reuse the virtual Empty row. The struck preview is never indexed by the
/// editor, clipboard, syntax highlighter, search or save operation.
pub(super) fn removed(m: &Review, i: usize) -> Option<(usize, String)> {
    let b = &m.blocks()[i];
    if !b.text().is_empty() || b.choice() == Choice::Pending || b.sections.is_empty() {
        return None;
    }
    let sections = &m.sections()[b.sections.clone()];
    let base = sections.first()?.ranges.base.start..sections.last()?.ranges.base.end;
    if base.is_empty() {
        return None;
    }
    let doc = m.docs()[0];
    let example = base
        .clone()
        .take(8)
        .map(|r| doc.line_text(r))
        .find(|s| !s.trim().is_empty())
        .unwrap_or_default();
    let mut chars = example.chars();
    let mut preview = chars
        .by_ref()
        .take(240)
        .collect::<String>()
        .replace('\t', "    ");
    if chars.next().is_some() {
        preview.push('…');
    }
    if preview.is_empty() {
        preview = tr("merge-removed").to_owned();
    }
    Some((base.len(), preview))
}

pub(super) struct Overview {
    view: WeakEntity<MergeView>,
    count: usize,
    marks: Vec<(Range<usize>, u32)>,
}

impl Overview {
    pub fn new(v: &MergeView, m: &Review, cx: &Context<MergeView>) -> Self {
        Self {
            view: cx.weak_entity(),
            count: scroll::Map::new(v, m).source(m.input_rows()).max(1),
            marks: Vec::new(),
        }
    }

    pub fn add(&mut self, v: &MergeView, m: &Review, i: usize) {
        let map = scroll::Map::new(v, m);
        pieces(m, i, |p| {
            flow::add_mark(
                &mut self.marks,
                map.source(p.source.start)..map.source(p.source.end),
                p.color,
                self.count,
            );
        });
    }
}

struct Link {
    shape: Ribbon,
    source_row: usize,
    result_row: usize,
    top: f32,
    bottom: f32,
    color: u32,
    selected: bool,
}

impl MergeView {
    fn result_links(&self, m: &Review, top: f64, height: f32) -> Vec<Link> {
        let map = scroll::Map::new(self, m);
        let h = settings::row_height() as f64;
        let y = |row| ((self.output.first(row) as f64 - top) * h) as f32;
        let count = map.source(m.input_rows()).max(1);
        let blocks = m.blocks();
        let first = blocks.partition_point(|b| y(b.output_start() + b.output_rows()) < 0.);
        let mut links = Vec::new();
        for (i, b) in blocks.iter().enumerate().skip(first) {
            if y(b.output_start()) > height {
                break;
            }
            if b.output_rows() == 0
                || (b.choice() == Choice::Automatic && m.automatic_origin(i).is_none())
            {
                continue;
            }
            pieces(m, i, |p| {
                let top = y(p.output.start);
                let bottom = y(p.output.end);
                if bottom < 0. || top > height {
                    return;
                }
                let (start, length) = flow::mark_bounds(
                    map.source(p.source.start)..map.source(p.source.end),
                    count,
                    height,
                );
                let color = p.color;
                let shape = Ribbon::new(i, [start, top], [start + length, bottom], color, height)
                    .for_merge(true, [true; 2]);
                links.push(Link {
                    shape,
                    source_row: p.source.start,
                    result_row: p.output.start,
                    top,
                    bottom,
                    color,
                    selected: self.active == i,
                });
            });
        }
        links
    }

    pub(super) fn result_hit(&self, m: &Review, at: Point<Pixels>) -> Option<usize> {
        let bounds = self.result.0.borrow().base_handle.bounds();
        if !bounds.contains(&at) {
            return None;
        }
        let x = f32::from(at.x - bounds.left());
        if x < width() {
            let top = crate::connected::viewport(&self.result).0;
            let y = f32::from(at.y - bounds.top());
            if x < STRIP {
                return None;
            }
            return self
                .result_links(m, top, f32::from(bounds.size.height))
                .into_iter()
                .find(|l| l.shape.hit(x - STRIP, y))
                .map(|l| l.shape.group);
        }
        self.output
            .hit(&self.result, at, self.editor.rows())
            .map(|row| m.output_row(row.min(m.output_rows() - 1)).0)
    }
}

impl UniformListDecoration for Overview {
    fn compute(
        &self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        line_height: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let height = f32::from(bounds.size.height);
        let top = -f32::from(offset.y) as f64 / f32::from(line_height) as f64;
        self.view
            .update(cx, |v, cx| {
                let Some(m) = v.review.as_ref() else {
                    return div().into_any_element();
                };
                let links = Rc::new(v.result_links(m, top, height));
                let hit = links.clone();
                let origin = bounds.origin - offset;
                let marks = self.marks.clone();
                let count = self.count;
                let (source_top, visible) = crate::connected::viewport(&v.source);
                let unit = height / count as f32;
                let paint = canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let x = bounds.left() + px(STRIP);
                        let end = x + px(WIDTH);
                        let strip = |y, h| {
                            Bounds::new(
                                bounds.origin + point(px(1.), px(y)),
                                size(px(STRIP - 2.), px(h)),
                            )
                        };
                        w.paint_quad(fill(strip(0., height), rgb(palette().track)));
                        for (range, color) in marks {
                            let (y, h) = flow::mark_bounds(range, count, height);
                            w.paint_quad(fill(strip(y, h), rgb(color)));
                        }
                        let y = (source_top as f32 * unit).clamp(0., height);
                        w.paint_quad(fill(
                            strip(y, (visible as f32 * unit).max(4.).min(height - y)),
                            rgba(palette().scroll),
                        ));
                        let band = Bounds::new(
                            point(x, bounds.top()),
                            size(px(WIDTH), bounds.size.height),
                        );
                        w.with_content_mask(Some(ContentMask { bounds: band }), |w| {
                            for l in links.iter() {
                                l.shape.paint(band, l.selected, false, w);
                            }
                        });
                        let mut last = None;
                        for l in links.iter() {
                            for y in [l.top, l.bottom] {
                                if last == Some(y) {
                                    continue;
                                }
                                last = Some(y);
                                guide(
                                    bounds,
                                    end..bounds.right(),
                                    y,
                                    l.color,
                                    l.top == l.bottom,
                                    l.selected,
                                    w,
                                );
                            }
                        }
                    },
                )
                .absolute()
                .inset_0();
                let action = div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(width()))
                    .h_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            let pos = e.position - origin;
                            let (x, y) = (f32::from(pos.x) - STRIP, f32::from(pos.y));
                            if x < 0. && unit > 0. {
                                if let Some(m) = &v.review
                                    && m.input_rows() > 0
                                {
                                    let row = ((y / unit) as usize).min(count - 1);
                                    let result =
                                        scroll::Map::new(v, m).translate(0, row as f64 + 0.5);
                                    v.source.scroll_to_item_strict(row, ScrollStrategy::Center);
                                    v.result.scroll_to_item_strict(
                                        (result as usize)
                                            .min(v.output.count(v.editor.rows()).saturating_sub(1)),
                                        ScrollStrategy::Center,
                                    );
                                    v.linked.drive(false);
                                }
                            } else if let Some(l) = hit.iter().find(|l| l.shape.hit(x, y)) {
                                v.select(l.shape.group, true);
                                v.connected.navigate(
                                    &v.source,
                                    &v.sources,
                                    l.source_row,
                                    ScrollStrategy::Center,
                                );
                                v.result.scroll_to_item(
                                    v.output.first(l.result_row.min(v.editor.rows() - 1)),
                                    ScrollStrategy::Nearest,
                                );
                                v.focus.focus(w, cx);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    );
                div()
                    .relative()
                    .size_full()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(-offset.y)
                            .size_full()
                            .overflow_hidden()
                            .child(paint)
                            .child(action),
                    )
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Resolution, operation, palette, pieces, removed};
    use crate::merge_view::connected::tests::review;

    #[test]
    fn removed_preview_is_display_only_and_tracks_the_decision() {
        let base = "start\r\n\tdeleted();\r\n\r\nother();\r\nend\r\n";
        let left = "start\r\nend\r\n";
        let mut m = review(base, left, base);
        let i = m.blocks().iter().position(|b| b.text().is_empty()).unwrap();
        assert_eq!(removed(&m, i), Some((3, "    deleted();".to_owned())));
        assert_eq!(m.bytes(false, &operation()).unwrap(), left.as_bytes());
        m.choose_block(i, Choice::Pick(Resolution::Base)).unwrap();
        assert_eq!(removed(&m, i), None);
        assert_eq!(m.bytes(false, &operation()).unwrap(), base.as_bytes());
        m.undo();
        assert!(removed(&m, i).is_some());
        assert_eq!(m.bytes(false, &operation()).unwrap(), left.as_bytes());
    }

    #[test]
    fn combined_result_connects_deletions_context_and_insertions_separately() {
        let mut m = review(
            "A\nold\nold\nold\nM\nB\n",
            "A\nM\nB\n",
            "A\nold\nold\nold\nM\nnew\nB\n",
        );
        let i = m.block_for_conflict(1).unwrap();
        m.choose_block(i, Choice::Pick(Resolution::Combine))
            .unwrap();
        let mut spans = Vec::new();
        pieces(&m, i, |p| spans.push((p.source, p.output, p.color)));
        assert_eq!(
            spans,
            [
                (1..4, 1..1, palette().left),
                (4..5, 1..2, palette().base),
                (5..6, 2..3, palette().right),
            ]
        );
    }
}
