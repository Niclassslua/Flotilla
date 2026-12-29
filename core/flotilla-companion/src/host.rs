//! The companion link inside the app: pairing, paired phones, their requests,
//! and what each connected phone is sent. Twin of `CompanionHost` and
//! `CompanionCommandRouter`.
//!
//! One publisher thread sends every fleet and transcript update, so a phone
//! never sees two updates with the same revision.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::SigningKey;
use flotilla_core::agents::agent_descriptor;
use flotilla_core::domain::{AgentKind, OpenCodeSubscription, SessionStatus};
use flotilla_core::git::{Git, GitDiffStat};
use flotilla_core::hooks::config::companion_socket_path;
use flotilla_core::present::draft::SessionDraft;
use flotilla_core::runtime::tmux::TmuxConfig;
use flotilla_core::session::companion::RuntimeDescriptor;
use flotilla_core::session::lifecycle::CreateSessionInput;
use flotilla_core::store::{CoreProjectRecord, CoreSessionRecord};
use flotilla_core::transcript::handoff::{DESTINATIONS, can_read};
use serde_json::{Value, json};

use crate::adapters::{self, Adapter, Ctx, DIALOG_OPEN};
use crate::addresses::{self, Announcement, Candidate, Path};
use crate::bridge::Bridge;
use crate::handshake::{ClientHello, Mode, random32, respond};
use crate::model::{Answer, Card, ClientMessage, NewSession, Outcome, Request, list};
use crate::snapshot::{self, Context};
use crate::speech::{self, Speech};
use crate::storage::{Auth, PAIRING_LIFETIME_MS, PairedDevice, Storage};
use crate::transcript::{Transcript, TranscriptReader};
use crate::transport::{DEFAULT_PORT, Inbox, Link, SendError, Server};
use crate::{PROTOCOL_VERSION, now_ms};

const MISSING_SESSION: &str = "That session no longer exists on the computer.";
const NOT_RUNNING: &str = "The agent isn't running.";
const TICK: Duration = Duration::from_secs(1);
const FILE_CHECK: Duration = Duration::from_millis(150);
/// Collects a burst of changes, such as streamed words, into one update.
const DEBOUNCE: Duration = Duration::from_millis(40);
const TAILSCALE_TICKS: u64 = 15;
const BRIDGE_TICKS: u64 = 5;
const IDLE: Duration = Duration::from_secs(45);
const READERS: usize = 2;
const QUEUED_READS: usize = 16;

/// Something only the app's session worker may do.
pub enum Action {
    Create(CreateSessionInput),
    Handoff { id: String, agent: AgentKind },
    Restart { id: String },
    Delete { id: String, remove_worktree: bool },
    Deliver { id: String, text: String },
}

/// Runs an action to its end. `Create` returns the new session's id.
pub type Perform = dyn Fn(Action) -> Result<Option<String>, String> + Send + Sync;

pub struct Config {
    pub support: PathBuf,
    pub home: PathBuf,
    pub tmux: TmuxConfig,
    pub tmux_executable: String,
    /// The app's accent as `#RRGGBB`.
    pub accent: String,
    /// Tells the core to launch agents so that the phone can control them.
    pub runtimes: Arc<AtomicBool>,
    pub perform: Box<Perform>,
}

/// What the app last reported.
#[derive(Clone, Default)]
pub struct World {
    pub sessions: Vec<CoreSessionRecord>,
    pub projects: Vec<CoreProjectRecord>,
    pub live: HashSet<String>,
    /// Installed and enabled.
    pub agents: Vec<AgentKind>,
    pub subscription: Option<OpenCodeSubscription>,
    pub diffs: HashMap<String, GitDiffStat>,
}

impl World {
    /// The phone writes ids in upper case.
    fn session(&self, id: &str) -> Option<&CoreSessionRecord> {
        self.sessions.iter().find(|session| session.id.eq_ignore_ascii_case(id))
    }

    fn handoff_targets(&self, session: &CoreSessionRecord) -> Vec<AgentKind> {
        if !can_read(session.agent) || session.pending_handoff.is_some() {
            return vec![];
        }
        DESTINATIONS.into_iter().filter(|agent| *agent != session.agent && self.agents.contains(agent)).collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    Listening(u16),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handy {
    Checking,
    Connected(Option<String>),
    Disconnected(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    pub link: String,
    pub expires_at: i64,
    pub has_lan: bool,
    pub has_tailscale: bool,
    secret: [u8; 32],
}

/// Everything the settings pane shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    pub status: Status,
    pub error: Option<String>,
    /// Set while dialogs can't reach the phone.
    pub bridge_error: Option<String>,
    pub devices: Vec<PairedDevice>,
    pub connected: HashSet<String>,
    pub pairing: Option<Pairing>,
    pub recently_paired: Option<PairedDevice>,
    pub lan: Vec<String>,
    pub tailscale: Vec<String>,
    pub tailscale_name: Option<String>,
    pub handy: Option<Handy>,
}

struct Peer {
    device: String,
    link: Arc<Link>,
    sync: Mutex<Sent>,
}

/// What this phone already has.
#[derive(Default)]
struct Sent {
    fleet: Option<Arc<Value>>,
    fleet_revision: u64,
    session: Option<String>,
    transcript: Option<Transcript>,
    transcript_revision: u64,
    /// Too large to send; not tried again until it changes.
    unsendable: Option<Transcript>,
}

impl Sent {
    fn subscribe(&mut self, session: Option<String>) {
        *self = Self { fleet: self.fleet.take(), fleet_revision: self.fleet_revision, session, ..Self::default() };
    }
}

struct Entry {
    adapter: Arc<dyn Adapter>,
    ctx: Arc<Ctx>,
    agent: AgentKind,
    started: Option<i64>,
    /// Held for each call, because an adapter's calls must not overlap.
    operation: Mutex<()>,
    refreshing: AtomicBool,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.adapter.close();
    }
}

struct Running {
    _server: Server,
    stopped: Arc<AtomicBool>,
    reads: SyncSender<Read>,
    _announcement: Option<Announcement>,
}

struct Read {
    request: Request,
    id: u64,
    link: Arc<Link>,
}

#[derive(Default)]
struct State {
    world: Arc<World>,
    projects: Arc<Vec<Value>>,
    catalog: Arc<Vec<(AgentKind, Value)>>,
    view: View,
    peers: Vec<Arc<Peer>>,
    running: Option<Running>,
    published: Vec<Candidate>,
    addresses: Vec<(Path, IpAddr)>,
}

pub struct Host {
    config: Config,
    name: String,
    storage: Storage,
    identity: Mutex<Option<(String, SigningKey)>>,
    auth: Arc<Auth>,
    bridge: Arc<Bridge>,
    entries: Mutex<HashMap<String, Arc<Entry>>>,
    state: Mutex<State>,
    wake: SyncSender<()>,
    woken: Mutex<Option<Receiver<()>>>,
    generation: AtomicU64,
    active: AtomicBool,
    last_input: Mutex<Instant>,
    this: Weak<Self>,
}

/// Debug builds can turn the link on and write its pairing code to a file, for
/// end-to-end runs that can't scan one.
fn automation_file() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var_os("FLOTILLA_COMPANION_PAIRING_FILE").map(Into::into)
}

impl Host {
    pub fn new(config: Config) -> Arc<Self> {
        let storage = Storage::new(&config.support);
        let auth = Arc::new(Auth::default());
        let devices = storage.load_devices();
        auth.set_devices(&devices, &storage.load_revoked());
        // One pending wake-up is enough: the publisher looks at everything.
        let (wake, woken) = mpsc::sync_channel(1);
        let changed = wake.clone();
        let host = Arc::new_cyclic(|this| Self {
            name: addresses::machine_name(),
            identity: Mutex::default(),
            auth,
            bridge: Bridge::new(move || {
                let _ = changed.try_send(());
            }),
            entries: Mutex::default(),
            state: Mutex::new(State { view: View { devices, ..View::default() }, ..State::default() }),
            wake,
            woken: Mutex::new(Some(woken)),
            generation: AtomicU64::new(0),
            active: AtomicBool::new(true),
            last_input: Mutex::new(Instant::now()),
            storage,
            config,
            this: this.clone(),
        });
        if host.storage.load_enabled() || automation_file().is_some() {
            host.start();
        }
        host
    }

    // MARK: - For the app

    pub fn view(&self) -> View {
        self.state.lock().unwrap().view.clone()
    }

    /// Changes whenever `view` might have.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn is_enabled(&self) -> bool {
        self.state.lock().unwrap().view.status != Status::Off
    }

    pub fn set_enabled(&self, enabled: bool) {
        if enabled == self.is_enabled() {
            return;
        }
        let saved = self.storage.save_enabled(enabled);
        if enabled { self.start() } else { self.stop() }
        if let Err(error) = saved {
            self.edit(|state| state.view.error = Some(format!("This setting couldn't be saved: {error}")));
        }
    }

    pub fn update(&self, change: impl FnOnce(&mut World)) {
        let mut state = self.state.lock().unwrap();
        let mut world = World::clone(&state.world);
        change(&mut world);
        if world.projects != state.world.projects {
            state.projects = Arc::new(world.projects.iter().map(snapshot::project_summary).collect());
        }
        let refetch = (&world.agents, world.subscription) != (&state.world.agents, state.world.subscription);
        state.world = Arc::new(world);
        let running = state.running.is_some();
        drop(state);
        if running {
            if refetch {
                self.refresh_catalog();
            }
            self.wake();
        }
    }

    /// Notifications only go to the phone while nobody is at the computer.
    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Release);
        self.note_input();
    }

    pub fn note_input(&self) {
        *self.last_input.lock().unwrap() = Instant::now();
    }

    fn is_away(&self) -> bool {
        !self.active.load(Ordering::Acquire) || self.last_input.lock().unwrap().elapsed() > IDLE
    }

    pub fn check_handy(&self) {
        let Some(host) = self.this.upgrade() else { return };
        let mut checking = false;
        self.edit(|state| checking = state.view.handy.replace(Handy::Checking) == Some(Handy::Checking));
        if checking {
            return;
        }
        thread::spawn(move || {
            let handy = match speech::capabilities() {
                Some((status, models)) if status == "ready" => Handy::Connected(models.into_iter().next()),
                Some((status, _)) => Handy::Disconnected(format!("Handy is {status}.")),
                None => Handy::Disconnected("Handy is unavailable on this computer.".into()),
            };
            host.edit(|state| state.view.handy = Some(handy));
        });
    }

    // MARK: - Pairing and devices

    pub fn begin_pairing(&self) {
        let secret = random32();
        let expires_at = now_ms() + PAIRING_LIFETIME_MS;
        self.edit(|state| {
            if !matches!(state.view.status, Status::Listening(_)) {
                return;
            }
            self.auth.begin_pairing(secret, expires_at);
            state.view.recently_paired = None;
            state.view.pairing =
                Some(Pairing { link: String::new(), expires_at, has_lan: false, has_tailscale: false, secret });
            self.refresh_link(state);
        });
    }

    pub fn cancel_pairing(&self) {
        self.edit(|state| self.end_pairing(state));
    }

    fn end_pairing(&self, state: &mut State) {
        self.auth.cancel_pairing();
        state.view.pairing = None;
    }

    pub fn revoke(&self, device: &str) {
        self.edit(|state| {
            state.view.devices.retain(|known| known.id != device);
            let mut revoked = self.storage.load_revoked();
            revoked.insert(device.into());
            self.auth.set_devices(&state.view.devices, &revoked);
            Self::disconnect(state, device);
            let saved = self.storage.save_revoked(&revoked).and_then(|()| self.storage.save_devices(&state.view.devices));
            state.view.error = saved.err().map(|error| format!("The removal couldn't be saved: {error}"));
        });
    }

    fn disconnect(state: &mut State, device: &str) {
        state.peers.retain(|peer| {
            let keep = peer.device != device;
            if !keep {
                peer.link.close();
            }
            keep
        });
        Self::count_connected(state);
    }

    fn count_connected(state: &mut State) {
        state.view.connected = state.peers.iter().map(|peer| peer.device.clone()).collect();
    }

    /// Every address the phone may try, local ones first.
    fn candidates(&self, state: &State) -> Vec<Candidate> {
        let Status::Listening(port) = state.view.status else { return vec![] };
        let mut found = Vec::new();
        if let (Some((id, _)), true) = (&*self.identity.lock().unwrap(), !state.view.lan.is_empty()) {
            found.push(Candidate { kind: "bonjour", host: addresses::bonjour_host(&self.name, id), port });
        }
        found.extend(state.addresses.iter().map(|(path, address)| Candidate {
            kind: if *path == Path::Lan { "lan" } else { "tailscale" },
            host: address.to_string(),
            port,
        }));
        found.extend(state.view.tailscale_name.clone().map(|host| Candidate { kind: "tailscaleDNS", host, port }));
        found
    }

    fn refresh_link(&self, state: &mut State) {
        let candidates = self.candidates(state);
        let Some(pairing) = &mut state.view.pairing else { return };
        let Some((mac_id, key)) = &*self.identity.lock().unwrap() else { return };
        let data = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let payload = json!({
            "version": PROTOCOL_VERSION, "macID": mac_id, "macName": self.name,
            "macKey": data(&key.verifying_key().to_bytes()), "secret": data(&pairing.secret),
            "expiresAt": pairing.expires_at, "candidates": candidates,
        });
        pairing.link = format!("flotilla://pair?p={}", URL_SAFE_NO_PAD.encode(payload.to_string()));
        pairing.has_lan = candidates.iter().any(|candidate| candidate.kind == "lan");
        pairing.has_tailscale = candidates.iter().any(|candidate| candidate.kind.starts_with("tailscale"));
        if let Some(path) = automation_file() {
            let _ = std::fs::write(path, &pairing.link);
        }
    }

    // MARK: - Lifecycle

    fn edit(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().unwrap());
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.wake();
    }

    fn wake(&self) {
        let _ = self.wake.try_send(());
    }

    fn start(&self) {
        let result = self.listen();
        self.config.runtimes.store(true, Ordering::Release);
        match result {
            Ok(()) => {
                self.serve_bridge();
                self.refresh_catalog();
                self.refresh_tailscale();
                if automation_file().is_some() {
                    self.begin_pairing();
                }
            }
            Err(error) => self.edit(|state| state.view.status = Status::Failed(error.to_string())),
        }
    }

    fn listen(&self) -> io::Result<()> {
        let (mac_id, key) = {
            let mut identity = self.identity.lock().unwrap();
            if identity.is_none() {
                *identity = Some(self.storage.load_or_create_host()?);
            }
            identity.clone().unwrap()
        };
        let (auth, name, id) = (self.auth.clone(), self.name.clone(), mac_id.clone());
        let this = self.this.clone();
        let server = Server::start(
            DEFAULT_PORT,
            Arc::new(move |hello| respond(hello, &id, &name, &key, &*auth)),
            Arc::new(move |hello, link, inbox| {
                if let Some(host) = this.upgrade() {
                    host.attach(hello, link, inbox);
                }
            }),
        )?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (reads, queue) = mpsc::sync_channel::<Read>(QUEUED_READS);
        let queue = Arc::new(Mutex::new(queue));
        for _ in 0..READERS {
            let (queue, this) = (queue.clone(), self.this.clone());
            thread::spawn(move || {
                loop {
                    let next = queue.lock().unwrap().recv();
                    let (Ok(read), Some(host)) = (next, this.upgrade()) else { return };
                    respond_to(&read.link, read.id, host.read(read.request));
                }
            });
        }
        let port = server.port;
        let announcement = Announcement::new(&self.name, &mac_id, port);
        let (flag, this) = (stopped.clone(), self.this.clone());
        thread::Builder::new().name("companion-publisher".into()).spawn(move || Self::publish_loop(&this, &flag))?;
        self.edit(|state| {
            state.view.status = Status::Listening(port);
            state.view.error = None;
            state.running = Some(Running { _server: server, stopped, reads, _announcement: announcement });
            Self::set_addresses(state);
        });
        Ok(())
    }

    fn stop(&self) {
        self.config.runtimes.store(false, Ordering::Release);
        let mut running = None;
        self.edit(|state| {
            running = state.running.take();
            if let Some(running) = &running {
                running.stopped.store(true, Ordering::Release);
            }
            state.peers.drain(..).for_each(|peer| peer.link.close());
            self.end_pairing(state);
            state.view.status = Status::Off;
            state.view.connected.clear();
            state.view.recently_paired = None;
            (state.view.error, state.view.bridge_error) = (None, None);
        });
        drop(running);
        self.bridge.stop();
        self.entries.lock().unwrap().clear();
    }

    /// Without the bridge every dialog reads "needs your computer", so this
    /// runs at start and then on every check.
    fn serve_bridge(&self) {
        let error = if self.bridge.is_serving() {
            None
        } else {
            self.bridge.start(&companion_socket_path(&self.config.support)).err().map(|error| {
                format!("Dialogs can't be answered from your iPhone: {error}. Flotilla keeps retrying.")
            })
        };
        if error != self.state.lock().unwrap().view.bridge_error {
            self.edit(|state| state.view.bridge_error = error);
        }
    }

    fn refresh_catalog(&self) {
        let Some(host) = self.this.upgrade() else { return };
        thread::spawn(move || {
            let world = host.state.lock().unwrap().world.clone();
            // The built-in lists at once, the agents' own when they answer.
            for live in [false, true] {
                let catalog = snapshot::catalog(&world.agents, world.subscription.unwrap_or(OpenCodeSubscription::None), live);
                let mut state = host.state.lock().unwrap();
                if state.world.agents != world.agents || state.world.subscription != world.subscription {
                    return;
                }
                state.catalog = Arc::new(catalog);
                drop(state);
                host.wake();
            }
        });
    }

    fn refresh_tailscale(&self) {
        let Some(host) = self.this.upgrade() else { return };
        thread::spawn(move || {
            let name = addresses::tailscale_name();
            if name != host.state.lock().unwrap().view.tailscale_name {
                host.edit(|state| state.view.tailscale_name = name);
            }
        });
    }

    fn set_addresses(state: &mut State) -> bool {
        let addresses = addresses::current();
        let changed = addresses != state.addresses;
        let on = |wanted: Path| addresses.iter().filter(|(path, _)| *path == wanted).map(|(_, ip)| ip.to_string()).collect();
        (state.view.lan, state.view.tailscale) = (on(Path::Lan), on(Path::Tailscale));
        state.addresses = addresses;
        changed
    }

    // MARK: - Connections

    fn attach(&self, hello: ClientHello, link: Arc<Link>, mut inbox: Inbox) {
        let peer = Arc::new(Peer { device: hello.device_id.clone(), link: link.clone(), sync: Mutex::default() });
        let mut accepted = false;
        self.edit(|state| {
            if state.running.is_none() {
                return;
            }
            let devices = &mut state.view.devices;
            let name: String = hello.device_name.chars().take(80).collect();
            if hello.mode == Mode::Pair {
                // The old key's connections must not outlive it.
                devices.retain(|device| device.id != hello.device_id);
                let device = PairedDevice {
                    id: hello.device_id.clone(),
                    name,
                    public_key: hello.device_key.clone(),
                    paired_at: now_ms(),
                    last_seen: Some(now_ms()),
                };
                devices.push(device.clone());
                let mut revoked = self.storage.load_revoked();
                revoked.remove(&hello.device_id);
                self.auth.set_devices(devices, &revoked);
                let _ = self.storage.save_revoked(&revoked);
                state.view.recently_paired = Some(device);
                self.end_pairing(state);
                Self::disconnect(state, &hello.device_id);
            } else {
                // Removed, or paired anew, since the handshake began.
                let known = devices.iter_mut().find(|device| device.id == hello.device_id && device.public_key == hello.device_key);
                let Some(device) = known else { return };
                (device.name, device.last_seen) = (name, Some(now_ms()));
            }
            if let Err(error) = self.storage.save_devices(&state.view.devices) {
                state.view.error = Some(format!("The paired iPhones couldn't be saved: {error}"));
            }
            state.peers.push(peer.clone());
            Self::count_connected(state);
            accepted = true;
        });
        if !accepted {
            return link.close();
        }

        // Requests can take seconds and Handy may ask for permission, so
        // neither holds up the rest of the connection.
        let (requests, commands) = mpsc::channel::<(u64, Request)>();
        let (dictation, spoken) = mpsc::channel::<ClientMessage>();
        let (this, out) = (self.this.clone(), link.clone());
        thread::spawn(move || {
            for (id, request) in commands {
                let Some(host) = this.upgrade() else { return };
                respond_to(&out, id, host.handle(request));
                host.wake();
            }
        });
        let out = link.clone();
        thread::spawn(move || {
            let mut speech = Speech::default();
            for message in spoken {
                let event = match message {
                    ClientMessage::SpeechCapabilities {} => speech.capabilities(),
                    ClientMessage::SpeechStart { start } => speech.start(&start),
                    ClientMessage::SpeechAudio { request, sequence, pcm } => speech.audio(&request, sequence, &pcm),
                    ClientMessage::SpeechFinish { request } => speech.finish(&request),
                    ClientMessage::SpeechCancel { request } => speech.cancel(&request),
                    _ => continue,
                };
                if out.send(&json!({"speech": {"_0": event}})).is_err() {
                    return;
                }
            }
        });

        while let Some(bytes) = inbox.next() {
            // A message this version doesn't know ends the connection, as on the Mac.
            let Ok(message) = serde_json::from_slice::<ClientMessage>(&bytes) else { break };
            match message {
                ClientMessage::Ping {} => drop(link.send(&json!({"pong": {}}))),
                ClientMessage::Revoke {} => self.revoke(&hello.device_id),
                ClientMessage::Subscribe { session } => {
                    peer.sync.lock().unwrap().subscribe(Some(session));
                    self.wake();
                }
                ClientMessage::ResyncTranscript { session } => {
                    let mut sync = peer.sync.lock().unwrap();
                    if sync.session.as_ref().is_some_and(|open| open.eq_ignore_ascii_case(&session)) {
                        (sync.transcript, sync.unsendable) = (None, None);
                    }
                    drop(sync);
                    self.wake();
                }
                ClientMessage::ResyncFleet {} => {
                    peer.sync.lock().unwrap().fleet = None;
                    self.wake();
                }
                ClientMessage::Unsubscribe {} => peer.sync.lock().unwrap().subscribe(None),
                ClientMessage::Request { id, request } => match request {
                    Request::Diff { .. } | Request::Commits { .. } | Request::File { .. } | Request::FilePage { .. } => {
                        let reads = self.state.lock().unwrap().running.as_ref().map(|running| running.reads.clone());
                        let read = Read { request, id, link: link.clone() };
                        if reads.is_none_or(|reads| reads.try_send(read).is_err()) {
                            respond_to(&link, id, failure("The computer is busy loading other files. Try again shortly."));
                        }
                    }
                    request => drop(requests.send((id, request))),
                },
                speech => drop(dictation.send(speech)),
            }
        }
        link.close();
        self.edit(|state| {
            state.peers.retain(|other| !Arc::ptr_eq(other, &peer));
            Self::count_connected(state);
        });
    }

    // MARK: - Requests

    fn world(&self) -> Arc<World> {
        self.state.lock().unwrap().world.clone()
    }

    fn perform(&self, action: Action) -> Result<Option<String>, String> {
        (self.config.perform)(action)
    }

    fn handle(&self, request: Request) -> Value {
        let world = self.world();
        let find = |id: &str| world.session(id).cloned().ok_or_else(|| MISSING_SESSION.to_owned());
        let result = match request {
            Request::SendPrompt { session, text } => find(&session).and_then(|session| {
                if self.bridge.has_pending(&session.id) {
                    return Err(DIALOG_OPEN.into());
                }
                let sent = match self.entry(&world, &session) {
                    Some(entry) => entry.run(|adapter| adapter.prompt(&text)),
                    None => self.perform(Action::Deliver { id: session.id, text }).map(drop),
                };
                sent.map_err(|error| format!("The prompt couldn't be delivered: {error}"))
            }),
            Request::Stop { session } => find(&session).and_then(|session| {
                if !world.live.contains(&session.id) {
                    return Err(NOT_RUNNING.into());
                }
                match self.entry(&world, &session) {
                    Some(entry) => entry.run(|adapter| adapter.stop()),
                    None if self.bridge.deny_and_stop(&session.id) => Ok(()),
                    // Escape interrupts the turn in every supported agent.
                    None => self.context(&session).send(b"\x1b"),
                }
            }),
            Request::Answer { session, interaction, answer } => {
                return match find(&session).and_then(|session| self.answer(&world, &session, &interaction, &answer)) {
                    Ok(outcome) => json!({"answer": {"_0": outcome.to_json()}}),
                    Err(error) => failure(&error),
                };
            }
            Request::CreateSession { request } => {
                return match self.create(&world, request) {
                    Ok(id) => json!({"created": {"sessionID": id}}),
                    Err(error) => failure(&error),
                };
            }
            Request::Handoff { session, handoff } => find(&session).and_then(|session| {
                if !world.handoff_targets(&session).contains(&handoff.agent) {
                    let (from, to) = (session.agent.display_name(), handoff.agent.display_name());
                    return Err(format!("{from} can't hand off to {to}."));
                }
                self.forget(&session.id);
                self.perform(Action::Handoff { id: session.id, agent: handoff.agent }).map(drop)
            }),
            Request::Restart { session } => find(&session).and_then(|session| {
                self.forget(&session.id);
                self.perform(Action::Restart { id: session.id }).map(drop)
            }),
            // Already gone is what was asked for.
            Request::Delete { session, remove_worktree } => find(&session).map_or(Ok(()), |session| {
                self.forget(&session.id);
                self.perform(Action::Delete { id: session.id, remove_worktree }).map(drop)
            }),
            Request::Diff { .. } | Request::Commits { .. } | Request::File { .. } | Request::FilePage { .. } => {
                return self.read(request);
            }
        };
        result.map_or_else(|error| failure(&error), |()| json!({"ok": {}}))
    }

    fn answer(&self, world: &World, session: &CoreSessionRecord, card: &str, answer: &Answer) -> Result<Outcome, String> {
        // Hooks can hold a card for an agent that also has an adapter.
        if self.bridge.pending(&session.id).iter().any(|held| held.id.eq_ignore_ascii_case(card)) {
            let outcome = self.bridge.answer(&session.id, card, answer);
            if let (Outcome::Accepted, Answer::AllowWithNote { note }) = (outcome, answer) {
                // A hook can't carry a note with an approval.
                if !note.trim().is_empty() {
                    self.perform(Action::Deliver { id: session.id.clone(), text: note.clone() })?;
                }
            }
            return Ok(outcome);
        }
        match self.entry(world, session) {
            Some(entry) => entry.run(|adapter| adapter.answer(card, answer)),
            None => Ok(Outcome::AlreadyAnswered),
        }
    }

    fn create(&self, world: &World, request: NewSession) -> Result<String, String> {
        if !world.agents.contains(&request.agent) {
            return Err("Enable this agent in Flotilla Settings first.".into());
        }
        let project = match &request.project {
            Some(id) => Some(
                world
                    .projects
                    .iter()
                    .find(|project| project.id.eq_ignore_ascii_case(id))
                    .ok_or("That project no longer exists on the computer.")?,
            ),
            None => None,
        };
        let directory = match project {
            Some(project) => project.root_path.clone(),
            // The same folder the app itself uses without a project.
            None => {
                let general = self.config.support.join("general");
                std::fs::create_dir_all(&general).map_err(|error| error.to_string())?;
                general.to_string_lossy().into_owned()
            }
        };
        let draft = SessionDraft {
            agent: request.agent,
            model: Some(request.model).filter(|model| !model.is_empty()),
            effort: request.effort.filter(|_| agent_descriptor(request.agent).supports_effort()),
            project_id: project.map(|project| project.id.clone()),
            new_worktree: request.create_worktree && project.is_some(),
            mode: request.initial_mode,
            requires_goal: false,
        };
        let input = draft.launch(&directory, &request.goal)?;
        self.perform(Action::Create(input))?.ok_or("The session couldn't be created.".into())
    }

    fn read(&self, request: Request) -> Value {
        let world = self.world();
        let directory = |id: &str| world.session(id).map(|session| session.working_directory.clone());
        let git = || Git::new(None, HashMap::new());
        let response = match &request {
            Request::Diff { session, commit_hash } => directory(session).map(|directory| {
                snapshot::diff(&git(), &directory, commit_hash.clone())
                    .unwrap_or_else(|error| failure(&format!("Changes aren't available: {error}")))
            }),
            Request::Commits { session } => directory(session).map(|directory| {
                snapshot::commits(&git(), &directory)
                    .unwrap_or_else(|error| failure(&format!("Commits aren't available: {error}")))
            }),
            Request::File { session, path } => directory(session).map(|directory| snapshot::file(&directory, path)),
            Request::FilePage { session, path, offset, max_bytes } => directory(session)
                .map(|directory| snapshot::file_page(&directory, path, *offset, *max_bytes).unwrap_or_else(failure)),
            _ => None,
        };
        response.unwrap_or_else(|| failure(MISSING_SESSION))
    }

    // MARK: - Adapters

    fn context(&self, session: &CoreSessionRecord) -> Arc<Ctx> {
        let (this, changed) = (self.this.clone(), self.wake.clone());
        Arc::new(Ctx {
            id: session.id.clone(),
            support: self.config.support.clone(),
            home: self.config.home.clone(),
            tmux: self.config.tmux.clone(),
            tmux_executable: self.config.tmux_executable.clone(),
            session: Mutex::new(session.clone()),
            deliver: Arc::new(move |id, text| {
                let host = this.upgrade().ok_or(NOT_RUNNING)?;
                host.perform(Action::Deliver { id: id.into(), text: text.into() }).map(drop)
            }),
            bridge: self.bridge.clone(),
            on_change: Arc::new(move || {
                let _ = changed.try_send(());
            }),
        })
    }

    /// This launch's adapter; a restart or handoff gets a new one. `None` for
    /// agents without one and for sessions launched before the link was on.
    fn entry(&self, world: &World, session: &CoreSessionRecord) -> Option<Arc<Entry>> {
        if !world.live.contains(&session.id) {
            return None;
        }
        let started = RuntimeDescriptor::read(&session.id, &self.config.support).map(|runtime| runtime.created_at_unix_ms);
        let mut entries = self.entries.lock().unwrap();
        if let Some(entry) = entries.get(&session.id).filter(|entry| (entry.agent, entry.started) == (session.agent, started)) {
            entry.ctx.session.lock().unwrap().clone_from(session);
            return Some(entry.clone());
        }
        let ctx = self.context(session);
        let made = adapters::make(ctx.clone()).map(|adapter| {
            Arc::new(Entry {
                adapter,
                ctx,
                agent: session.agent,
                started,
                operation: Mutex::default(),
                refreshing: AtomicBool::new(false),
            })
        });
        match &made {
            Some(entry) => entries.insert(session.id.clone(), entry.clone()),
            None => entries.remove(&session.id),
        };
        made
    }

    fn forget(&self, session: &str) {
        self.bridge.retract_all(session);
        self.entries.lock().unwrap().remove(session);
    }

    fn refresh_adapters(&self, world: &World) {
        self.entries.lock().unwrap().retain(|id, _| world.session(id).is_some());
        for session in &world.sessions {
            let Some(entry) = self.entry(world, session) else { continue };
            // One slow agent holds up neither the others nor itself.
            if entry.refreshing.swap(true, Ordering::AcqRel) {
                continue;
            }
            let wake = self.wake.clone();
            thread::spawn(move || {
                let before = entry.adapter.pending();
                let _ = entry.run(|adapter| adapter.refresh());
                entry.refreshing.store(false, Ordering::Release);
                if entry.adapter.pending() != before {
                    let _ = wake.try_send(());
                }
            });
        }
    }

    // MARK: - Publishing

    fn publish_loop(this: &Weak<Self>, stopped: &AtomicBool) {
        let Some(host) = this.upgrade() else { return };
        // The previous run's publisher gives the receiver back when it ends.
        let woken = loop {
            if let Some(woken) = host.woken.lock().unwrap().take() {
                break woken;
            }
            thread::sleep(Duration::from_millis(20));
        };
        let mut reader = TranscriptReader::new(&host.config.home.to_string_lossy());
        let mut statuses = HashMap::new();
        let mut ticks = 0;
        let mut next_tick = Instant::now();
        drop(host);
        loop {
            let watching = this.upgrade().is_some_and(|host| !host.subscribed().is_empty());
            let until_tick = next_tick.saturating_duration_since(Instant::now());
            let wait = if watching { until_tick.min(FILE_CHECK) } else { until_tick };
            let was_woken = match woken.recv_timeout(wait) {
                Ok(()) => {
                    thread::sleep(DEBOUNCE);
                    let _ = woken.try_recv();
                    true
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let Some(host) = this.upgrade() else { return };
            if stopped.load(Ordering::Acquire) {
                *host.woken.lock().unwrap() = Some(woken);
                return;
            }
            let is_tick = Instant::now() >= next_tick;
            if is_tick {
                next_tick = Instant::now() + TICK;
                ticks += 1;
                host.tick(ticks);
            }
            if is_tick || was_woken {
                host.publish_fleet(&mut statuses);
            }
            host.publish_transcripts(&mut reader, is_tick || was_woken);
        }
    }

    fn peers(&self) -> Vec<Arc<Peer>> {
        self.state.lock().unwrap().peers.clone()
    }

    fn subscribed(&self) -> Vec<(Arc<Peer>, String)> {
        let peers = self.peers().into_iter();
        peers.filter_map(|peer| Some((peer.clone(), peer.sync.lock().unwrap().session.clone()?))).collect()
    }

    fn tick(&self, ticks: u64) {
        let world = self.world();
        if !self.peers().is_empty() {
            self.refresh_adapters(&world);
        }
        self.bridge.retract_resolved(|id| {
            world.session(id).is_some_and(|session| session.status == Some(SessionStatus::WaitingForInput))
        });
        if ticks.is_multiple_of(BRIDGE_TICKS) {
            self.serve_bridge();
        }
        if ticks.is_multiple_of(TAILSCALE_TICKS) {
            self.refresh_tailscale();
        }
        let mut state = self.state.lock().unwrap();
        let mut changed = Self::set_addresses(&mut state);
        if state.view.pairing.as_ref().is_some_and(|pairing| now_ms() >= pairing.expires_at) {
            self.end_pairing(&mut state);
            changed = true;
        }
        // Paired phones learn new addresses, so another network doesn't mean
        // pairing again.
        let candidates = self.candidates(&state);
        if !candidates.is_empty() && candidates != state.published {
            for peer in &state.peers {
                let _ = peer.link.send(&json!({"addressUpdate": {"candidates": candidates}}));
            }
            state.published = candidates;
            self.refresh_link(&mut state);
            changed = true;
        }
        drop(state);
        if changed {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn fleet(&self) -> Value {
        let (world, projects, catalog, bridge_down) = {
            let state = self.state.lock().unwrap();
            (state.world.clone(), state.projects.clone(), state.catalog.clone(), state.view.bridge_error.is_some())
        };
        let entries = self.entries.lock().unwrap().clone();
        let id = self.identity.lock().unwrap().as_ref().map(|identity| identity.0.clone()).unwrap_or_default();
        snapshot::fleet((&id, &self.name), &world.sessions, &projects, &catalog, &self.config.accent, |session| {
            let live = world.live.contains(&session.id);
            let adapter = entries.get(&session.id).filter(|entry| live && entry.agent == session.agent).map(|entry| &entry.adapter);
            let mut cards: Vec<Card> = adapter.map(|adapter| adapter.pending()).unwrap_or_default();
            cards.extend(self.bridge.pending(&session.id));
            Context {
                live,
                diff: world.diffs.get(&session.id).copied(),
                handoff: world.handoff_targets(session),
                cards,
                suppress_fallback: adapter.is_some_and(|adapter| adapter.suppresses_fallback()),
                relay_unavailable: session.agent == AgentKind::ClaudeCode && bridge_down,
            }
        })
    }

    fn publish_fleet(&self, statuses: &mut HashMap<String, Value>) {
        let peers = self.peers();
        let fleet = Arc::new(self.fleet());
        let attention = self.attention(&fleet, statuses);
        for peer in peers {
            let mut sync = peer.sync.lock().unwrap();
            let (message, revision) = match &sync.fleet {
                Some(old) if **old == *fleet => continue,
                Some(old) => {
                    let delta = snapshot::fleet_delta(old, &fleet, sync.fleet_revision);
                    (json!({"fleetDelta": {"_0": delta}}), sync.fleet_revision + 1)
                }
                None => (json!({"fleet": {"_0": *fleet}}), 0),
            };
            if peer.link.send(&message).is_ok() {
                (sync.fleet, sync.fleet_revision) = (Some(fleet.clone()), revision);
            }
        }
        if self.is_away() {
            for (peer, event) in self.peers().iter().flat_map(|peer| attention.iter().map(move |event| (peer, event))) {
                let _ = peer.link.send(event);
            }
        }
    }

    /// Sessions that started needing someone since the last look.
    fn attention(&self, fleet: &Value, statuses: &mut HashMap<String, Value>) -> Vec<Value> {
        let previous = std::mem::take(statuses);
        let mut events = Vec::new();
        for session in list(&fleet["sessions"]) {
            let (id, status) = (session["id"].as_str().unwrap_or_default(), &session["status"]);
            statuses.insert(id.into(), status.clone());
            let fallback = match status.as_str() {
                Some("waitingForInput") => "Needs your input",
                Some("readyForReview") => "Ready for review",
                Some("crashed") => "Session crashed",
                _ => continue,
            };
            if previous.get(id).is_none_or(|old| old == status) {
                continue;
            }
            let cards = list(&fleet["pending"]).chunks_exact(2).find(|pair| pair[0] == session["id"]).map(|pair| &pair[1]);
            let permission = cards.and_then(|cards| list(cards).iter().find(|card| card["kind"]["permission"].is_object()));
            events.push(json!({"attention": {"_0": crate::model::object(json!({
                "sessionID": id, "title": session["title"], "status": status,
                "summary": session["attentionSummary"].as_str().unwrap_or(fallback),
                "permissionID": permission.map(|card| &card["id"]),
            }))}}));
        }
        events
    }

    fn transcript(&self, session: &CoreSessionRecord, reader: &mut TranscriptReader) -> Transcript {
        let entry = self.entries.lock().unwrap().get(&session.id).filter(|entry| entry.agent == session.agent).cloned();
        let live = entry.map(|entry| entry.adapter.live());
        if session.agent == AgentKind::OpenCode {
            // With a descriptor its server is only still starting.
            return live.unwrap_or_else(|| match RuntimeDescriptor::read(&session.id, &self.config.support) {
                Some(_) => Transcript::default(),
                None => Transcript::unavailable("This conversation can't be read. Restart the session to follow it on your iPhone."),
            });
        }
        let mut transcript = reader.read(session);
        if let Some(live) = live {
            transcript.events.extend(live.events);
            (transcript.streaming, transcript.retry) = (live.streaming, live.retry);
        }
        transcript
    }

    fn publish_transcripts(&self, reader: &mut TranscriptReader, everything: bool) {
        let subscribed = self.subscribed();
        reader.retain(|id| subscribed.iter().any(|(_, open)| open.eq_ignore_ascii_case(id)));
        if subscribed.is_empty() {
            return;
        }
        let world = self.world();
        for (peer, id) in subscribed {
            let Some(session) = world.session(&id) else { continue };
            if !everything && !reader.has_changed(&session.id) {
                continue;
            }
            let transcript = self.transcript(session, reader);
            let mut sync = peer.sync.lock().unwrap();
            if sync.session.as_ref() == Some(&id) {
                send_transcript(&peer.link, &mut sync, &session.id, transcript);
            }
        }
    }
}

fn send_transcript(link: &Link, sync: &mut Sent, session: &str, transcript: Transcript) {
    if sync.transcript.as_ref() == Some(&transcript) || sync.unsendable.as_ref() == Some(&transcript) {
        return;
    }
    let revision = sync.transcript_revision + 1;
    let snapshot = |transcript: &Transcript| {
        json!({"transcriptSnapshot": {"sessionID": session, "revision": revision, "_2": transcript.snapshot()}})
    };
    let delta = sync.transcript.as_ref().and_then(|old| transcript.delta(old, sync.transcript_revision));
    let message = match delta {
        Some(delta) => json!({"transcriptDelta": {"sessionID": session, "_1": delta}}),
        None => snapshot(&transcript),
    };
    let sent = match link.send(&message) {
        Err(SendError::TooLarge) => {
            let notice = Transcript::unavailable("This transcript is too large to send in one update. Open it on the computer.");
            sync.unsendable = Some(transcript);
            link.send(&snapshot(&notice)).is_ok().then_some(notice)
        }
        Err(SendError::Closed) => None,
        Ok(()) => {
            sync.unsendable = None;
            Some(transcript)
        }
    };
    if sent.is_some() {
        (sync.transcript, sync.transcript_revision) = (sent, revision);
    }
}

impl Entry {
    fn run<T>(&self, call: impl FnOnce(&dyn Adapter) -> Result<T, String>) -> Result<T, String> {
        let _one_at_a_time = self.operation.lock().unwrap();
        call(&*self.adapter)
    }
}

fn failure(message: &str) -> Value {
    json!({"failure": {"message": message}})
}

fn respond_to(link: &Link, id: u64, response: Value) {
    if let Err(SendError::TooLarge) = link.send(&json!({"response": {"id": id, "_1": response}})) {
        let message = "This change is too large to send to the iPhone in one piece. Open it on the computer.";
        let _ = link.send(&json!({"response": {"id": id, "_1": failure(message)}}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::tests::dial;
    use crate::transport::tests::Phone;
    use base64::engine::general_purpose::STANDARD;
    use std::io::Write;

    const ID: &str = "abcdef12-0000-4000-8000-00000000000f";

    fn until(what: &str, check: impl Fn() -> bool) {
        let start = Instant::now();
        while !check() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn connect(host: &Host, device: &SigningKey, pair: bool) -> Option<Phone> {
        let Status::Listening(port) = host.view().status else { panic!("{:?}", host.view().status) };
        let mac_id = host.identity.lock().unwrap().clone().unwrap().0;
        let secret = pair.then(|| {
            host.begin_pairing();
            let link = host.view().pairing.unwrap().link;
            let payload = URL_SAFE_NO_PAD.decode(link.strip_prefix("flotilla://pair?p=").unwrap()).unwrap();
            let payload: Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(payload["macID"], mac_id.as_str());
            STANDARD.decode(payload["secret"].as_str().unwrap()).unwrap()
        });
        let (hello, open) = dial(&mac_id, device, secret.as_deref());
        Phone::connect(port, hello, open)
    }

    #[test]
    fn a_phone_pairs_follows_and_controls_sessions_until_it_is_removed() {
        // Short, because a Unix socket lives in it.
        let support = PathBuf::from(format!("/tmp/fch-{}", std::process::id()));
        std::fs::create_dir_all(&support).unwrap();
        let file = support.join("conversation.jsonl");
        let say = |text: &str| {
            let record = json!({"type": "assistant", "timestamp": "2026-01-01T00:00:00.000Z", "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}});
            let mut open = std::fs::OpenOptions::new().create(true).append(true).open(&file).unwrap();
            writeln!(open, "{record}").unwrap();
        };
        say("one");
        let (did, done) = mpsc::channel();
        let did = Mutex::new(did);
        let config = Config {
            support: support.clone(),
            home: support.clone(),
            tmux: TmuxConfig {
                socket_name: "none".into(),
                support_dir: support.to_string_lossy().into(),
                lifetime: flotilla_core::runtime::tmux::TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: None,
            },
            tmux_executable: "/nonexistent".into(),
            accent: "#123456".into(),
            runtimes: Arc::default(),
            perform: Box::new(move |action| {
                let created = matches!(action, Action::Create(_));
                did.lock().unwrap().send(action).unwrap();
                Ok(created.then(|| ID.into()))
            }),
        };
        let runtimes = config.runtimes.clone();
        let host = Host::new(config);
        assert!(!host.is_enabled(), "the link must be off until someone turns it on");
        let mut session = crate::snapshot::tests::session(ID, AgentKind::ClaudeCode);
        session.native_transcript_path = Some(file.to_string_lossy().into());
        session.working_directory = support.to_string_lossy().into();
        host.update(|world| {
            world.sessions = vec![session];
            world.agents = vec![AgentKind::ClaudeCode, AgentKind::CodexCli];
        });
        host.set_enabled(true);
        assert!(runtimes.load(Ordering::Acquire));

        let device = SigningKey::from_bytes(&random32());
        assert!(connect(&host, &device, false).is_none(), "a stranger must not resume");
        let mut phone = connect(&host, &device, true).unwrap();
        let fleet = phone.next("fleet");
        assert_eq!(fleet["_0"]["sessions"][0]["handoffTargets"], json!(["codexCLI"]));
        until("paired", || host.view().recently_paired.is_some());
        assert!(host.view().pairing.is_none(), "a code works once");

        let upper = ID.to_uppercase();
        phone.send(json!({"subscribe": {"sessionID": upper}}));
        let snapshot = phone.next("transcriptSnapshot");
        assert_eq!((&snapshot["revision"], &snapshot["_2"]["events"][0]["id"]), (&json!(1), &json!("0:0")));
        say("two");
        let delta = phone.next("transcriptDelta");
        assert_eq!((&delta["_1"]["retainCount"], &delta["_1"]["events"][0]["id"]), (&json!(1), &json!("1:0")));

        host.update(|world| world.sessions[0].status = Some(SessionStatus::WaitingForInput));
        host.set_active(false);
        let delta = phone.next("fleetDelta");
        assert_eq!(delta["_0"]["changed"][0]["status"], "waitingForInput");

        let mut ask = |id: u64, request: Value| {
            phone.send(json!({"request": {"id": id, "_1": request}}));
            let response = phone.next("response");
            assert_eq!(response["id"], id);
            response["_1"].clone()
        };
        let new = json!({"goal": "Fix it", "agent": "claudeCode", "model": "", "initialMode": "act", "createWorktree": true, "fetchFirst": false});
        assert_eq!(ask(1, json!({"createSession": {"_0": new}})), json!({"created": {"sessionID": ID}}));
        let Action::Create(input) = done.try_recv().unwrap() else { panic!() };
        assert_eq!((input.title.as_str(), input.use_new_worktree), ("Fix it", false));
        assert_eq!(ask(2, json!({"handoff": {"sessionID": upper, "_1": {"agent": "codexCLI"}}})), json!({"ok": {}}));
        assert!(matches!(done.try_recv().unwrap(), Action::Handoff { id, agent: AgentKind::CodexCli } if id == ID));
        assert!(ask(3, json!({"handoff": {"sessionID": upper, "_1": {"agent": "pi"}}}))["failure"].is_object());
        assert!(ask(4, json!({"stop": {"sessionID": upper}}))["failure"].is_object());
        assert!(ask(5, json!({"file": {"sessionID": upper, "path": "conversation.jsonl"}}))["file"]["contents"].is_string());
        assert_eq!(ask(6, json!({"file": {"sessionID": upper, "path": "Companion/../../../etc/hosts"}})), json!({"file": {}}));

        // Off and on again: the same phone comes back without a new code.
        host.set_enabled(false);
        assert!(!runtimes.load(Ordering::Acquire));
        assert!(phone.is_closed());
        host.set_enabled(true);
        let mut phone = connect(&host, &device, false).unwrap();
        phone.next("fleet");
        until("connected", || host.view().connected.contains("D"));
        host.revoke("D");
        assert!(phone.is_closed());
        assert!(connect(&host, &device, false).is_none(), "a removed phone must not come back");
        host.set_enabled(false);
        std::fs::remove_dir_all(support).unwrap();
    }
}
