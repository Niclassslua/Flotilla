use super::{project_files::Editor, shell::ProjectTool, *};
use flotilla_core::project::knowledge::Kind;
use rune::{
    native_surface::{ByteFrame, ColorInfo, Format},
    Drag, Ime, Key, KeyEvent, Mods, NativeSurface, Phase, SurfaceFit, Tx, WheelEvent,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_HEADER: usize = 4 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const FOCUS_KEY: &str = "project-monaco-editor";

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Event {
    Ready,
    Opened {
        #[serde(rename = "documentId")]
        id: u64,
    },
    Change {
        #[serde(rename = "documentId")]
        id: u64,
        content: String,
    },
    Save {
        #[serde(rename = "documentId")]
        id: u64,
        content: String,
    },
    Error {
        message: String,
    },
    Frame {
        width: u32,
        height: u32,
    },
}

#[derive(Default)]
struct Incoming {
    events: Vec<Event>,
    frame: Option<ByteFrame>,
}

struct Renderer {
    process: Child,
    input: mpsc::Sender<Value>,
    incoming: Arc<Mutex<Incoming>>,
    launched: Instant,
}

const DEFAULT_MONACO_DIR: &str = "/usr/lib/flotilla-rune/monaco";

fn resolve_monaco_dir_from(override_dir: Option<PathBuf>, exe_path: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = override_dir.filter(|path| !path.as_os_str().is_empty()) {
        return dir;
    }
    if let Some(exe_dir) = exe_path.as_deref().and_then(Path::parent) {
        let candidates = [
            exe_dir.join("../lib/flotilla-rune/monaco"),
            exe_dir.join("monaco"),
        ];
        if let Some(found) = candidates
            .into_iter()
            .find(|candidate| candidate.join("app/host.cjs").is_file())
        {
            return found;
        }
    }
    PathBuf::from(DEFAULT_MONACO_DIR)
}

#[cfg(unix)]
fn has_root_suid_sandbox(home: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(home.join("runtime/chrome-sandbox"))
        .is_ok_and(|meta| meta.uid() == 0 && (meta.mode() & 0o4000) != 0)
}

#[cfg(not(unix))]
fn has_root_suid_sandbox(_home: &Path) -> bool {
    true
}

impl Renderer {
    fn launch() -> io::Result<Self> {
        let home = resolve_monaco_dir_from(
            std::env::var_os("FLOTILLA_MONACO_DIR").map(PathBuf::from),
            std::env::current_exe().ok(),
        );
        let custom_executable = std::env::var_os("FLOTILLA_MONACO_EXECUTABLE")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let using_bundled_electron = custom_executable.is_none();
        let executable = custom_executable.unwrap_or_else(|| home.join("runtime/electron"));
        let mut command = Command::new(executable);
        // Electron aborts on a non-root SUID chrome-sandbox or restricted userns
        // (such as user-extracted tarballs on Ubuntu 24.04).
        if cfg!(target_os = "linux") && using_bundled_electron && !has_root_suid_sandbox(&home) {
            command.arg("--no-sandbox");
        }
        // Electron chooses its display backend before loading the editor script.
        if cfg!(target_os = "linux")
            && std::env::var_os("DISPLAY").is_none_or(|value| value.is_empty())
            && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
                .iter()
                .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
        {
            command.arg("--ozone-platform=wayland");
        }
        let mut process = command
            .arg(home.join("app/host.cjs"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdin = process.stdin.take().unwrap();
        let stdout = process.stdout.take().unwrap();
        let (input, commands) = mpsc::channel();
        std::thread::spawn(move || {
            let mut stdin = io::BufWriter::new(stdin);
            for command in commands {
                if serde_json::to_writer(&mut stdin, &command).is_err()
                    || stdin.write_all(b"\n").and_then(|_| stdin.flush()).is_err()
                {
                    break;
                }
            }
        });
        let incoming = Arc::new(Mutex::new(Incoming::default()));
        let target = incoming.clone();
        std::thread::spawn(move || {
            if let Err(error) = read_events(BufReader::new(stdout), &target) {
                target.lock().unwrap().events.push(Event::Error {
                    message: format!("Monaco renderer disconnected: {error}"),
                });
            }
        });
        Ok(Self {
            process,
            input,
            incoming,
            launched: Instant::now(),
        })
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn read_events(mut wire: impl Read, target: &Mutex<Incoming>) -> io::Result<()> {
    loop {
        let mut prefix = [0; 4];
        wire.read_exact(&mut prefix)?;
        let size = u32::from_le_bytes(prefix) as usize;
        if size == 0 || size > MAX_HEADER {
            return Err(io::Error::other("Invalid renderer message length"));
        }
        let mut header = vec![0; size];
        wire.read_exact(&mut header)?;
        let event = serde_json::from_slice(&header)?;
        if let Event::Frame { width, height } = event {
            if !(1..=MAX_DIMENSION).contains(&width) || !(1..=MAX_DIMENSION).contains(&height) {
                return Err(io::Error::other("Invalid renderer frame size"));
            }
            let mut bytes = vec![0; width as usize * height as usize * 4];
            wire.read_exact(&mut bytes)?;
            target.lock().unwrap().frame = Some(ByteFrame {
                width,
                height,
                format: Format::Bgra,
                color: ColorInfo::default(),
                planes: [bytes, Vec::new()],
            });
        } else {
            let mut incoming = target.lock().unwrap();
            if let (Some(Event::Change { id: previous, .. }), Event::Change { id, .. }) =
                (incoming.events.last(), &event)
            {
                if previous == id {
                    incoming.events.pop();
                }
            }
            incoming.events.push(event);
        }
    }
}

#[derive(Default)]
pub(crate) struct Monaco {
    renderer: Option<Renderer>,
    surface: NativeSurface,
    frame_id: u64,
    size: Option<[u32; 2]>,
    ready: bool,
    requested: Option<u64>,
    opened: Option<u64>,
    displayed: Option<u64>,
    error: Option<String>,
    focused: bool,
}

impl Monaco {
    fn send(&self, command: Value) {
        if let Some(renderer) = &self.renderer {
            let _ = renderer.input.send(command);
        }
    }

    fn set_document(&mut self, document: Option<(u64, &str, &str)>) {
        let id = document.map(|(id, ..)| id);
        if id.is_none() {
            if self.requested.take().is_some() {
                self.opened = None;
                self.displayed = None;
                self.send(json!({ "type": "pause" }));
            }
            return;
        }
        if self.renderer.is_none() && self.error.is_none() {
            match Renderer::launch() {
                Ok(renderer) => self.renderer = Some(renderer),
                Err(error) => self.error = Some(format!("Could not start Monaco: {error}")),
            }
        }
        if !self.ready || self.requested == id {
            return;
        }
        let Some((id, language, content)) = document else {
            return;
        };
        self.requested = Some(id);
        self.opened = None;
        self.displayed = None;
        self.surface = NativeSurface::new();
        self.send(
            json!({ "type": "open", "documentId": id, "language": language, "content": content }),
        );
        if self.focused {
            self.send(json!({"type": "focus"}));
        }
    }

    pub(crate) fn request_save(&self, id: u64) {
        if self.opened == Some(id) {
            self.send(json!({"type": "save", "documentId": id}));
        }
    }

    fn resize(&mut self, bounds: [f32; 4]) {
        let size = [
            (bounds[2].round() as u32).clamp(1, MAX_DIMENSION),
            (bounds[3].round() as u32).clamp(1, MAX_DIMENSION),
        ];
        if self.size == Some(size) {
            return;
        }
        self.size = Some(size);
        self.send(json!({ "type": "resize", "width": size[0], "height": size[1] }));
    }

    fn focus(&mut self, value: bool) {
        self.focused = value;
        self.send(json!({"type": if value { "focus" } else { "blur" }}));
    }

    fn input(&self, event: Value) {
        if self.opened.is_some() {
            self.send(json!({ "type": "input", "event": event }));
        }
    }

    fn text(&self, text: &str) {
        if self.opened.is_some() {
            self.send(json!({ "type": "text", "text": text }));
        }
    }
}

fn catalog(s: &AppState) -> Option<(&str, ProjectTool)> {
    let Destination::ProjectTool(id, tool) = &s.destination else {
        return None;
    };
    let project = s.projects.iter().find(|project| &project.id == id)?;
    Some((&project.root_path, *tool))
}

fn selected_editor(s: &AppState) -> Option<&Editor> {
    let (root, tool) = catalog(s)?;
    match tool {
        ProjectTool::Files => s.project_files.get(root)?.document(),
        ProjectTool::Skills => s
            .project_knowledge
            .get(&(root.into(), Kind::Skills))?
            .document(),
        ProjectTool::Rules => s
            .project_knowledge
            .get(&(root.into(), Kind::Rules))?
            .document(),
        _ => None,
    }
}

fn amend(s: &mut AppState, id: u64, content: String, save: bool) -> bool {
    for (root, files) in &mut s.project_files {
        if files.apply_monaco(root, id, &content, save) {
            return true;
        }
    }
    for ((root, _), knowledge) in &mut s.project_knowledge {
        if knowledge.apply_monaco(root, id, &content, save) {
            return true;
        }
    }
    false
}

pub(crate) fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    let incoming = s
        .monaco
        .renderer
        .as_ref()
        .map(|renderer| std::mem::take(&mut *renderer.incoming.lock().unwrap()));
    if let Some(incoming) = incoming {
        for event in incoming.events {
            match event {
                Event::Ready => {
                    s.monaco.ready = true;
                    if let Some([width, height]) = s.monaco.size {
                        s.monaco
                            .send(json!({"type": "resize", "width": width, "height": height}));
                    }
                }
                Event::Opened { id } if s.monaco.requested == Some(id) => {
                    s.monaco.opened = Some(id)
                }
                Event::Change { id, content } => changed |= amend(s, id, content, false),
                Event::Save { id, content } => changed |= amend(s, id, content, true),
                Event::Error { message } => {
                    s.monaco.error = Some(message);
                    s.monaco.renderer = None;
                    s.monaco.ready = false;
                    changed = true;
                }
                _ => {}
            }
        }
        if let (Some(frame), Some(id)) = (incoming.frame, s.monaco.opened) {
            let monaco = &mut s.monaco;
            monaco.frame_id += 1;
            let _ = monaco.surface.push_bytes(frame, monaco.frame_id);
            monaco.displayed = Some(id);
            changed = true;
        }
    }
    if !s.monaco.ready
        && s.monaco
            .renderer
            .as_ref()
            .is_some_and(|renderer| renderer.launched.elapsed() >= STARTUP_TIMEOUT)
    {
        s.monaco.renderer = None;
        s.monaco.error = Some("Monaco took too long to start.".into());
        changed = true;
    }
    let id = selected_editor(s).map(|editor| editor.document_id);
    if id != s.monaco.requested
        || (s.monaco.renderer.is_none() && id.is_some() && s.monaco.error.is_none())
    {
        let document = selected_editor(s).and_then(|editor| {
            editor
                .content()
                .map(|content| (editor.document_id, editor.language, content.to_owned()))
        });
        let previous_error = s.monaco.error.is_some();
        s.monaco.set_document(
            document
                .as_ref()
                .map(|(id, language, content)| (*id, *language, content.as_str())),
        );
        changed |= s.monaco.error.is_some() != previous_error;
    }
    if s.monaco.renderer.is_some() {
        tx.wake_after(Duration::from_millis(16));
    }
    changed
}

pub(crate) fn view(s: &AppState, editor: &Editor, label: &str) -> El {
    let mut view = el()
        .key(FOCUS_KEY)
        .label(label)
        .role("textbox")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(color(dark::surfaces::PANEL))
        .on_layout(|s: &mut AppState, bounds| s.monaco.resize(bounds));
    if let Some(error) = &s.monaco.error {
        return view.child(project_files::status(error));
    }
    if s.monaco.displayed == Some(editor.document_id) {
        view = view.native_surface(&s.monaco.surface, SurfaceFit::Fill);
    } else {
        view = view.child(project_files::status("Opening Monaco…").padding(spacing::MEDIUM));
    }
    view.focusable(true)
        .focus_border(color(dark::accent::OCEAN))
        .ime_cursor()
        .cursor(rune::Cursor::Text)
        .on_focus_change(|s: &mut AppState, focused, _| s.monaco.focus(focused))
        .on_key(|s: &mut AppState, event, _| key(&s.monaco, event, "keyDown"))
        .on_key_up(|s: &mut AppState, event, _| key(&s.monaco, event, "keyUp"))
        .on_pointer_move_local(|s: &mut AppState, event, _| {
            if !event.pressing {
                s.monaco.input(
                    json!({"type": "mouseMove", "x": event.x.round(), "y": event.y.round()}),
                );
            }
        })
        .on_drag(drag)
        .on_wheel(wheel)
}

fn drag(s: &mut AppState, motion: &mut Drag, tx: &mut Tx) {
    let (event, button) = match motion.phase {
        Phase::Down => {
            tx.focus(FOCUS_KEY, false);
            ("mouseDown", "left")
        }
        Phase::Move => ("mouseMove", "left"),
        Phase::Up => ("mouseUp", "left"),
    };
    let mut modifiers = modifiers(tx.mods());
    if event != "mouseUp" {
        modifiers.push("leftButtonDown");
    }
    s.monaco.input(json!({
        "type": event, "button": button, "clickCount": motion.clicks, "modifiers": modifiers,
        "x": motion.x.round(), "y": motion.y.round()
    }));
}

fn wheel(s: &mut AppState, event: WheelEvent, _: &mut Tx) -> bool {
    s.monaco.input(json!({
        "type": "mouseWheel", "x": event.x.round(), "y": event.y.round(),
        "deltaX": -event.dx, "deltaY": -event.dy, "modifiers": modifiers(event.mods),
    }));
    s.monaco.opened.is_some()
}

pub(crate) fn paste(s: &AppState, text: &str, tx: &Tx) -> bool {
    if tx.focused() != Some(FOCUS_KEY) {
        return false;
    }
    s.monaco.text(text);
    true
}

pub(crate) fn ime(s: &AppState, event: &Ime, tx: &Tx) -> bool {
    if tx.focused() != Some(FOCUS_KEY) {
        return false;
    }
    if let Ime::Commit(text) = event {
        s.monaco.text(text);
    }
    true
}

fn modifiers(mods: Mods) -> Vec<&'static str> {
    let mut names = Vec::new();
    if mods.shift {
        names.push("shift");
    }
    if mods.ctrl || (!cfg!(target_os = "macos") && mods.cmd) {
        names.push("control");
    }
    if mods.alt {
        names.push("alt");
    }
    if mods.logo || (cfg!(target_os = "macos") && mods.cmd) {
        names.push("meta");
    }
    names
}

fn key(monaco: &Monaco, event: &KeyEvent, phase: &str) -> bool {
    if phase == "keyDown" {
        match event.edit_command() {
            Some('c') => {
                monaco.send(json!({"type": "clipboard", "action": "copy"}));
                return true;
            }
            Some('x') => {
                monaco.send(json!({"type": "clipboard", "action": "cut"}));
                return true;
            }
            Some('v') => {
                monaco.send(json!({"type": "clipboard", "action": "paste"}));
                return true;
            }
            _ => {}
        }
    }
    let key = match &event.key {
        Key::Text(text) if !event.is_command_chord() => {
            if phase == "keyDown" {
                monaco.text(text);
            }
            return true;
        }
        Key::Text(text) => text.to_owned(),
        Key::Command(char) => char.to_ascii_uppercase().to_string(),
        Key::Function(n) => format!("F{n}"),
        Key::Enter => "Return".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Insert => "Insert".into(),
        Key::Escape => "Escape".into(),
        Key::Tab => "Tab".into(),
        _ => return false,
    };
    if matches!(event.key, Key::Tab) && event.mods.shift {
        return false;
    }
    monaco.input(json!({ "type": phase, "keyCode": key, "modifiers": modifiers(event.mods) }));
    if phase == "keyDown" && matches!(event.key, Key::Enter | Key::Tab) && !event.mods.primary() {
        monaco.input(json!({ "type": "char", "keyCode": key, "modifiers": modifiers(event.mods) }));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn resolve_monaco_dir_prefers_override_then_relative_then_system() {
        let root = std::env::temp_dir().join(format!("flotilla-monaco-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let monaco_lib = root.join("lib/flotilla-rune/monaco/app");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&monaco_lib).unwrap();
        fs::write(monaco_lib.join("host.cjs"), "").unwrap();

        let exe = bin.join("flotilla-rune");
        assert_eq!(
            resolve_monaco_dir_from(Some(PathBuf::from("/custom/monaco")), Some(exe.clone())),
            PathBuf::from("/custom/monaco")
        );
        assert_eq!(
            resolve_monaco_dir_from(None, Some(exe)),
            bin.join("../lib/flotilla-rune/monaco")
        );
        assert_eq!(
            resolve_monaco_dir_from(None, Some(PathBuf::from("/nonexistent/bin/flotilla-rune"))),
            PathBuf::from(DEFAULT_MONACO_DIR)
        );

        let _ = fs::remove_dir_all(&root);
    }
}
