//! Interactive view of an existing tmux session. Dropping this client never kills the session.
use crate::theme::{self, color as rgb, colors::dark, layout, radii, terminal};
use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Point, Side},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{
        self,
        cell::{Cell, Flags},
        color::Colors,
        test::TermSize,
        viewport_to_point, Term, TermMode,
    },
    tty,
    vte::ansi::{Color as AnsiColor, CursorShape, NamedColor, Rgb},
};
use flotilla_core::runtime::tmux::{tmux_session_name, TmuxConfig};
use rune::{
    col, el, grid, Color, Drag, El, GridRow, ImePurpose, Key, KeyEvent, Mods, Phase, PointerButton,
    Span, TextStyle, Tx, WheelEvent,
};
use std::{
    collections::HashMap,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex, OnceLock,
    },
};

/// The bundled JetBrains Mono's advance (600 of 1000 units per em). Rune lays each row out as
/// text at that advance, so a cell of any other width drifts from the cursor, fills and wide
/// glyphs, which sit at `column × width`.
const CELL_WIDTH: f32 = terminal::font::SIZE * 0.6;
#[cfg(test)]
const CELL_HEIGHT: f32 = terminal::font::SIZE * terminal::font::LINE_HEIGHT;
const BG: u32 = dark::surfaces::TERMINAL;
const FG: u32 = dark::text::PRIMARY;
#[derive(Clone, Copy)]
struct Metrics {
    width: f32,
    height: f32,
    font: TextStyle,
}

impl Metrics {
    fn new(font_size: f32) -> Self {
        let font_size = font_size.clamp(9.0, 28.0);
        let height = font_size * terminal::font::LINE_HEIGHT;
        Self {
            width: CELL_WIDTH * font_size / terminal::font::SIZE,
            height,
            font: TextStyle::new(font_size, theme::typography::body::WEIGHT)
                .family(rune::Family::Named(terminal::font::FAMILY_LINUX))
                .lh(height),
        }
    }

    fn cell_at(self, x: f32, y: f32, cols: usize, rows: usize) -> (usize, usize, Side) {
        let col = ((x.max(0.0) / self.width).floor() as usize).min(cols.saturating_sub(1));
        let row = ((y.max(0.0) / self.height).floor() as usize).min(rows.saturating_sub(1));
        let rem = x.max(0.0) % self.width;
        let side = if rem < self.width * 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        (col, row, side)
    }
}

#[derive(Clone)]
struct Proxy {
    events: SyncSender<Event>,
    sender: Arc<OnceLock<EventLoopSender>>,
    size: Arc<Mutex<WindowSize>>,
    dirty: Arc<AtomicBool>,
    overflow: Arc<AtomicBool>,
}
impl EventListener for Proxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => {
                self.dirty.store(true, Ordering::Release);
            }
            Event::PtyWrite(text) => {
                if let Some(sender) = self.sender.get() {
                    let _ = sender.send(Msg::Input(text.into_bytes().into()));
                }
            }
            Event::TextAreaSizeRequest(format) => {
                if let Some(sender) = self.sender.get() {
                    let size = *self.size.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = sender.send(Msg::Input(format(size).into_bytes().into()));
                }
            }
            Event::ColorRequest(index, format) => {
                if let Some(sender) = self.sender.get() {
                    let _ =
                        sender.send(Msg::Input(format(default_color(index)).into_bytes().into()));
                }
            }
            Event::ClipboardStore(..)
            | Event::ClipboardLoad(..)
            | Event::ChildExit(..)
            | Event::Exit => {
                if self.events.try_send(event).is_err() {
                    self.overflow.store(true, Ordering::Release);
                }
                self.dirty.store(true, Ordering::Release);
            }
            _ => {}
        }
    }
}

struct Shared {
    metrics: Metrics,
    term: Arc<FairMutex<Term<Proxy>>>,
    sender: EventLoopSender,
    size: Arc<Mutex<WindowSize>>,
    dirty: Arc<AtomicBool>,
    last_mouse_cell: Mutex<Option<(usize, usize)>>,
}
impl Shared {
    fn write(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.term.lock().scroll_display(Scroll::Bottom);
        let _ = self.sender.send(Msg::Input(bytes.into()));
    }
    fn paste(&self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let text = raw.replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.write(if bracketed {
            format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
        } else {
            text.into_bytes()
        });
    }
    fn focus_changed(&self, focused: bool) {
        if self.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec());
        }
    }
    fn resize(&self, width: f32, height: f32) -> bool {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return false;
        }
        let cols = ((width / self.metrics.width).floor() as u16).clamp(2, 1000);
        let rows = ((height / self.metrics.height).floor() as u16).clamp(1, 500);
        let size = {
            let mut size = self.size.lock().unwrap_or_else(|e| e.into_inner());
            if size.num_cols == cols && size.num_lines == rows {
                return false;
            }
            size.num_cols = cols;
            size.num_lines = rows;
            *size
        };
        self.term
            .lock()
            .resize(TermSize::new(cols as usize, rows as usize));
        let _ = self.sender.send(Msg::Resize(size));
        self.dirty.store(true, Ordering::Release);
        true
    }
}

/// One tmux *client*. The agent and server outlive this value.
pub struct Terminal {
    shared: Arc<Shared>,
    events: Receiver<Event>,
    overflow: Arc<AtomicBool>,
    error: Option<String>,
    disconnected: bool,
    preedit: String,
    allow_clipboard_read: bool,
}
impl Terminal {
    /// Starts a PTY client that attaches only to the existing session; it does not create one.
    pub fn attach(
        session_id: &str,
        config: &TmuxConfig,
        tmux_executable: &str,
    ) -> Result<Self, String> {
        Self::attach_with_font(session_id, config, tmux_executable, terminal::font::SIZE)
    }

    pub fn attach_with_font(
        session_id: &str,
        config: &TmuxConfig,
        tmux_executable: &str,
        font_size: f32,
    ) -> Result<Self, String> {
        let metrics = Metrics::new(font_size);
        if session_id.is_empty() || tmux_executable.is_empty() || config.socket_name.is_empty() {
            return Err("Missing terminal session, tmux executable, or socket".into());
        }
        let size = WindowSize {
            num_lines: 24,
            num_cols: 80,
            cell_width: metrics.width as u16,
            cell_height: metrics.height as u16,
        };
        let size = Arc::new(Mutex::new(size));
        let (tx, events) = mpsc::sync_channel(256);
        let sender_slot = Arc::new(OnceLock::new());
        let dirty = Arc::new(AtomicBool::new(true));
        let overflow = Arc::new(AtomicBool::new(false));
        let proxy = Proxy {
            events: tx,
            sender: sender_slot.clone(),
            size: size.clone(),
            dirty: dirty.clone(),
            overflow: overflow.clone(),
        };
        let term = Arc::new(FairMutex::new(Term::new(
            term::Config::default(),
            &TermSize::new(80, 24),
            proxy.clone(),
        )));
        let mut env = HashMap::from([
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
        ]);
        if let Some(tmp) = &config.tmux_tmp_dir {
            env.insert("TMUX_TMPDIR".into(), tmp.clone());
        }
        // A GUI launched from another tmux session must not be treated as a nested client.
        let args = vec![
            "-u".into(),
            "TMUX".into(),
            "-u".into(),
            "TMUX_PANE".into(),
            tmux_executable.into(),
            // Without a UTF-8 locale in the launch environment, tmux draws non-ASCII as `_`.
            "-u".into(),
            "-L".into(),
            config.socket_name.clone(),
            "attach-session".into(),
            "-t".into(),
            format!("={}", tmux_session_name(session_id.into())),
        ];
        let options = tty::Options {
            shell: Some(tty::Shell::new("/usr/bin/env".into(), args)),
            working_directory: None,
            drain_on_exit: true,
            env,
            ..Default::default()
        };
        let pty = tty::new(&options, *size.lock().unwrap_or_else(|e| e.into_inner()), 0)
            .map_err(|e| format!("Could not open terminal: {e}"))?;
        let event_loop = EventLoop::new(term.clone(), proxy, pty, true, false)
            .map_err(|e| format!("Could not start terminal reader: {e}"))?;
        let sender = event_loop.channel();
        let _ = sender_slot.set(sender.clone());
        event_loop.spawn();
        Ok(Self {
            shared: Arc::new(Shared {
                metrics,
                term,
                sender,
                size,
                dirty,
                last_mouse_cell: Mutex::new(None),
            }),
            events,
            overflow,
            error: None,
            disconnected: false,
            preedit: String::new(),
            allow_clipboard_read: std::env::var("FLOTILLA_RUNE_ALLOW_OSC52_READ").as_deref()
                == Ok("1"),
        })
    }

    /// Drain terminal requests on Rune's UI thread. Call at roughly 30 Hz while attached.
    pub fn poll<S: 'static>(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.shared.dirty.swap(false, Ordering::AcqRel);
        if self.overflow.swap(false, Ordering::AcqRel) {
            self.error = Some(
                "Terminal event queue overflowed; clipboard or exit events may have been lost"
                    .into(),
            );
            changed = true;
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::ClipboardStore(_, text) => tx.copy(text),
                Event::ClipboardLoad(_, format) => {
                    let is_terminal_focused = tx.focused().is_some_and(|k| {
                        k == "session-terminal" || k.starts_with("grid-terminal-")
                    });
                    if self.allow_clipboard_read && is_terminal_focused {
                        let shared = self.shared.clone();
                        tx.read_clipboard(move |_: &mut S, content, _| {
                            shared.write(format(content.text()).into_bytes());
                        });
                    } else {
                        self.shared.write(format("").into_bytes());
                    }
                }
                Event::ChildExit(status) => {
                    self.disconnected = true;
                    if !status.success() {
                        self.error = Some(format!("Terminal client exited: {status}"));
                    }
                    changed = true;
                }
                Event::Exit => {
                    self.disconnected = true;
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn disconnected(&self) -> bool {
        self.disconnected
    }
    pub fn paste(&self, text: &str) {
        self.shared.paste(text);
    }
    pub fn resize(&self, width: f32, height: f32) -> bool {
        self.shared.resize(width, height)
    }
    pub fn set_preedit(&mut self, text: &str) {
        self.preedit = text.to_owned();
    }

    pub fn commit_ime(&mut self, text: &str) {
        self.preedit.clear();
        if !text.is_empty() {
            self.shared.write(text.as_bytes().to_vec());
        }
    }

    /// Draw a focusable terminal. The application owns the returned element's placement.
    /// `multiline_newline` is what Shift+Enter sends: the agent's own newline sequence.
    pub fn element<S: 'static>(&self, multiline_newline: &[u8]) -> El {
        self.element_with_key::<S>("session-terminal", multiline_newline)
    }

    /// Draw a focusable terminal with an explicit widget key (for multi-pane layouts).
    pub fn element_with_key<S: 'static>(&self, key: impl Into<String>, multiline_newline: &[u8]) -> El {
        let multiline_newline = multiline_newline.to_vec();
        let (cols, rows, cursor) = self.frame();
        let key_shared = self.shared.clone();
        let layout_shared = self.shared.clone();
        let focus_shared = self.shared.clone();
        let drag_shared = self.shared.clone();
        let move_shared = self.shared.clone();
        let wheel_shared = self.shared.clone();
        let press_shared = self.shared.clone();
        let metrics = self.shared.metrics;
        let mut view = grid(cols, metrics.width, metrics.height, rows)
            .key(key)
            .label("Terminal output")
            .focusable(true)
            .focus_border(rgb(dark::accent::OCEAN))
            .ime_cursor()
            .ime_purpose(ImePurpose::Terminal)
            .w_full()
            .h_full()
            .fill(rgb(BG))
            .on_layout_any(move |[_, _, width, height], tx| {
                if !layout_shared.resize(width, height) {
                    tx.live_only();
                }
            })
            .on_focus_change_any(move |focused, _| {
                focus_shared.focus_changed(focused);
            })
            .on_drag_any(move |drag: &mut Drag, tx| {
                handle_drag(&drag_shared, drag, tx);
            })
            .on_pointer_move_any(move |ev, tx| {
                handle_pointer_move(&move_shared, ev.x, ev.y, ev.pressing, tx.mods());
            })
            .on_wheel_any(move |ev: WheelEvent, _| handle_wheel(&wheel_shared, ev))
            .on_any_press(move |_s: &mut S, button, ev, tx| {
                if matches!(button, PointerButton::Middle | PointerButton::Secondary) {
                    let mode = *press_shared.term.lock().mode();
                    if mouse_reporting_active(mode) && !tx.mods().shift {
                        let (cols, rows) = term_dims(&press_shared);
                        let (col, row, _) = press_shared.metrics.cell_at(ev.x, ev.y, cols, rows);
                        let code = if button == PointerButton::Middle {
                            1
                        } else {
                            2
                        };
                        press_shared.write(encode_mouse(mode, code, col, row, true, tx.mods()));
                        press_shared.write(encode_mouse(mode, code, col, row, false, tx.mods()));
                    } else if button == PointerButton::Middle {
                        let shared = press_shared.clone();
                        tx.read_clipboard(move |_: &mut S, content, _| {
                            shared.paste(content.text());
                        });
                    }
                }
            })
            .on_key_any(move |event, tx| {
                // These are the app's documented global shortcuts.
                if event.is_command('n')
                    || event.is_command('w')
                    || event.is_command('/')
                    || event.is_command('f')
                    || (event.is_command('k') && event.mods.shift)
                    || (cfg!(target_os = "macos") && event.is_command('k') && !event.mods.shift)
                {
                    return false;
                }
                let copy_shortcut = (event.is_command('c') && event.mods.shift)
                    || (cfg!(target_os = "macos") && event.is_command('c'));
                if copy_shortcut {
                    let selected = key_shared.term.lock().selection_to_string();
                    if let Some(text) = selected.filter(|s| !s.is_empty()) {
                        tx.copy(text);
                        return true;
                    }
                    if cfg!(target_os = "macos") {
                        return true;
                    }
                }
                let paste_shortcut = (event.is_command('v') && event.mods.shift)
                    || (matches!(event.key, Key::Insert) && event.mods.shift)
                    || (cfg!(target_os = "macos") && event.is_command('v'));
                if paste_shortcut {
                    let shared = key_shared.clone();
                    tx.read_clipboard(move |_: &mut S, content, _| {
                        shared.paste(content.text());
                    });
                    return true;
                }
                if event.mods.shift
                    && matches!(
                        event.key,
                        Key::PageUp | Key::PageDown | Key::Home | Key::End
                    )
                {
                    let scroll = match event.key {
                        Key::PageUp => Scroll::PageUp,
                        Key::PageDown => Scroll::PageDown,
                        Key::Home => Scroll::Top,
                        Key::End => Scroll::Bottom,
                        _ => unreachable!(),
                    };
                    key_shared.term.lock().scroll_display(scroll);
                    key_shared.dirty.store(true, Ordering::Release);
                    return true;
                }
                // Like the Mac host view: Shift+Return inserts the agent's newline instead of submitting.
                if matches!(event.key, Key::Enter) && event.mods.shift && !event.mods.alt && !event.mods.ctrl {
                    key_shared.write(multiline_newline.clone());
                    return true;
                }
                let app_cursor = key_shared.term.lock().mode().contains(TermMode::APP_CURSOR);
                if let Some(bytes) = key_bytes(event, app_cursor) {
                    key_shared.write(bytes);
                    true
                } else {
                    false
                }
            });
        let mut surface = col().w_full().h_full().clip_rounded(0.0);
        if let Some((column, row)) = cursor {
            view = view.grid_caret(column, row);
            if !self.preedit.is_empty() {
                surface = surface.child(view).child(
                    rune::text(&self.preedit)
                        .font(metrics.font)
                        .color(rgb(dark::accent::CYAN))
                        .fill(rgb(BG))
                        .max_w(f32::from(cols.saturating_sub(column)) * metrics.width)
                        .truncate()
                        .absolute(
                            f32::from(column) * metrics.width,
                            f32::from(row) * metrics.height,
                        ),
                );
            } else {
                surface = surface.child(view);
            }
        } else {
            surface = surface.child(view);
        }

        let term = self.shared.term.lock();
        let history = term.history_size();
        if history > 0 {
            let visible = term.screen_lines() as f32 * self.shared.metrics.height;
            let fraction = term.screen_lines() as f32 / term.total_lines() as f32;
            let thumb = (visible * fraction).max(layout::terminal::SCROLLBAR_WIDTH);
            let top =
                (visible - thumb) * (1.0 - term.grid().display_offset() as f32 / history as f32);
            let shared = self.shared.clone();
            surface = surface.child(
                el().key("terminal-scrollbar")
                    .w(layout::terminal::SCROLLBAR_WIDTH)
                    .h(visible)
                    .pin(None, Some(0.0), Some(0.0), None)
                    .child(
                        el().w(theme::spacing::X_SMALL)
                            .h(thumb)
                            .radius(radii::SMALL)
                            .fill(rgb(dark::stroke::MEDIUM))
                            .pin(None, Some(top), Some(0.0), None),
                    )
                    .on_drag_any(move |drag, _| {
                        let travel = (visible - thumb).max(1.0);
                        let mut term = shared.term.lock();
                        if drag.phase == Phase::Down {
                            drag.data = if (top..=top + thumb).contains(&drag.y) {
                                drag.y - top
                            } else {
                                thumb / 2.0
                            };
                        }
                        if matches!(drag.phase, Phase::Down | Phase::Move) {
                            let target = ((1.0 - (drag.y - drag.data) / travel).clamp(0.0, 1.0)
                                * history as f32)
                                .round() as i32;
                            let offset = term.grid().display_offset() as i32;
                            term.scroll_display(Scroll::Delta(target - offset));
                            shared.dirty.store(true, Ordering::Release);
                        }
                    }),
            );
        }
        surface
    }

    fn frame(&self) -> (u16, Vec<Rc<GridRow>>, Option<(u16, u16)>) {
        let term = self.shared.term.lock();
        let content = term.renderable_content();
        let columns = term.columns();
        let lines = term.screen_lines();
        let offset = content.display_offset as i32;
        let selection = content.selection;
        let mut cells = vec![vec![Cell::default(); columns]; lines];
        let mut selected = vec![vec![false; columns]; lines];
        for indexed in content.display_iter {
            let row = indexed.point.line.0 + offset;
            if row >= 0 && (row as usize) < lines && indexed.point.column.0 < columns {
                let r = row as usize;
                let c = indexed.point.column.0;
                if selection.is_some_and(|sel| sel.contains(indexed.point)) {
                    selected[r][c] = true;
                }
                cells[r][c] = indexed.cell.clone();
            }
        }
        let cursor = (content.cursor.shape != CursorShape::Hidden)
            .then(|| {
                (
                    content.cursor.point.column.0 as u16,
                    content.cursor.point.line.0 + offset,
                )
            })
            .filter(|(_, row)| *row >= 0 && (*row as usize) < lines)
            .map(|(col, row)| (col, row as u16));
        let style = self.shared.metrics.font;
        let mut rows = Vec::with_capacity(lines);
        for (row_index, row) in cells.iter().enumerate() {
            let mut line = String::new();
            let mut spans = Vec::new();
            let mut pinned = Vec::new();
            let mut fills = Vec::new();
            let mut wraps = false;
            for (col, cell) in row.iter().enumerate() {
                let mut fg = resolve(cell.fg, content.colors);
                let mut bg = resolve(cell.bg, content.colors);
                // A steady block cursor, as the Mac's: the cell drawn in inverse.
                let at_cursor = cursor == Some((col as u16, row_index as u16));
                if cell.flags.contains(Flags::INVERSE) != at_cursor {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags.contains(Flags::DIM) {
                    fg.r *= 0.66;
                    fg.g *= 0.66;
                    fg.b *= 0.66;
                }
                if bg != rgb(BG) {
                    fills.push((col as u16, bg));
                }
                if selected[row_index][col] {
                    fills.push((col as u16, rgb(dark::accent::CYAN).alpha(0.30)));
                }
                let wide = cell.flags.contains(Flags::WIDE_CHAR);
                let spacer = cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
                let hidden = cell.flags.contains(Flags::HIDDEN);
                let mut value = if hidden || spacer || cell.c == '\0' {
                    " ".into()
                } else {
                    cell.c.to_string()
                };
                if let Some(combining) = cell.zerowidth() {
                    value.extend(combining);
                }
                let pinned_cell = !spacer && (wide || value.chars().count() > 1);
                let start = line.len();
                if pinned_cell {
                    line.push(' ');
                    pinned.push((col as u16, if wide { 2 } else { 1 }, value, fg, cell.flags));
                } else {
                    line.push_str(&value);
                }
                let mut span = Span::new(start, line.len()).color(fg);
                if cell.flags.contains(Flags::BOLD) {
                    span = span.bold();
                }
                if cell.flags.contains(Flags::ITALIC) {
                    span = span.italic();
                }
                if cell.flags.intersects(Flags::ALL_UNDERLINES) || cell.hyperlink().is_some() {
                    span = span.underline(fg);
                }
                spans.push(span);
                wraps |= cell.flags.contains(Flags::WRAPLINE);
            }
            let mut grid_row = GridRow::new(line, spans, style).wraps(wraps);
            for (col, bg) in fills {
                grid_row = grid_row.fill(col, col + 1, bg);
            }
            for (col, width, value, fg, flags) in pinned {
                let mut cell_style = style;
                if flags.contains(Flags::BOLD) {
                    cell_style.weight = 600.0;
                }
                if flags.contains(Flags::ITALIC) {
                    cell_style.italic = true;
                }
                grid_row = grid_row.cell(col, width, value, cell_style, fg);
            }
            rows.push(Rc::new(grid_row));
        }
        (columns as u16, rows, cursor)
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.shared.sender.send(Msg::Shutdown);
    }
}

fn term_dims(shared: &Shared) -> (usize, usize) {
    let term = shared.term.lock();
    (term.columns().max(1), term.screen_lines().max(1))
}

fn mouse_reporting_active(mode: TermMode) -> bool {
    mode.intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
}

fn encode_mouse(
    mode: TermMode,
    button: u8,
    col: usize,
    row: usize,
    pressed: bool,
    mods: Mods,
) -> Vec<u8> {
    let mut cb = button;
    if mods.shift {
        cb |= 4;
    }
    if mods.alt {
        cb |= 8;
    }
    if mods.ctrl {
        cb |= 16;
    }
    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if pressed { 'M' } else { 'm' };
        format!("\x1b[<{cb};{};{}{suffix}", col + 1, row + 1).into_bytes()
    } else {
        let code = if pressed { cb } else { 3 };
        let b = code.saturating_add(32);
        let cx = col.saturating_add(33);
        let cy = row.saturating_add(33);
        if mode.contains(TermMode::UTF8_MOUSE) {
            let mut out = vec![0x1b, b'[', b'M', b];
            let mut buf = [0u8; 4];
            if let Some(ch) = char::from_u32(cx as u32) {
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
            if let Some(ch) = char::from_u32(cy as u32) {
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
            out
        } else if cx <= 255 && cy <= 255 {
            vec![0x1b, b'[', b'M', b, cx as u8, cy as u8]
        } else {
            Vec::new()
        }
    }
}

fn handle_drag(shared: &Shared, drag: &mut Drag, tx: &mut Tx) {
    let (cols, rows) = term_dims(shared);
    let (col, row, side) = shared.metrics.cell_at(drag.x, drag.y, cols, rows);
    let mode = *shared.term.lock().mode();
    if drag.phase == Phase::Down {
        drag.data = if mouse_reporting_active(mode) && !tx.mods().shift {
            1.0
        } else {
            0.0
        };
    }
    if drag.data == 1.0 {
        match drag.phase {
            Phase::Down => {
                tx.focus("session-terminal", false);
                *shared
                    .last_mouse_cell
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some((col, row));
                shared.write(encode_mouse(mode, 0, col, row, true, tx.mods()));
            }
            Phase::Move if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => {
                let mut last = shared
                    .last_mouse_cell
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if *last != Some((col, row)) {
                    *last = Some((col, row));
                    shared.write(encode_mouse(mode, 32, col, row, true, tx.mods()));
                }
            }
            Phase::Up => {
                *shared
                    .last_mouse_cell
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                shared.write(encode_mouse(mode, 0, col, row, false, tx.mods()));
            }
            _ => {}
        }
        return;
    }

    let mut term = shared.term.lock();
    let point = viewport_to_point(term.grid().display_offset(), Point::new(row, Column(col)));
    match drag.phase {
        Phase::Down => {
            tx.focus("session-terminal", false);
            let ty = match drag.clicks {
                2 => SelectionType::Semantic,
                3 => SelectionType::Lines,
                _ => SelectionType::Simple,
            };
            term.selection = Some(Selection::new(ty, point, side));
            shared.dirty.store(true, Ordering::Release);
        }
        Phase::Move => {
            if let Some(sel) = term.selection.as_mut() {
                sel.update(point, side);
                shared.dirty.store(true, Ordering::Release);
            }
        }
        Phase::Up => {
            if drag.cancelled() {
                term.selection = None;
                shared.dirty.store(true, Ordering::Release);
            } else if drag.dx.abs() < 4.0 && drag.dy.abs() < 4.0 && drag.clicks <= 1 {
                let uri = term.grid()[point].hyperlink().map(|h| h.uri().to_owned());
                term.selection = None;
                shared.dirty.store(true, Ordering::Release);
                drop(term);
                if let Some(uri) =
                    uri.filter(|uri| uri.starts_with("https://") || uri.starts_with("http://"))
                {
                    let _ = tx.open_url(&uri);
                }
            }
        }
    }
}

fn handle_pointer_move(shared: &Shared, x: f32, y: f32, pressing: bool, mods: Mods) {
    if pressing || mods.shift {
        return;
    }
    let mode = *shared.term.lock().mode();
    if !mode.contains(TermMode::MOUSE_MOTION) {
        return;
    }
    let (cols, rows) = term_dims(shared);
    let (col, row, _) = shared.metrics.cell_at(x, y, cols, rows);
    let mut last = shared
        .last_mouse_cell
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if *last != Some((col, row)) {
        *last = Some((col, row));
        shared.write(encode_mouse(mode, 35, col, row, true, mods));
    }
}

fn handle_wheel(shared: &Shared, ev: WheelEvent) -> bool {
    if ev.dy.abs() < f32::EPSILON {
        return false;
    }
    let lines = ((ev.dy.abs() / shared.metrics.height).round() as i32).clamp(1, 10);
    let (cols, rows) = term_dims(shared);
    let (col, row, _) = shared.metrics.cell_at(ev.x, ev.y, cols, rows);
    let mode = *shared.term.lock().mode();
    if mouse_reporting_active(mode) && !ev.mods.shift {
        let button = if ev.dy > 0.0 { 64 } else { 65 };
        for _ in 0..lines {
            shared.write(encode_mouse(mode, button, col, row, true, ev.mods));
        }
        return true;
    }
    if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
        let suffix = if ev.dy > 0.0 { 'A' } else { 'B' };
        let seq = if mode.contains(TermMode::APP_CURSOR) {
            format!("\x1bO{suffix}")
        } else {
            format!("\x1b[{suffix}")
        };
        shared.write(seq.repeat(lines as usize).into_bytes());
        return true;
    }
    let delta = if ev.dy > 0.0 { lines } else { -lines };
    shared.term.lock().scroll_display(Scroll::Delta(delta));
    shared.dirty.store(true, Ordering::Release);
    true
}

fn csi_modifier(mods: Mods) -> Option<u8> {
    let code =
        1 + u8::from(mods.shift) + if mods.alt { 2 } else { 0 } + if mods.ctrl { 4 } else { 0 };
    (code > 1).then_some(code)
}

fn key_bytes(event: &KeyEvent, app_cursor: bool) -> Option<Vec<u8>> {
    let mods = event.mods;
    let cursor_key = |suffix: char| {
        if let Some(m) = csi_modifier(mods) {
            format!("\x1b[1;{m}{suffix}")
        } else if app_cursor {
            format!("\x1bO{suffix}")
        } else {
            format!("\x1b[{suffix}")
        }
    };
    let tilde_key = |code: u8| {
        if let Some(m) = csi_modifier(mods) {
            format!("\x1b[{code};{m}~")
        } else {
            format!("\x1b[{code}~")
        }
    };
    let key = match &event.key {
        Key::Enter if mods.alt => "\x1b\r".into(),
        Key::Enter => "\r".into(),
        Key::Backspace if mods.alt => "\x1b\x7f".into(),
        Key::Backspace => "\x7f".into(),
        Key::Tab if mods.shift => "\x1b[Z".into(),
        Key::Tab if mods.alt => "\x1b\t".into(),
        Key::Tab => "\t".into(),
        Key::Escape if mods.alt => "\x1b\x1b".into(),
        Key::Escape => "\x1b".into(),
        Key::Up => cursor_key('A'),
        Key::Down => cursor_key('B'),
        Key::Right => cursor_key('C'),
        Key::Left => cursor_key('D'),
        Key::Home => cursor_key('H'),
        Key::End => cursor_key('F'),
        Key::Insert => tilde_key(2),
        Key::Delete => tilde_key(3),
        Key::PageUp => tilde_key(5),
        Key::PageDown => tilde_key(6),
        Key::Function(n) => match n {
            1..=4 => {
                let suffix = (b'P' + (*n - 1)) as char;
                if let Some(m) = csi_modifier(mods) {
                    format!("\x1b[1;{m}{suffix}")
                } else {
                    format!("\x1bO{suffix}")
                }
            }
            5 => tilde_key(15),
            6 => tilde_key(17),
            7 => tilde_key(18),
            8 => tilde_key(19),
            9 => tilde_key(20),
            10 => tilde_key(21),
            11 => tilde_key(23),
            12 => tilde_key(24),
            13 => tilde_key(25),
            14 => tilde_key(26),
            15 => tilde_key(28),
            16 => tilde_key(29),
            17 => tilde_key(31),
            18 => tilde_key(32),
            19 => tilde_key(33),
            20 => tilde_key(34),
            21 => tilde_key(42),
            22 => tilde_key(43),
            23 => tilde_key(44),
            24 => tilde_key(45),
            _ => return None,
        },
        Key::Command(c) if mods.ctrl && !mods.alt => return control_byte(*c).map(|b| vec![b]),
        Key::Text(s) if mods.ctrl && !mods.alt => {
            return s.chars().next().and_then(control_byte).map(|b| vec![b])
        }
        Key::Text(s) if mods.alt && !mods.ctrl => format!("\x1b{s}"),
        Key::Text(s) if !mods.cmd => s.clone(),
        _ => return None,
    };
    Some(key.into_bytes())
}
fn control_byte(c: char) -> Option<u8> {
    match c {
        '@' | ' ' => Some(0),
        '[' => Some(27),
        '\\' => Some(28),
        ']' => Some(29),
        '^' => Some(30),
        '_' => Some(31),
        c if c.is_ascii_alphabetic() => Some(c.to_ascii_lowercase() as u8 & 0x1f),
        _ => None,
    }
}
fn resolve(color: AnsiColor, colors: &Colors) -> Color {
    let value = match color {
        AnsiColor::Spec(rgb) => rgb,
        AnsiColor::Indexed(i) => colors[i as usize].unwrap_or_else(|| default_color(i as usize)),
        AnsiColor::Named(name) => {
            colors[name as usize].unwrap_or_else(|| default_color(name as usize))
        }
    };
    rgb(((value.r as u32) << 16) | ((value.g as u32) << 8) | value.b as u32)
}
fn default_color(index: usize) -> Rgb {
    use terminal::palette::*;
    const ANSI: [u32; 16] = [
        BLACK,
        RED,
        GREEN,
        YELLOW,
        BLUE,
        MAGENTA,
        CYAN,
        WHITE,
        BRIGHT_BLACK,
        BRIGHT_RED,
        BRIGHT_GREEN,
        BRIGHT_YELLOW,
        BRIGHT_BLUE,
        BRIGHT_MAGENTA,
        BRIGHT_CYAN,
        BRIGHT_WHITE,
    ];
    let hex = |n: u32| Rgb {
        r: (n >> 16) as u8,
        g: (n >> 8) as u8,
        b: n as u8,
    };
    match index {
        0..=15 => hex(ANSI[index]),
        16..=231 => {
            let i = index - 16;
            let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            Rgb {
                r: level(i / 36),
                g: level(i / 6 % 6),
                b: level(i % 6),
            }
        }
        232..=255 => {
            let v = (8 + (index - 232) * 10) as u8;
            Rgb { r: v, g: v, b: v }
        }
        i if i == NamedColor::Background as usize => hex(BG),
        _ => hex(FG),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flotilla_core::runtime::tmux::TmuxServerLifetime;
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    struct Fixture {
        dir: PathBuf,
        config: TmuxConfig,
        id: String,
    }
    impl Fixture {
        fn command(&self, args: &[&str]) -> std::process::Output {
            Command::new("tmux")
                .env("TMUX_TMPDIR", &self.dir)
                .args(["-L", &self.config.socket_name])
                .args(args)
                .output()
                .unwrap()
        }
        fn screen(terminal: &Terminal) -> String {
            let term = terminal.shared.term.lock();
            term.renderable_content()
                .display_iter
                .filter(|item| {
                    !item
                        .cell
                        .flags
                        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                })
                .map(|item| item.cell.c)
                .collect()
        }
        fn wait_for(terminal: &Terminal, needle: &str) {
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                if Self::screen(terminal).contains(needle) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!(
                "terminal did not show {needle:?}: {:?}",
                Self::screen(terminal)
            );
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.command(&["kill-server"]);
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
    #[test]
    fn attaches_to_existing_agent_handles_input_resize_and_reattaches() {
        use std::os::unix::fs::PermissionsExt;
        if Command::new("tmux").arg("-V").output().is_err() {
            eprintln!("tmux is unavailable");
            return;
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        // Keep the isolated Unix socket path below macOS's sockaddr_un limit.
        let dir = PathBuf::from(format!("/tmp/rune-term-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let id = "terminal-integration-test".to_string();
        let fixture = Fixture {
            config: TmuxConfig {
                socket_name: "terminal".into(),
                support_dir: dir.to_string_lossy().into_owned(),
                lifetime: TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: Some(dir.to_string_lossy().into_owned()),
            },
            dir,
            id,
        };
        let script = fixture.dir.join("agent.sh");
        fs::write(&script, "#!/bin/sh\nprintf '\\033[31mREADY\\033[0m 日本語\\n'\nwhile IFS= read -r line; do\n case \"$line\" in size) printf 'SIZE:'; stty size;; *) printf 'ECHO:%s\\n' \"$line\";; esac\ndone\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let name = tmux_session_name(fixture.id.clone());
        let output = fixture.command(&[
            "new-session",
            "-d",
            "-s",
            &name,
            "--",
            "/bin/sh",
            script.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(fixture
            .command(&["set-option", "-g", "status", "off"])
            .status
            .success());
        let terminal = Terminal::attach(&fixture.id, &fixture.config, "tmux").unwrap();
        Fixture::wait_for(&terminal, "READY");
        Fixture::wait_for(&terminal, "日本語");
        terminal.shared.write(b"hello-agent\r".to_vec());
        Fixture::wait_for(&terminal, "ECHO:hello-agent");
        assert!(terminal
            .shared
            .resize(CELL_WIDTH * 70.5, CELL_HEIGHT * 17.0));
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let output = fixture.command(&[
                "display-message",
                "-p",
                "-t",
                &name,
                "#{pane_width} #{pane_height}",
            ]);
            if String::from_utf8_lossy(&output.stdout).trim() == "70 17" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "tmux resize: {}",
                String::from_utf8_lossy(&output.stdout)
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        terminal.shared.write(b"size\r".to_vec());
        Fixture::wait_for(&terminal, "SIZE:17 70");
        drop(terminal);
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let output = fixture.command(&["list-clients", "-t", &name]);
            if output.stdout.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "terminal client did not detach");
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            fixture
                .command(&["has-session", "-t", &name])
                .status
                .success(),
            "dropping the terminal killed its session"
        );
        let terminal = Terminal::attach(&fixture.id, &fixture.config, "tmux").unwrap();
        Fixture::wait_for(&terminal, "ECHO:hello-agent");
        terminal.shared.write(b"after-reattach\r".to_vec());
        Fixture::wait_for(&terminal, "ECHO:after-reattach");
    }

    #[test]
    fn cell_width_is_the_bundled_font_advance() {
        let font: &[u8] = include_bytes!("../../assets/JetBrainsMono.ttf");
        let be16 = |at: usize| u16::from_be_bytes([font[at], font[at + 1]]) as usize;
        let be32 = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
        let table = |tag: &[u8]| {
            (0..be16(4)).map(|i| 12 + 16 * i).find(|&at| &font[at..at + 4] == tag).map(|at| be32(at + 8)).unwrap()
        };
        let units_per_em = be16(table(b"head") + 18) as f32;
        let advance = be16(table(b"hmtx")) as f32; // glyph 0; every narrow glyph shares it
        assert!((CELL_WIDTH - terminal::font::SIZE * advance / units_per_em).abs() < 1e-4);
    }

    #[test]
    fn encodes_control_and_application_cursor_keys() {
        let mut ctrl_c = KeyEvent::from(Key::Command('c'));
        ctrl_c.mods.ctrl = true;
        assert_eq!(key_bytes(&ctrl_c, false), Some(vec![3]));
        let mut ctrl_k = KeyEvent::from(Key::Command('k'));
        ctrl_k.mods.ctrl = true;
        assert_eq!(key_bytes(&ctrl_k, false), Some(vec![11]));
        assert_eq!(
            key_bytes(&KeyEvent::from(Key::Up), false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            key_bytes(&KeyEvent::from(Key::Up), true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            key_bytes(&KeyEvent::from(Key::Text("漢".into())), false),
            Some("漢".as_bytes().to_vec())
        );
        assert_eq!(
            key_bytes(&KeyEvent::from(Key::Function(1)), false),
            Some(b"\x1bOP".to_vec())
        );
        assert_eq!(
            key_bytes(&KeyEvent::from(Key::Function(5)), false),
            Some(b"\x1b[15~".to_vec())
        );
        let mut shift_f5 = KeyEvent::from(Key::Function(5));
        shift_f5.mods.shift = true;
        assert_eq!(key_bytes(&shift_f5, false), Some(b"\x1b[15;2~".to_vec()));
        let mut ctrl_up = KeyEvent::from(Key::Up);
        ctrl_up.mods.ctrl = true;
        assert_eq!(key_bytes(&ctrl_up, false), Some(b"\x1b[1;5A".to_vec()));
        let mut alt_enter = KeyEvent::from(Key::Enter);
        alt_enter.mods.alt = true;
        assert_eq!(key_bytes(&alt_enter, false), Some(b"\x1b\r".to_vec()));
    }

    #[test]
    fn encodes_sgr_and_x10_mouse_reports() {
        let sgr = encode_mouse(TermMode::SGR_MOUSE, 0, 9, 4, true, Mods::default());
        assert_eq!(sgr, b"\x1b[<0;10;5M");
        let mut mods = Mods::default();
        mods.shift = true;
        let sgr_release = encode_mouse(TermMode::SGR_MOUSE, 0, 9, 4, false, mods);
        assert_eq!(sgr_release, b"\x1b[<4;10;5m");
        let x10 = encode_mouse(TermMode::MOUSE_REPORT_CLICK, 0, 0, 0, true, Mods::default());
        assert_eq!(x10, b"\x1b[M !!");
    }

    struct NullListener;
    impl EventListener for NullListener {}

    fn decode_hex(hex: &str) -> Vec<u8> {
        hex.as_bytes()
            .chunks_exact(2)
            .map(|pair| {
                let s = std::str::from_utf8(pair).unwrap();
                u8::from_str_radix(s, 16).unwrap()
            })
            .collect()
    }

    #[test]
    fn terminal_corpus_renders_expected_grids() {
        let corpus = include_str!("../../test-data/terminal-corpus.txt");
        let mut count = 0usize;
        for line in corpus.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 4, "bad corpus line: {line}");
            let (name, cols, rows, bytes) = (
                parts[0],
                parts[1].parse::<usize>().unwrap(),
                parts[2].parse::<usize>().unwrap(),
                decode_hex(parts[3]),
            );
            let mut term = Term::new(
                term::Config::default(),
                &TermSize::new(cols, rows),
                NullListener,
            );
            let mut parser = alacritty_terminal::vte::ansi::Processor::<
                alacritty_terminal::vte::ansi::StdSyncHandler,
            >::new();
            parser.advance(&mut term, &bytes);
            let mut lines = vec![String::new(); rows];
            for indexed in term.renderable_content().display_iter {
                let r = indexed.point.line.0;
                if r >= 0 && (r as usize) < rows {
                    if !indexed
                        .cell
                        .flags
                        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                        && indexed.cell.c != '\0'
                    {
                        lines[r as usize].push(indexed.cell.c);
                        if let Some(zw) = indexed.cell.zerowidth() {
                            lines[r as usize].extend(zw);
                        }
                    }
                }
            }
            let trimmed: Vec<String> = lines.into_iter().map(|l| l.trim_end().to_owned()).collect();
            match name {
                "basic_ansi_sgr" => assert_eq!(trimmed[0], "hello red bold-ul"),
                "unicode_wide_combining" => assert_eq!(trimmed[0], "ASCII 日本語 🚀 cafe\u{0301}"),
                "cursor_and_scroll" => {
                    assert_eq!(trimmed[0], "L1");
                    assert_eq!(trimmed[1], "NEW2");
                    assert_eq!(trimmed[2], "L3");
                }
                "alt_screen" => assert_eq!(trimmed[0], "MAIN"),
                "provider_trust_prompt" => {
                    assert!(trimmed[1].contains("Do you trust this folder?"));
                    assert!(trimmed[3].contains("2. No, exit"));
                }
                "osc8_hyperlink" => {
                    assert_eq!(trimmed[0], "click-here");
                    let link = term.grid()
                        [Point::new(alacritty_terminal::index::Line(0), Column(0))]
                    .hyperlink();
                    assert_eq!(
                        link.map(|l| l.uri().to_owned()),
                        Some("https://example.com".into())
                    );
                }
                other => panic!("unexpected corpus case {other}"),
            }
            count += 1;
        }
        assert_eq!(count, 6);
    }
}
