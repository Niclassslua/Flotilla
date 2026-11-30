//! M0 Spike B (docs/rust-core.md): a GPUI window hosting one terminal grid.
//!
//!   cargo run -p flotilla-gpui -- [program [args…]]     (default: $SHELL)
//!
//! Checks: rendering, keyboard + IME input, resize, scrollback, clipboard
//! (paste, OSC 52 copy) and terminal queries answered back to the PTY.
//! Not built: selection, mouse reporting, hyperlinks, accessibility.

use alacritty_terminal::event::{Event as TermEvent, EventListener, Notify, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{
    App, Application, Bounds, ClipboardItem, Context, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Font, FontWeight, Hsla, KeyDownEvent, Keystroke, Pixels,
    Point, Rgba, ScrollDelta, ScrollWheelEvent, SharedString, TextRun, UTF16Selection,
    UnderlineStyle, Window, WindowBounds, WindowOptions, canvas, div, fill, point, prelude::*, px,
    size,
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

const FONT_FAMILY: &str = "DejaVu Sans Mono";
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 18.0;
const DEFAULT_FG: u32 = 0xd4d4d4;
const DEFAULT_BG: u32 = 0x1e1e1e;

#[derive(Clone)]
struct Proxy(UnboundedSender<TermEvent>);

impl EventListener for Proxy {
    fn send_event(&self, event: TermEvent) {
        let _ = self.0.unbounded_send(event);
    }
}

struct TerminalView {
    term: Arc<FairMutex<Term<Proxy>>>,
    notifier: Notifier,
    focus: FocusHandle,
    font: Font,
    cell_width: Pixels,
    grid_size: (usize, usize), // (columns, lines)
    marked_text: Option<String>,
    cursor_bounds: Option<Bounds<Pixels>>,
    scroll_remainder: f32,
    exited: bool,
}

impl TerminalView {
    fn new(command: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let font = gpui::font(FONT_FAMILY);
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font);
        let cell_width = text_system
            .advance(font_id, px(FONT_SIZE), 'm')
            .map(|s| s.width)
            .unwrap_or(px(FONT_SIZE * 0.6));

        let (columns, lines) = (80, 24);
        let (tx, mut rx) = unbounded();
        let proxy = Proxy(tx);
        let term = Arc::new(FairMutex::new(Term::new(
            term::Config::default(),
            &TermSize::new(columns, lines),
            proxy.clone(),
        )));

        let shell = match command.split_first() {
            Some((program, args)) => Some(tty::Shell::new(program.clone(), args.to_vec())),
            None => None,
        };
        let options = tty::Options {
            shell,
            working_directory: None,
            drain_on_exit: false,
            env: HashMap::from([("TERM".into(), "xterm-256color".into()), ("COLORTERM".into(), "truecolor".into())]),
        };
        let pty = tty::new(&options, window_size(columns, lines, cell_width), 0).expect("open pty");
        let event_loop = EventLoop::new(term.clone(), proxy, pty, false, false).expect("pty event loop");
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();

        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this.update(cx, |view, cx| view.on_term_event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let focus = cx.focus_handle();
        window.focus(&focus);
        Self {
            term,
            notifier,
            focus,
            font,
            cell_width,
            grid_size: (columns, lines),
            marked_text: None,
            cursor_bounds: None,
            scroll_remainder: 0.0,
            exited: false,
        }
    }

    fn on_term_event(&mut self, event: TermEvent, cx: &mut Context<Self>) {
        match event {
            TermEvent::Wakeup | TermEvent::MouseCursorDirty | TermEvent::CursorBlinkingChange => cx.notify(),
            TermEvent::PtyWrite(text) => self.notifier.notify(text.into_bytes()),
            TermEvent::ClipboardStore(_, text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            TermEvent::ClipboardLoad(_, format) => {
                let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                self.notifier.notify(format(&text).into_bytes());
            }
            TermEvent::ColorRequest(index, format) => {
                let rgb = {
                    let term = self.term.lock();
                    term.colors()[index].unwrap_or_else(|| default_color(index))
                };
                self.notifier.notify(format(rgb).into_bytes());
            }
            TermEvent::TextAreaSizeRequest(format) => {
                let (columns, lines) = self.grid_size;
                self.notifier.notify(format(window_size(columns, lines, self.cell_width)).into_bytes());
            }
            TermEvent::ChildExit(_) | TermEvent::Exit => {
                self.exited = true;
                cx.notify();
            }
            TermEvent::Title(_) | TermEvent::ResetTitle | TermEvent::Bell => {}
        }
    }

    fn write(&mut self, bytes: impl Into<Vec<u8>>) {
        self.term.lock().scroll_display(Scroll::Bottom);
        self.notifier.notify(bytes.into());
    }

    fn resize_to(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let columns = ((bounds.size.width / self.cell_width).floor() as usize).max(2);
        let lines = ((bounds.size.height / px(LINE_HEIGHT)).floor() as usize).max(1);
        if (columns, lines) == self.grid_size {
            return;
        }
        self.grid_size = (columns, lines);
        self.term.lock().resize(TermSize::new(columns, lines));
        let _ = self.notifier.0.send(Msg::Resize(window_size(columns, lines, self.cell_width)));
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        if m.control && m.shift && keystroke.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
                let text = text.replace("\r\n", "\r").replace('\n', "\r");
                self.write(if bracketed { format!("\x1b[200~{text}\x1b[201~") } else { text });
            }
            cx.stop_propagation();
            return;
        }
        let app_cursor = self.term.lock().mode().contains(TermMode::APP_CURSOR);
        if let Some(bytes) = key_bytes(keystroke, app_cursor) {
            self.write(bytes);
            cx.stop_propagation();
        }
        // Anything else is plain text: it arrives through the input handler (IME aware).
    }

    fn scroll(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => delta.y / px(LINE_HEIGHT),
        } + self.scroll_remainder;
        let whole = lines.trunc() as i32;
        self.scroll_remainder = lines.fract();
        if whole == 0 {
            return;
        }
        let mut term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            // Full-screen apps (less, vim) scroll with arrow keys, as in most terminals.
            let key = if whole > 0 { "\x1b[A" } else { "\x1b[B" };
            drop(term);
            self.notifier.notify(key.repeat(whole.unsigned_abs() as usize).into_bytes());
        } else {
            term.scroll_display(Scroll::Delta(whole));
            cx.notify();
        }
    }
}

/// Bytes for keys that never reach the input handler as text: control keys,
/// navigation, and Ctrl/Alt chords. `None` means "plain text, let IME handle it".
fn key_bytes(keystroke: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let m = &keystroke.modifiers;
    let arrow = |c: char| if app_cursor { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
    let named = match keystroke.key.as_str() {
        "enter" => Some("\r".to_string()),
        "backspace" => Some(if m.alt { "\x1b\x7f" } else { "\x7f" }.to_string()),
        "tab" if m.shift => Some("\x1b[Z".into()),
        "tab" => Some("\t".into()),
        "escape" => Some("\x1b".into()),
        "up" => Some(arrow('A')),
        "down" => Some(arrow('B')),
        "right" => Some(arrow('C')),
        "left" => Some(arrow('D')),
        "home" => Some("\x1b[H".into()),
        "end" => Some("\x1b[F".into()),
        "pageup" => Some("\x1b[5~".into()),
        "pagedown" => Some("\x1b[6~".into()),
        "delete" => Some("\x1b[3~".into()),
        "insert" => Some("\x1b[2~".into()),
        _ => None,
    };
    if let Some(named) = named {
        return Some(named.into_bytes());
    }
    let key = keystroke.key.as_str();
    if m.control && !m.alt {
        return match key {
            "space" | "@" => Some(vec![0]),
            "[" => Some(vec![0x1b]),
            "\\" => Some(vec![0x1c]),
            "]" => Some(vec![0x1d]),
            _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
                Some(vec![key.as_bytes()[0].to_ascii_lowercase() & 0x1f])
            }
            _ => None,
        };
    }
    if m.alt && !m.control {
        let text = keystroke.key_char.clone().unwrap_or_else(|| key.to_string());
        return Some([b"\x1b".as_slice(), text.as_bytes()].concat());
    }
    None
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_text.as_ref().map(|text| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = None;
        self.write(text.as_bytes().to_vec());
        cx.notify();
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = (!text.is_empty()).then(|| text.to_string());
        cx.notify();
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        self.cursor_bounds // IME candidate window opens at the cursor.
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

/// One frame's worth of grid content, copied out under the terminal lock.
struct Frame {
    lines: Vec<(SharedString, Vec<TextRun>)>,
    backgrounds: Vec<(usize, usize, usize, Hsla)>, // (line, first column, cell count, color)
    cursor: Option<(usize, usize)>,
}

impl TerminalView {
    fn frame(&self) -> Frame {
        let term = self.term.lock();
        let content = term.renderable_content();
        let (columns, lines) = (term.columns(), term.screen_lines());
        let offset = content.display_offset as i32;
        let mut rows: Vec<Vec<(char, Hsla, Hsla, Flags)>> = vec![Vec::with_capacity(columns); lines];
        for indexed in content.display_iter {
            let row = (indexed.point.line.0 + offset) as usize;
            if row >= lines {
                continue;
            }
            let cell = indexed.cell;
            let (mut fg, mut bg) = (resolve(cell.fg, content.colors), resolve(cell.bg, content.colors));
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.flags.contains(Flags::DIM) {
                fg.a *= 0.66;
            }
            let c = if cell.flags.contains(Flags::HIDDEN) { ' ' } else { cell.c };
            rows[row].push((c, fg, bg, cell.flags));
        }

        let default_bg: Hsla = rgb(DEFAULT_BG);
        let mut frame = Frame { lines: Vec::with_capacity(lines), backgrounds: vec![], cursor: None };
        for (line, cells) in rows.iter().enumerate() {
            let mut text = String::with_capacity(columns);
            let mut runs: Vec<TextRun> = vec![];
            for (column, &(c, fg, bg, flags)) in cells.iter().enumerate() {
                // Wide-char spacers stay as spaces so later cells keep their column.
                let c = if c == '\0' { ' ' } else { c };
                let start = text.len();
                text.push(c);
                let len = text.len() - start;
                let weight = if flags.contains(Flags::BOLD) { FontWeight::BOLD } else { FontWeight::NORMAL };
                let underline = flags.intersects(Flags::ALL_UNDERLINES).then(|| UnderlineStyle { color: Some(fg), thickness: px(1.0), wavy: false });
                match runs.last_mut() {
                    Some(run) if run.color == fg && run.font.weight == weight && run.underline == underline => run.len += len,
                    _ => runs.push(TextRun {
                        len,
                        font: Font { weight, ..self.font.clone() },
                        color: fg,
                        background_color: None,
                        underline,
                        strikethrough: None,
                    }),
                }
                if bg != default_bg {
                    match frame.backgrounds.last_mut() {
                        Some((l, first, count, color)) if *l == line && *first + *count == column && *color == bg => *count += 1,
                        _ => frame.backgrounds.push((line, column, 1, bg)),
                    }
                }
            }
            frame.lines.push((text.into(), runs));
        }
        if content.cursor.shape != CursorShape::Hidden {
            let GridPoint { line: Line(l), column: Column(c) } = content.cursor.point;
            let row = l + offset;
            if row >= 0 && (row as usize) < lines {
                frame.cursor = Some((row as usize, c));
            }
        }
        frame
    }
}

impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame();
        let view: Entity<Self> = cx.entity();
        let (focus, font, cell_width) = (self.focus.clone(), self.font.clone(), self.cell_width);
        let marked = self.marked_text.clone();
        let exited = self.exited;
        div()
            .size_full()
            .bg(rgb(DEFAULT_BG))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll_wheel(cx.listener(Self::scroll))
            .child(
                canvas(
                    {
                        let view = view.clone();
                        move |bounds, _, cx| view.update(cx, |view, cx| view.resize_to(bounds, cx))
                    },
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
                        let line_height = px(LINE_HEIGHT);
                        let cell = |line: usize, column: usize| {
                            bounds.origin + point(cell_width * column as f32, line_height * line as f32)
                        };
                        for (line, column, count, color) in frame.backgrounds {
                            window.paint_quad(fill(Bounds::new(cell(line, column), size(cell_width * count as f32, line_height)), color));
                        }
                        for (line, (text, runs)) in frame.lines.into_iter().enumerate() {
                            if runs.is_empty() {
                                continue;
                            }
                            let shaped = window.text_system().shape_line(text, px(FONT_SIZE), &runs, Some(cell_width));
                            let _ = shaped.paint(cell(line, 0), line_height, window, cx);
                        }
                        if let Some((line, column)) = frame.cursor {
                            let cursor = Bounds::new(cell(line, column), size(cell_width, line_height));
                            view.update(cx, |view, _| view.cursor_bounds = Some(cursor));
                            if let Some(text) = marked {
                                // IME preedit, drawn underlined at the cursor.
                                let run = TextRun {
                                    len: text.len(),
                                    font: font.clone(),
                                    color: rgb(DEFAULT_FG),
                                    background_color: Some(rgb(0x264f78)),
                                    underline: Some(UnderlineStyle { color: Some(rgb(DEFAULT_FG)), thickness: px(1.0), wavy: false }),
                                    strikethrough: None,
                                };
                                let shaped = window.text_system().shape_line(text.into(), px(FONT_SIZE), &[run], None);
                                let _ = shaped.paint(cursor.origin, line_height, window, cx);
                            } else if !exited {
                                window.paint_quad(fill(cursor, Hsla { a: 0.5, ..rgb(DEFAULT_FG) }));
                            }
                        }
                    },
                )
                .size_full(),
            )
    }
}

fn window_size(columns: usize, lines: usize, cell_width: Pixels) -> WindowSize {
    WindowSize {
        num_lines: lines as u16,
        num_cols: columns as u16,
        cell_width: f32::from(cell_width) as u16,
        cell_height: LINE_HEIGHT as u16,
    }
}

fn rgb(hex: u32) -> Hsla {
    Rgba { r: ((hex >> 16) & 0xff) as f32 / 255.0, g: ((hex >> 8) & 0xff) as f32 / 255.0, b: (hex & 0xff) as f32 / 255.0, a: 1.0 }.into()
}

fn to_hsla(color: Rgb) -> Hsla {
    rgb(((color.r as u32) << 16) | ((color.g as u32) << 8) | color.b as u32)
}

fn resolve(color: Color, colors: &Colors) -> Hsla {
    let index = match color {
        Color::Spec(rgb) => return to_hsla(rgb),
        Color::Indexed(index) => index as usize,
        Color::Named(named) => named as usize,
    };
    to_hsla(colors[index].unwrap_or_else(|| default_color(index)))
}

/// xterm's default 256-color palette, plus foreground/background.
fn default_color(index: usize) -> Rgb {
    const ANSI: [u32; 16] = [
        0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5,
        0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ];
    let hex = |h: u32| Rgb { r: (h >> 16) as u8, g: (h >> 8) as u8, b: h as u8 };
    match index {
        0..=15 => hex(ANSI[index]),
        16..=231 => {
            let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            let i = index - 16;
            Rgb { r: level(i / 36), g: level(i / 6 % 6), b: level(i % 6) }
        }
        232..=255 => {
            let v = (8 + (index - 232) * 10) as u8;
            Rgb { r: v, g: v, b: v }
        }
        i if i == NamedColor::Background as usize => hex(DEFAULT_BG),
        _ => hex(DEFAULT_FG), // foreground, cursor, dim and bright variants
    }
}

fn main() {
    let command: Vec<String> = std::env::args().skip(1).collect();
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(900.), px(560.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |window, cx| cx.new(|cx| TerminalView::new(command, window, cx)),
        )
        .expect("open window");
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: &str, control: bool, alt: bool, shift: bool) -> Keystroke {
        let mut k = Keystroke::parse(key).unwrap();
        k.modifiers.control = control;
        k.modifiers.alt = alt;
        k.modifiers.shift = shift;
        k
    }

    #[test]
    fn key_encoding() {
        assert_eq!(key_bytes(&key("c", true, false, false), false), Some(vec![3]));
        assert_eq!(key_bytes(&key("up", false, false, false), false), Some(b"\x1b[A".to_vec()));
        assert_eq!(key_bytes(&key("up", false, false, false), true), Some(b"\x1bOA".to_vec()));
        assert_eq!(key_bytes(&key("tab", false, false, true), false), Some(b"\x1b[Z".to_vec()));
        assert_eq!(key_bytes(&key("enter", false, false, false), false), Some(b"\r".to_vec()));
        assert_eq!(key_bytes(&key("a", false, false, false), false), None, "plain text goes through IME");
    }

    #[test]
    fn palette() {
        assert_eq!(default_color(196), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(default_color(232), Rgb { r: 8, g: 8, b: 8 });
        assert_eq!(default_color(NamedColor::Background as usize), Rgb { r: 0x1e, g: 0x1e, b: 0x1e });
    }
}
