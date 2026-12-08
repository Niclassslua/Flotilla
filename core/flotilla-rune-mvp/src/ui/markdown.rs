//! Read-only Markdown preview: pulldown-cmark events flattened into block elements whose
//! text carries inline spans (bold, italic, code, links).
// ponytail: strikethrough renders plain (Rune spans have no strike field), and Rune does not yet
// apply span weight to the variable Inter face, so bold reads as regular until it does.

use super::*;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;

/// One run of inline text: content plus styled and linked byte ranges.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Inline {
    pub(super) text: String,
    pub(super) bold: Vec<Range<usize>>,
    pub(super) italic: Vec<Range<usize>>,
    pub(super) code: Vec<Range<usize>>,
    pub(super) links: Vec<(Range<usize>, String)>,
}

impl Inline {
    /// Trims surrounding whitespace, shifting every range with the text.
    fn trimmed(mut self) -> Self {
        let lead = self.text.len() - self.text.trim_start().len();
        let len = self.text.trim().len();
        self.text = self.text.trim().to_owned();
        let fix = |r: &Range<usize>| r.start.saturating_sub(lead).min(len)..r.end.saturating_sub(lead).min(len);
        for ranges in [&mut self.bold, &mut self.italic, &mut self.code] {
            *ranges = ranges.iter().map(fix).filter(|r| r.start < r.end).collect();
        }
        self.links = self.links.iter().map(|(r, href)| (fix(r), href.clone())).filter(|(r, _)| r.start < r.end).collect();
        self
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Block {
    Heading(u8, Inline),
    Paragraph(Inline),
    Item { depth: usize, marker: String, text: Inline },
    Code(String),
    Quote(Inline),
    Table { header: Vec<Inline>, rows: Vec<Vec<Inline>> },
    Rule,
}

pub(super) fn blocks(source: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut buffer = Inline::default();
    // Open inline styles: where each began in `buffer.text`.
    let (mut bold, mut italic, mut link): (Vec<usize>, Vec<usize>, Vec<(usize, String)>) = Default::default();
    // One entry per open list: next number, or None for bullets.
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut marker: Option<String> = None;
    let mut quote = 0usize;
    let mut code_block = false;
    let mut table: Option<(Vec<Inline>, Vec<Vec<Inline>>)> = None;
    let mut cells: Vec<Inline> = Vec::new();
    let flush = |buffer: &mut Inline, out: &mut Vec<Block>, make: &dyn Fn(Inline) -> Block| {
        let content = std::mem::take(buffer).trimmed();
        if !content.text.is_empty() {
            out.push(make(content));
        }
    };
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES;
    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(Tag::List(start)) => {
                if let Some(m) = marker.take() {
                    let depth = lists.len() - 1;
                    flush(&mut buffer, &mut out, &|text| Block::Item { depth, marker: m.clone(), text });
                }
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                marker = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}.", *n - 1)
                    }
                    _ => "•".into(),
                });
            }
            Event::End(TagEnd::Item) => {
                if let Some(m) = marker.take() {
                    let depth = lists.len().saturating_sub(1);
                    flush(&mut buffer, &mut out, &|text| Block::Item { depth, marker: m.clone(), text });
                }
            }
            Event::TaskListMarker(done) => buffer.text.push_str(if done { "☑ " } else { "☐ " }),
            Event::End(TagEnd::Heading(level)) => {
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                };
                flush(&mut buffer, &mut out, &|text| Block::Heading(level, text));
            }
            Event::End(TagEnd::Paragraph) if marker.is_none() => {
                if quote > 0 {
                    flush(&mut buffer, &mut out, &Block::Quote);
                } else {
                    flush(&mut buffer, &mut out, &Block::Paragraph);
                }
            }
            Event::End(TagEnd::Paragraph) => buffer.text.push(' '),
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::Start(Tag::CodeBlock(_)) => code_block = true,
            Event::End(TagEnd::CodeBlock) => {
                code_block = false;
                let code = std::mem::take(&mut buffer).text.trim_end().to_owned();
                out.push(Block::Code(code));
            }
            Event::Start(Tag::Strong) => bold.push(buffer.text.len()),
            Event::End(TagEnd::Strong) => {
                let start = bold.pop().unwrap_or(0);
                buffer.bold.push(start..buffer.text.len());
            }
            Event::Start(Tag::Emphasis) => italic.push(buffer.text.len()),
            Event::End(TagEnd::Emphasis) => {
                let start = italic.pop().unwrap_or(0);
                buffer.italic.push(start..buffer.text.len());
            }
            Event::Start(Tag::Link { dest_url, .. }) => link.push((buffer.text.len(), dest_url.into_string())),
            Event::End(TagEnd::Link) => {
                if let Some((start, href)) = link.pop() {
                    buffer.links.push((start..buffer.text.len(), href));
                }
            }
            Event::Start(Tag::Table(_)) => table = Some(Default::default()),
            Event::End(TagEnd::TableCell) => cells.push(std::mem::take(&mut buffer).trimmed()),
            Event::End(TagEnd::TableHead) => {
                if let Some((header, _)) = &mut table {
                    *header = std::mem::take(&mut cells);
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some((_, rows)) = &mut table {
                    rows.push(std::mem::take(&mut cells));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some((header, rows)) = table.take() {
                    out.push(Block::Table { header, rows });
                }
            }
            Event::Code(t) => {
                let start = buffer.text.len();
                buffer.text.push_str(&t);
                buffer.code.push(start..buffer.text.len());
            }
            Event::Rule => out.push(Block::Rule),
            Event::Text(t) => buffer.text.push_str(&t),
            Event::SoftBreak if !code_block => buffer.text.push(' '),
            Event::HardBreak => buffer.text.push('\n'),
            _ => {}
        }
    }
    out
}

/// Inline text as a Rune `rich` element; links open in the browser.
fn inline(content: Inline, size: f32, weight: f32, ink: u32) -> El {
    let mut spans = Vec::new();
    spans.extend(content.bold.iter().map(|r| rune::Span::new(r.start, r.end).weight(700.0)));
    spans.extend(content.italic.iter().map(|r| rune::Span::new(r.start, r.end).italic()));
    spans.extend(content.code.iter().map(|r| {
        rune::Span::new(r.start, r.end).mono().size(size * 0.9).bg(color(dark::surfaces::ELEVATED), 3.0)
    }));
    let accent = color(dark::accent::OCEAN);
    spans.extend(content.links.iter().map(|(r, _)| rune::Span::new(r.start, r.end).color(accent).underline(accent.alpha(0.5))));
    spans.sort_by_key(|span| (span.start, span.end));
    let mut el = rune::rich(content.text, spans)
        .font(rune::TextStyle::new(size, weight).family(theme::BODY.family))
        .color(color(ink));
    let web = content.links.iter().any(|(_, href)| href.starts_with("http"));
    for (range, href) in content.links {
        el = el.link(rune::Link::new(range, href));
    }
    if web {
        el = el.on_link(|_: &mut AppState, href, tx| {
            if href.starts_with("http://") || href.starts_with("https://") {
                let _ = tx.open_url(href);
            }
        });
    }
    el
}

pub(super) fn view(source: &str) -> El {
    let body_size = theme::BODY.size;
    let mut body = col().w_full().gap(10.0).px(4.0).py(4.0);
    for block in blocks(source) {
        body = body.child(match block {
            Block::Heading(level, content) => {
                let size = [22.0, 18.0, 15.0, 13.0][usize::from(level - 1)];
                inline(content, size, 650.0, dark::text::PRIMARY).pt(if level <= 2 { 6.0 } else { 2.0 })
            }
            Block::Paragraph(content) => inline(content, body_size, theme::BODY.weight, dark::text::PRIMARY),
            Block::Item { depth, marker, text: content } => row()
                .w_full()
                .gap(8.0)
                .pl(depth as f32 * 18.0)
                .child(caption(marker).color(color(dark::text::MUTED)).min_w(14.0))
                .child(inline(content, body_size, theme::BODY.weight, dark::text::PRIMARY).grow(1.0).min_w(0.0)),
            Block::Code(content) => col()
                .w_full()
                .px(10.0).py(10.0)
                .radius(radii::SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .child(caption(content).font(theme::MONO_CAPTION).wrap()),
            Block::Quote(content) => row()
                .w_full()
                .gap(10.0)
                .child(el().w(3.0).h_full().fill(color(dark::stroke::SUBTLE)))
                .child(inline(content, body_size, theme::BODY.weight, dark::text::MUTED).grow(1.0).min_w(0.0)),
            Block::Table { header, rows } => {
                let line = |cells: Vec<Inline>, head: bool| {
                    let mut line = row().w_full().border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE));
                    for cell in cells {
                        line = line.child(
                            col().w(0.0).grow(1.0).min_w(0.0).px(8.0).py(6.0)
                                .child(inline(cell, body_size - 1.0, if head { 600.0 } else { theme::BODY.weight }, dark::text::PRIMARY)),
                        );
                    }
                    line
                };
                let mut grid = col()
                    .w_full()
                    .radius(radii::SMALL)
                    .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
                    .clip_rounded(radii::SMALL)
                    .child(line(header, true).fill(color(dark::surfaces::ELEVATED)));
                for cells in rows {
                    grid = grid.child(line(cells, false));
                }
                grid
            }
            Block::Rule => el().w_full().h(1.0).fill(color(dark::stroke::SUBTLE)),
        });
    }
    body
}

#[cfg(test)]
mod tests {
    use super::{blocks, Block, Inline};

    fn plain(text: &str) -> Inline {
        Inline { text: text.into(), ..Inline::default() }
    }

    #[test]
    fn maps_headings_lists_code_and_quotes() {
        let parsed = blocks("# Title\n\nSome *text*.\n\n- one\n  1. nested\n- two\n\n```\nlet x = 1;\n```\n\n> quoted\n\n---\n");
        assert_eq!(
            parsed,
            vec![
                Block::Heading(1, plain("Title")),
                Block::Paragraph(Inline { text: "Some text.".into(), italic: vec![5..9], ..Inline::default() }),
                Block::Item { depth: 0, marker: "•".into(), text: plain("one") },
                Block::Item { depth: 1, marker: "1.".into(), text: plain("nested") },
                Block::Item { depth: 0, marker: "•".into(), text: plain("two") },
                Block::Code("let x = 1;".into()),
                Block::Quote(plain("quoted")),
                Block::Rule,
            ]
        );
    }

    #[test]
    fn keeps_inline_styles_links_and_tables() {
        let parsed = blocks("  **Bold** and `code` see [docs](https://x.dev).\n\n| A | B |\n|---|---|\n| 1 | *2* |\n");
        assert_eq!(
            parsed[0],
            Block::Paragraph(Inline {
                text: "Bold and code see docs.".into(),
                bold: vec![0..4],
                code: vec![9..13],
                links: vec![(18..22, "https://x.dev".into())],
                ..Inline::default()
            })
        );
        assert_eq!(
            parsed[1],
            Block::Table {
                header: vec![plain("A"), plain("B")],
                rows: vec![vec![plain("1"), Inline { text: "2".into(), italic: vec![0..1], ..Inline::default() }]],
            }
        );
    }
}
