//! Read-only Markdown preview: pulldown-cmark events flattened into block elements.
// ponytail: inline emphasis and links render as plain text; add spans if rune grows rich text.

use super::*;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, PartialEq)]
pub(super) enum Block {
    Heading(u8, String),
    Paragraph(String),
    Item { depth: usize, marker: String, text: String },
    Code(String),
    Quote(String),
    Rule,
}

pub(super) fn blocks(source: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut buffer = String::new();
    // One entry per open list: next number, or None for bullets.
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut marker: Option<String> = None;
    let mut quote = 0usize;
    let flush = |buffer: &mut String, out: &mut Vec<Block>, make: &dyn Fn(String) -> Block| {
        let content = buffer.trim().to_owned();
        buffer.clear();
        if !content.is_empty() {
            out.push(make(content));
        }
    };
    for event in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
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
            Event::TaskListMarker(done) => buffer.push_str(if done { "☑ " } else { "☐ " }),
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
            Event::End(TagEnd::Paragraph) => buffer.push(' '),
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::End(TagEnd::CodeBlock) => {
                let code = buffer.trim_end().to_owned();
                buffer.clear();
                out.push(Block::Code(code));
            }
            Event::Rule => out.push(Block::Rule),
            Event::Text(t) | Event::Code(t) => buffer.push_str(&t),
            Event::SoftBreak => buffer.push(' '),
            Event::HardBreak => buffer.push('\n'),
            _ => {}
        }
    }
    out
}

pub(super) fn view(source: &str) -> El {
    let mut body = col().w_full().gap(10.0).px(4.0).py(4.0);
    for block in blocks(source) {
        body = body.child(match block {
            Block::Heading(level, content) => {
                let size = [22.0, 18.0, 15.0, 13.0][usize::from(level - 1)];
                text(content)
                    .font(rune::TextStyle::new(size, 650.0).family(theme::BODY.family))
                    .wrap()
                    .pt(if level <= 2 { 6.0 } else { 2.0 })
            }
            Block::Paragraph(content) => text(content).wrap(),
            Block::Item { depth, marker, text: content } => row()
                .w_full()
                .gap(8.0)
                .pl(depth as f32 * 18.0)
                .child(caption(marker).color(color(dark::text::MUTED)).min_w(14.0))
                .child(text(content).wrap().grow(1.0).min_w(0.0)),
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
                .child(text(content).color(color(dark::text::MUTED)).wrap().grow(1.0).min_w(0.0)),
            Block::Rule => el().w_full().h(1.0).fill(color(dark::stroke::SUBTLE)),
        });
    }
    body
}

#[cfg(test)]
mod tests {
    use super::{blocks, Block};

    #[test]
    fn maps_headings_lists_code_and_quotes() {
        let parsed = blocks("# Title\n\nSome *text*.\n\n- one\n  1. nested\n- two\n\n```\nlet x = 1;\n```\n\n> quoted\n\n---\n");
        assert_eq!(
            parsed,
            vec![
                Block::Heading(1, "Title".into()),
                Block::Paragraph("Some text.".into()),
                Block::Item { depth: 0, marker: "•".into(), text: "one".into() },
                Block::Item { depth: 1, marker: "1.".into(), text: "nested".into() },
                Block::Item { depth: 0, marker: "•".into(), text: "two".into() },
                Block::Code("let x = 1;".into()),
                Block::Quote("quoted".into()),
                Block::Rule,
            ]
        );
    }
}
