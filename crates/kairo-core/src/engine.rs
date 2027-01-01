//! The client and supervisor of `kairo-engine` (architecture section 2).
//!
//! [`EngineHandle`] keeps the intended state of every surface, answers each
//! push from it at once, and forwards accepted commands to the engine. A
//! supervisor thread launches the engine, checks it with heartbeats, and
//! relaunches it after a crash or hang with every surface's state replayed,
//! within the failure budget of `ManagedWindow.allowFailure`: three
//! unplanned relaunches per rolling minute, then it stops trying.

use interprocess::local_socket::{GenericNamespaced, Stream, ToNsName, prelude::*};
use kairo_engine_proto::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::{Notify, broadcast, oneshot, watch};

/// Automatic relaunches after a crash or hang allowed per `FAILURE_WINDOW`.
pub const MAX_FAILURES: usize = 3;
pub const FAILURE_WINDOW: Duration = Duration::from_secs(60);
/// Longest a page turn waits for its own frame (`PAINT_WAIT_MS`).
pub const PAINT_WAIT: Duration = Duration::from_millis(400);
/// Longest a query waits for the engine's answer.
pub const QUERY_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub binary: PathBuf,
    /// How long the engine holds its picture once this process is gone.
    pub grace: Duration,
    pub heartbeat_every: Duration,
    /// No answer to heartbeats for this long counts as a hang.
    pub heartbeat_timeout: Duration,
    /// From launch to a completed handshake.
    pub connect_timeout: Duration,
    /// How long the binary may fail to start (a build replacing it) before
    /// that counts as a failure.
    pub launch_retry: Duration,
}

impl EngineOptions {
    pub fn new(binary: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            grace: Duration::from_secs(10),
            heartbeat_every: Duration::from_secs(1),
            heartbeat_timeout: Duration::from_secs(3),
            connect_timeout: Duration::from_secs(5),
            launch_retry: Duration::from_secs(30),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineStatus {
    Starting,
    Running {
        pid: u32,
    },
    /// Between a failure and the next launch.
    Restarting {
        reason: String,
    },
    /// The failure budget is spent; no further relaunches.
    Failed {
        reason: String,
    },
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EngineEvent {
    /// The engine is up and every surface's state has been replayed into it.
    Launched {
        pid: u32,
        relaunch: bool,
    },
    /// The engine went away. `planned` relaunches never count as failures.
    Lost {
        reason: String,
        planned: bool,
    },
    Engine(Event),
}

/// The result of [`EngineHandle::command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// What `ProgramSurface` would have returned. A refused command is not sent.
    pub accepted: bool,
    pub seq: u64,
}

/// `allowFailure`.
#[derive(Default, Debug)]
pub struct FailureBudget {
    failures: Vec<Instant>,
}

impl FailureBudget {
    /// Records a failure at `now`. True while under the budget.
    pub fn allow(&mut self, now: Instant) -> bool {
        self.failures
            .retain(|at| now.saturating_duration_since(*at) < FAILURE_WINDOW);
        if self.failures.len() >= MAX_FAILURES {
            return false;
        }
        self.failures.push(now);
        true
    }
}

struct ClientSurface {
    state: SurfaceState,
    /// What the engine last said about the sink.
    status: Option<SurfaceStatus>,
}

#[derive(Default)]
struct Mirror {
    surfaces: Vec<ClientSurface>,
    next_seq: u64,
    displays: Vec<DisplayInfo>,
    control_display: Option<Option<u64>>,
    /// The commands' wire, while an engine is connected.
    link: Option<mpsc::Sender<ToEngine>>,
}

impl Mirror {
    fn surface(&self, output: &str) -> Option<&ClientSurface> {
        self.surfaces.iter().find(|s| s.state.spec.output == output)
    }

    fn send(&mut self, message: ToEngine) {
        if let Some(link) = &self.link
            && link.send(message).is_err()
        {
            self.link = None;
        }
    }
}

struct Inner {
    options: EngineOptions,
    mirror: Mutex<Mirror>,
    status: watch::Sender<EngineStatus>,
    events: broadcast::Sender<EngineEvent>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    pings: Mutex<HashMap<u64, oneshot::Sender<()>>>,
    committed: Mutex<HashMap<String, u64>>,
    frame: Notify,
    next_id: AtomicU64,
    last_pong: Mutex<Instant>,
    stopping: AtomicBool,
    restart: AtomicBool,
    child: Mutex<Option<u32>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding one of these leaves plain data; keep going.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The engine, from `kairo`'s side. Cheap to clone.
#[derive(Clone)]
pub struct EngineHandle {
    inner: Arc<Inner>,
    supervisor: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl EngineHandle {
    /// Starts supervising a new engine process.
    pub fn spawn(options: EngineOptions) -> Self {
        let handle = Self::new(options);
        handle.start();
        handle
    }

    /// Build the command mirror before launch. Application startup calls
    /// `start` at the NDI step, after local services have opened.
    pub fn new(options: EngineOptions) -> Self {
        let (status, _) = watch::channel(EngineStatus::Starting);
        let (events, _) = broadcast::channel(256);
        let inner = Arc::new(Inner {
            options,
            mirror: Mutex::new(Mirror::default()),
            status,
            events,
            pending: Mutex::new(HashMap::new()),
            pings: Mutex::new(HashMap::new()),
            committed: Mutex::new(HashMap::new()),
            frame: Notify::new(),
            next_id: AtomicU64::new(1),
            last_pong: Mutex::new(Instant::now()),
            stopping: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            child: Mutex::new(None),
        });
        Self {
            inner,
            supervisor: Arc::new(Mutex::new(None)),
        }
    }

    /// Begin supervision once. A handle shut down before launch stays stopped.
    pub fn start(&self) {
        let mut supervisor = lock(&self.supervisor);
        if supervisor.is_some() || self.inner.stopping.load(Ordering::Acquire) {
            return;
        }
        let inner = self.inner.clone();
        *supervisor = Some(
            std::thread::Builder::new()
                .name("engine-supervisor".into())
                .spawn(move || supervise(inner))
                .expect("spawn the engine supervisor"),
        );
    }

    pub fn status(&self) -> EngineStatus {
        self.inner.status.borrow().clone()
    }

    pub fn watch_status(&self) -> watch::Receiver<EngineStatus> {
        self.inner.status.subscribe()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    /// The engine's process id while it runs.
    pub fn pid(&self) -> Option<u32> {
        *lock(&self.inner.child)
    }

    fn failed(&self) -> bool {
        matches!(
            *self.inner.status.borrow(),
            EngineStatus::Failed { .. } | EngineStatus::Stopped
        )
    }

    /// Applies `command` to the intended state and, if accepted, sends it.
    /// While the engine is relaunching, accepted commands reach it through
    /// the replay instead.
    pub fn command(&self, command: Command) -> Sent {
        let failed = self.failed();
        let mut mirror = lock(&self.inner.mirror);
        mirror.next_seq += 1;
        let seq = mirror.next_seq;
        let accepted = match &command {
            Command::Shutdown => true,
            Command::StageTransport { output, .. } => {
                mirror.link.is_some() && mirror.surface(output).is_some_and(takes_transport)
            }
            Command::ControlDisplay { native_id } => {
                mirror.control_display = Some(*native_id);
                true
            }
            Command::IdentifyDisplays
            | Command::RefreshVideoDevices
            | Command::DisplayTestPattern { .. }
            | Command::StartCapture { .. }
            | Command::StopCapture => true,
            Command::RetainSurfaces { outputs } => {
                mirror
                    .surfaces
                    .retain(|s| outputs.contains(&s.state.spec.output));
                true
            }
            Command::OpenSurface(spec) => {
                match mirror
                    .surfaces
                    .iter_mut()
                    .find(|s| s.state.spec.output == spec.output)
                {
                    Some(surface) => {
                        surface.state.apply(&command, true);
                    }
                    None => mirror.surfaces.push(ClientSurface {
                        state: SurfaceState::new(spec.clone()),
                        status: None,
                    }),
                }
                true
            }
            Command::CloseSurface {
                output,
                destroy: true,
            } => {
                mirror.surfaces.retain(|s| &s.state.spec.output != output);
                true
            }
            _ => {
                let output = command.output().expect("surface command");
                match mirror
                    .surfaces
                    .iter_mut()
                    .find(|s| s.state.spec.output == output)
                {
                    Some(surface) => {
                        let available = !failed && surface_composes(surface);
                        surface.state.apply(&command, available)
                    }
                    None => false,
                }
            }
        };
        if accepted {
            mirror.send(ToEngine::Command { seq, command });
        }
        Sent { accepted, seq }
    }

    /// The engine draws `output`'s program: its sink takes pushes, or it is
    /// a card, feed or server that is missing, which the engine still
    /// composes offscreen for the operator's monitor (`compose_without_sink`).
    pub fn composes(&self, output: &str) -> bool {
        if self.is_available(output) {
            return true;
        }
        if self.failed() || !self.running() {
            return false;
        }
        lock(&self.inner.mirror)
            .surface(output)
            .is_some_and(surface_composes)
    }

    /// Whether `output` has a surface that takes pushes now.
    pub fn is_available(&self, output: &str) -> bool {
        if self.failed() {
            return false;
        }
        let mirror = lock(&self.inner.mirror);
        mirror
            .surface(output)
            .is_some_and(|s| !s.state.parked && sink_available(s.status.as_ref()))
    }

    /// Why `output` cannot take a push, or `None` when it can.
    pub fn unavailable_reason(&self, output: &str) -> Option<String> {
        match &*self.inner.status.borrow() {
            EngineStatus::Failed { .. } => return Some("Output engine stopped".into()),
            EngineStatus::Stopped => return Some("Output engine is not running".into()),
            _ => {}
        }
        let mirror = lock(&self.inner.mirror);
        let Some(surface) = mirror.surface(output) else {
            return Some("Display not connected".into());
        };
        if surface.state.parked {
            return Some("Display not connected".into());
        }
        match &surface.status {
            Some(SurfaceStatus::Parked { reason } | SurfaceStatus::Unavailable { reason }) => {
                Some(reason.clone())
            }
            Some(SurfaceStatus::Ready) | None => None,
        }
    }

    pub fn surface_state(&self, output: &str) -> Option<SurfaceState> {
        lock(&self.inner.mirror)
            .surface(output)
            .map(|s| s.state.clone())
    }

    pub fn surface_status(&self, output: &str) -> Option<SurfaceStatus> {
        lock(&self.inner.mirror)
            .surface(output)
            .and_then(|s| s.status.clone())
    }

    /// Every surface id, in the order they were opened.
    pub fn surfaces(&self) -> Vec<String> {
        lock(&self.inner.mirror)
            .surfaces
            .iter()
            .map(|s| s.state.spec.output.clone())
            .collect()
    }

    pub fn identify_displays(&self) -> bool {
        matches!(self.status(), EngineStatus::Running { .. })
            && !self.displays().is_empty()
            && self.command(Command::IdentifyDisplays).accepted
    }

    pub fn show_display_test_pattern(
        &self,
        input: &kairo_domain::overlay::TestPatternInput,
    ) -> bool {
        use kairo_domain::{
            displays::{Dimensions, OUTPUT_ASPECTS, frame_height_for},
            overlay::OutputAspect,
        };
        if !matches!(self.status(), EngineStatus::Running { .. })
            || !input.display_id.is_finite()
            || input.display_id.fract() != 0.
            || input.name.len() > 1024
        {
            return false;
        }
        let Some(display) = self
            .displays()
            .into_iter()
            .find(|d| d.id as f64 == input.display_id)
        else {
            return false;
        };
        let (width, height) = display.logical_size();
        let custom = Dimensions {
            width: input.custom_aspect.width,
            height: input.custom_aspect.height,
        };
        let frame_height = frame_height_for(
            Dimensions {
                width: width as f64,
                height: height as f64,
            },
            input.aspect,
            Some(custom),
        ) as u32;
        let shape = match input.aspect {
            OutputAspect::Custom => format!(
                "{}:{}",
                kairo_domain::js::number_to_string(custom.width),
                kairo_domain::js::number_to_string(custom.height)
            ),
            OutputAspect::Fill => "Matches the display".into(),
            aspect => OUTPUT_ASPECTS
                .iter()
                .find(|a| a.value == aspect)
                .map_or("16:9", |a| a.label.split(" — ").next().unwrap_or("16:9"))
                .into(),
        };
        self.command(Command::DisplayTestPattern {
            display: display.id,
            name: input.name.clone(),
            shape,
            frame_height,
        })
        .accepted
    }

    pub fn report_control_display(&self, native_id: Option<u64>) {
        if lock(&self.inner.mirror).control_display != Some(native_id) {
            self.command(Command::ControlDisplay { native_id });
        }
    }

    pub fn displays(&self) -> Vec<DisplayInfo> {
        lock(&self.inner.mirror).displays.clone()
    }

    /// Asks the engine; `None` when it is not running or does not answer.
    pub async fn query(&self, query: Query) -> Option<Reply> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.inner.pending).insert(id, tx);
        {
            let mut mirror = lock(&self.inner.mirror);
            if mirror.link.is_none() {
                lock(&self.inner.pending).remove(&id);
                return None;
            }
            mirror.send(ToEngine::Query { id, query });
        }
        let reply = tokio::time::timeout(QUERY_TIMEOUT, rx).await.ok()?.ok();
        lock(&self.inner.pending).remove(&id);
        reply
    }

    /// One heartbeat round trip through the engine's main loop.
    pub async fn ping(&self) -> Option<Duration> {
        let nonce = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.inner.pings).insert(nonce, tx);
        let start = Instant::now();
        {
            let mut mirror = lock(&self.inner.mirror);
            if mirror.link.is_none() {
                lock(&self.inner.pings).remove(&nonce);
                return None;
            }
            mirror.send(ToEngine::Ping { nonce });
        }
        let answered = tokio::time::timeout(QUERY_TIMEOUT, rx).await;
        lock(&self.inner.pings).remove(&nonce);
        matches!(answered, Ok(Ok(()))).then(|| start.elapsed())
    }

    /// Waits until `output` has shown a frame carrying command `seq`, or
    /// `timeout` passes (`nextPaint`). True when the frame arrived.
    pub async fn wait_frame(&self, output: &str, seq: u64, timeout: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let notified = self.inner.frame.notified();
            if lock(&self.inner.committed)
                .get(output)
                .is_some_and(|committed| *committed >= seq)
            {
                return true;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return false;
            }
        }
    }

    /// A planned relaunch: it replays state and never counts as a failure.
    pub fn restart(&self) {
        self.inner.restart.store(true, Ordering::SeqCst);
    }

    /// Closes every output and stops the engine. Blocks until it has exited.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        if let Some(supervisor) = lock(&self.supervisor).take() {
            let _ = supervisor.join();
        }
    }
}

fn sink_available(status: Option<&SurfaceStatus>) -> bool {
    matches!(status, None | Some(SurfaceStatus::Ready))
}

/// Play, pause and the rest reach a surface showing a teleprompter: a stage
/// display in prompter mode, or a prompter over an audience screen, as the
/// engine itself accepts them (`SurfaceState::apply`). Checking the stage
/// alone dropped every transport for an audience screen, so its prompter
/// never scrolled.
fn takes_transport(surface: &ClientSurface) -> bool {
    !surface.state.parked
        && surface_composes(surface)
        && (surface.state.stage.is_some() || surface.state.prompter.is_some())
}

/// The engine draws this surface's program: its sink runs, or it is a card,
/// NDI feed or Syphon server that cannot run, composed offscreen for the
/// operator's monitor.
fn surface_composes(surface: &ClientSurface) -> bool {
    sink_available(surface.status.as_ref())
        || (!surface.state.parked
            && matches!(
                surface.state.spec.sink,
                SinkSpec::Device { .. } | SinkSpec::Ndi { .. } | SinkSpec::Syphon { .. }
            )
            && matches!(surface.status, Some(SurfaceStatus::Unavailable { .. })))
}

// ─── Supervision ─────────────────────────────────────────────────────────────

enum Exit {
    /// Stop requested; do not relaunch.
    Stopped,
    /// `restart()`: relaunch without spending the budget.
    Planned,
    Failure(String),
}

fn supervise(inner: Arc<Inner>) {
    let mut budget = FailureBudget::default();
    let mut launches = 0u32;
    // When start failures began, and how many there have been since.
    let mut launch_retry: Option<(Instant, u32)> = None;
    loop {
        if inner.stopping.load(Ordering::SeqCst) {
            break;
        }
        let exit = match launch(&inner) {
            Ok(mut running) => {
                launch_retry = None;
                launches += 1;
                let pid = running.child.id();
                inner.status.send_replace(EngineStatus::Running { pid });
                let _ = inner.events.send(EngineEvent::Launched {
                    pid,
                    relaunch: launches > 1,
                });
                tracing::info!(pid, relaunch = launches > 1, "output engine running");
                let exit = run(&inner, &mut running);
                running.finish(&inner);
                exit
            }
            Err(reason) => {
                // The binary can be missing for a moment while a build
                // replaces it: try again for a while before it counts as
                // a crash, so that moment cannot spend the whole budget.
                // Only a binary that could not be spawned: an engine that
                // ran and exited (no window system, a bad handshake) fails
                // at once, as before.
                let spawn = format!("cannot start {}:", inner.options.binary.display());
                if reason.starts_with(&spawn) && retry_launch(&inner, &mut launch_retry) {
                    tracing::warn!("output engine did not start, trying again: {reason}");
                    continue;
                }
                Exit::Failure(reason)
            }
        };
        match exit {
            Exit::Stopped => break,
            Exit::Planned => {
                tracing::info!("output engine restarting (planned)");
                let _ = inner.events.send(EngineEvent::Lost {
                    reason: "restart".into(),
                    planned: true,
                });
                inner.status.send_replace(EngineStatus::Restarting {
                    reason: "restart".into(),
                });
            }
            Exit::Failure(reason) => {
                tracing::error!("output engine failed: {reason}");
                let _ = inner.events.send(EngineEvent::Lost {
                    reason: reason.clone(),
                    planned: false,
                });
                if !budget.allow(Instant::now()) {
                    tracing::error!(
                        "output engine keeps failing — not relaunching again ({reason})"
                    );
                    inner.status.send_replace(EngineStatus::Failed { reason });
                    return;
                }
                inner
                    .status
                    .send_replace(EngineStatus::Restarting { reason });
            }
        }
    }
    inner.status.send_replace(EngineStatus::Stopped);
}

/// After a start failure: waits, backing off from 250 ms to 4 s, and is
/// true while still inside `EngineOptions::launch_retry` since the first
/// one. False when stopping or the window has passed; it stays passed
/// until a launch succeeds.
fn retry_launch(inner: &Inner, retry: &mut Option<(Instant, u32)>) -> bool {
    let (since, tries) = retry.get_or_insert((Instant::now(), 0));
    if since.elapsed() >= inner.options.launch_retry {
        return false;
    }
    let wait = Duration::from_millis(250 << (*tries).min(4));
    *tries += 1;
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if inner.stopping.load(Ordering::SeqCst) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    !inner.stopping.load(Ordering::SeqCst)
}

struct Running {
    child: Child,
    reader: JoinHandle<()>,
    reader_done: Arc<AtomicBool>,
}

impl Running {
    /// Drops the link and fails everything waiting on this engine.
    fn finish(mut self, inner: &Inner) {
        lock(&inner.mirror).link = None;
        *lock(&inner.child) = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = self.reader.join();
        lock(&inner.pending).clear();
        lock(&inner.pings).clear();
    }
}

fn random_hex() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn launch(inner: &Arc<Inner>) -> Result<Running, String> {
    let options = &inner.options;
    let socket = format!("kairo-engine-{}.sock", random_hex());
    let token = format!("{}{}", random_hex(), random_hex());
    let mut command = Process::new(&options.binary);
    command
        .args(["--socket", &socket, "--grace-ms"])
        .arg(options.grace.as_millis().to_string())
        .env(TOKEN_ENV, &token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: never a terminal for the engine, whatever its build.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", options.binary.display()))?;
    if let Some(stderr) = child.stderr.take() {
        let pid = child.id();
        let _ = std::thread::Builder::new()
            .name("engine-log".into())
            .spawn(move || forward_log(pid, stderr));
    }
    match connect(inner, &mut child, &socket, &token) {
        Ok((reader, reader_done)) => Ok(Running {
            child,
            reader,
            reader_done,
        }),
        Err(reason) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(reason)
        }
    }
}

/// Writes the engine's stderr into this process's log at the same level.
fn forward_log(pid: u32, stderr: std::process::ChildStderr) {
    for line in BufReader::new(stderr).lines() {
        let Ok(line) = line else { break };
        let line = line.trim_start();
        let (level, message) = line.split_once(' ').unwrap_or(("INFO", line));
        let message = message.trim_start();
        match level {
            "ERROR" => tracing::error!(target: "kairo_engine", pid, "{message}"),
            "WARN" => tracing::warn!(target: "kairo_engine", pid, "{message}"),
            "DEBUG" | "TRACE" => tracing::debug!(target: "kairo_engine", pid, "{message}"),
            "INFO" => tracing::info!(target: "kairo_engine", pid, "{message}"),
            _ => tracing::info!(target: "kairo_engine", pid, "{line}"),
        }
    }
}

fn connect(
    inner: &Arc<Inner>,
    child: &mut Child,
    socket: &str,
    token: &str,
) -> Result<(JoinHandle<()>, Arc<AtomicBool>), String> {
    let deadline = Instant::now() + inner.options.connect_timeout;
    let name = socket
        .to_ns_name::<GenericNamespaced>()
        .map_err(|e| format!("bad socket name: {e}"))?;
    let stream = loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("engine exited before listening ({status})"));
        }
        if let Ok(stream) = Stream::connect(name.borrow()) {
            break stream;
        }
        if Instant::now() >= deadline {
            return Err("engine did not start listening in time".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let _ = stream.set_recv_timeout(Some(remaining.max(Duration::from_millis(100))));
    write_frame(
        &mut &stream,
        &ToEngine::Hello(Hello {
            protocol: PROTOCOL_VERSION,
            token: token.into(),
        }),
    )
    .map_err(|e| format!("handshake failed: {e}"))?;
    let mut reader = BufReader::new(stream);
    match read_frame::<FromEngine>(&mut reader) {
        Ok(FromEngine::Welcome(welcome)) if welcome.protocol == PROTOCOL_VERSION => {
            tracing::info!(
                "output engine {} handshake, protocol {}",
                welcome.engine_version,
                welcome.protocol
            );
        }
        Ok(FromEngine::Welcome(welcome)) => {
            return Err(format!(
                "protocol version mismatch: engine {}, client {}",
                welcome.protocol, PROTOCOL_VERSION
            ));
        }
        Ok(FromEngine::Rejected { reason }) => {
            return Err(format!("engine refused the handshake: {reason}"));
        }
        Ok(other) => return Err(format!("unexpected first message from engine: {other:?}")),
        Err(error) => return Err(format!("no handshake from engine: {error}")),
    }
    let _ = reader.get_ref().set_recv_timeout(None);

    let stream = Arc::new(reader.into_inner());
    let (tx, rx) = mpsc::channel::<ToEngine>();
    let writer_stream = stream.clone();
    std::thread::Builder::new()
        .name("engine-writer".into())
        .spawn(move || {
            // Ends when the link is dropped or a write fails; the reader
            // and heartbeat notice the dead engine.
            for message in rx {
                if let Err(error) = write_frame(&mut &*writer_stream, &message) {
                    tracing::warn!("write to engine failed: {error}");
                    break;
                }
            }
        })
        .map_err(|e| format!("cannot start the engine writer: {e}"))?;

    let reader_done = Arc::new(AtomicBool::new(false));
    let reader = {
        let inner = inner.clone();
        let done = reader_done.clone();
        std::thread::Builder::new()
            .name("engine-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(&*stream);
                loop {
                    match read_frame::<FromEngine>(&mut reader) {
                        Ok(message) => dispatch(&inner, message),
                        Err(error) => {
                            if error.kind() != std::io::ErrorKind::UnexpectedEof {
                                tracing::error!("engine stream failed: {error}");
                            }
                            break;
                        }
                    }
                }
                done.store(true, Ordering::SeqCst);
            })
            .map_err(|e| format!("cannot start the engine reader: {e}"))?
    };

    *lock(&inner.last_pong) = Instant::now();
    *lock(&inner.child) = Some(child.id());
    // Replay, under the same lock that orders commands, so nothing sent
    // after this point can overtake the state it builds on.
    {
        let mut mirror = lock(&inner.mirror);
        let replay: Vec<Command> = std::iter::once(Command::RetainSurfaces {
            outputs: mirror
                .surfaces
                .iter()
                .map(|s| s.state.spec.output.clone())
                .collect(),
        })
        .chain(
            mirror
                .control_display
                .map(|native_id| Command::ControlDisplay { native_id }),
        )
        .chain(mirror.surfaces.iter().flat_map(|s| s.state.replay()))
        .collect();
        for surface in &mut mirror.surfaces {
            surface.status = None;
        }
        mirror.link = Some(tx);
        for command in replay {
            mirror.next_seq += 1;
            let seq = mirror.next_seq;
            mirror.send(ToEngine::Command { seq, command });
        }
    }
    Ok((reader, reader_done))
}

fn dispatch(inner: &Inner, message: FromEngine) {
    match message {
        FromEngine::Pong { nonce } => {
            *lock(&inner.last_pong) = Instant::now();
            if let Some(waiter) = lock(&inner.pings).remove(&nonce) {
                let _ = waiter.send(());
            }
        }
        FromEngine::Reply { id, reply } => {
            if let Some(waiter) = lock(&inner.pending).remove(&id) {
                let _ = waiter.send(reply);
            }
        }
        FromEngine::Event(event) => {
            match &event {
                Event::SurfaceStatus { output, status } => {
                    let mut mirror = lock(&inner.mirror);
                    if let Some(surface) = mirror
                        .surfaces
                        .iter_mut()
                        .find(|s| &s.state.spec.output == output)
                    {
                        surface.status = Some(status.clone());
                    }
                }
                Event::StagePosition(position) => {
                    // Closing a session clears its link and joins its reader
                    // before a new session can install a link. The actor
                    // receives these notices and Lost in broadcast order.
                    let mut mirror = lock(&inner.mirror);
                    if mirror.link.is_none()
                        || !mirror
                            .surfaces
                            .iter_mut()
                            .find(|surface| surface.state.spec.output == position.output)
                            .is_some_and(|surface| {
                                surface
                                    .state
                                    .checkpoint_stage(position.revision, position.anchor)
                            })
                    {
                        return;
                    }
                }
                Event::Displays(displays) => lock(&inner.mirror).displays = displays.clone(),
                Event::DisplayRebound {
                    output,
                    old_id,
                    new_id,
                    ..
                } => {
                    let mut mirror = lock(&inner.mirror);
                    if let Some(surface) = mirror
                        .surfaces
                        .iter_mut()
                        .find(|s| &s.state.spec.output == output)
                        && let SinkSpec::Display(sink) = &mut surface.state.spec.sink
                        && sink.binding.display_id == Some(*old_id)
                    {
                        sink.binding.display_id = Some(*new_id);
                    }
                }
                Event::FrameCommitted { output, seq } => {
                    let mut committed = lock(&inner.committed);
                    let entry = committed.entry(output.clone()).or_insert(0);
                    *entry = (*entry).max(*seq);
                    drop(committed);
                    inner.frame.notify_waiters();
                }
                Event::Error { output, message } => {
                    tracing::warn!(output = output.as_deref(), "engine: {message}");
                }
                Event::WebNavigated { output, url } => {
                    let mut mirror = lock(&inner.mirror);
                    if let Some(web) = mirror
                        .surfaces
                        .iter_mut()
                        .find(|s| &s.state.spec.output == output)
                        .and_then(|s| s.state.layers.web.as_mut())
                    {
                        web.url = url.clone();
                    }
                }
                Event::PageSwapped { .. }
                | Event::Health(_)
                | Event::Stats(_)
                | Event::VideoDevices(_)
                | Event::Capture(_) => {}
            }
            let _ = inner.events.send(EngineEvent::Engine(event));
        }
        FromEngine::Welcome(_) | FromEngine::Rejected { .. } => {
            tracing::warn!("unexpected handshake message from a connected engine");
        }
    }
}

/// After the supervisor resumes from a gap, how long the engine has to answer
/// again: a machine waking from sleep is also bringing its displays back.
const RESUME_GRACE: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq)]
enum Heartbeat {
    Fine,
    /// The supervisor itself didn't run for this long.
    Suspended(Duration),
    /// No answer for this long.
    Hung(Duration),
}

/// Judges the engine's heartbeat. A gap in the supervisor's own loop longer
/// than the timeout (sleep, hibernation, a starved thread) proves nothing
/// about the engine, so the wait starts over instead of failing it.
fn heartbeat(
    now: Instant,
    last_tick: Instant,
    last_pong: Instant,
    grace_until: Instant,
    timeout: Duration,
) -> Heartbeat {
    let gap = now.saturating_duration_since(last_tick);
    if gap > timeout {
        return Heartbeat::Suspended(gap);
    }
    let silent = now.saturating_duration_since(last_pong);
    if silent > timeout && now >= grace_until {
        return Heartbeat::Hung(silent);
    }
    Heartbeat::Fine
}

/// Watches the running engine until it exits, hangs, or is stopped.
fn run(inner: &Inner, running: &mut Running) -> Exit {
    let options = &inner.options;
    let mut next_ping = Instant::now();
    let mut last_tick = Instant::now();
    let mut grace_until = Instant::now();
    let mut nonce = u64::MAX / 2;
    loop {
        if inner.stopping.load(Ordering::SeqCst) {
            stop(inner, running);
            return Exit::Stopped;
        }
        if inner.restart.swap(false, Ordering::SeqCst) {
            return Exit::Planned;
        }
        match running.child.try_wait() {
            Ok(Some(status)) => return Exit::Failure(format!("engine exited ({status})")),
            Ok(None) => {}
            Err(error) => return Exit::Failure(format!("cannot check the engine: {error}")),
        }
        if running.reader_done.load(Ordering::SeqCst) {
            return Exit::Failure("connection to the engine lost".into());
        }
        let now = Instant::now();
        let last_pong = *lock(&inner.last_pong);
        match heartbeat(
            now,
            last_tick,
            last_pong,
            grace_until,
            options.heartbeat_timeout,
        ) {
            Heartbeat::Fine => {}
            Heartbeat::Suspended(gap) => {
                // The computer slept (Windows' clock counts through sleep) or
                // this thread was starved: no evidence against the engine.
                tracing::info!(
                    ?gap,
                    "engine supervisor resumed after a gap; heartbeat restarted"
                );
                *lock(&inner.last_pong) = now;
                grace_until = now + RESUME_GRACE;
                next_ping = now;
            }
            Heartbeat::Hung(silent) => {
                return Exit::Failure(format!(
                    "engine unresponsive (no heartbeat for {:.1} s)",
                    silent.as_secs_f32()
                ));
            }
        }
        last_tick = now;
        if now >= next_ping {
            nonce += 1;
            lock(&inner.mirror).send(ToEngine::Ping { nonce });
            next_ping = now + options.heartbeat_every;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Asks the engine to close its outputs and exit; kills it after 2 s.
fn stop(inner: &Inner, running: &mut Running) {
    {
        let mut mirror = lock(&inner.mirror);
        mirror.next_seq += 1;
        let seq = mirror.next_seq;
        mirror.send(ToEngine::Command {
            seq,
            command: Command::Shutdown,
        });
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = running.child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    tracing::warn!("output engine did not exit after shutdown; killing it");
}

// ─── The engine as a trait ───────────────────────────────────────────────────

/// A boxed, sendable future, so [`OutputEngine`] stays object safe.
pub type EngineFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// What the surface manager and the orchestrator ask of the engine. The
/// real one is [`EngineHandle`]; tests drive the same code with a fake
/// (`kairo-output`'s `FakeEngine`).
pub trait OutputEngine: Send + Sync + 'static {
    fn command(&self, command: Command) -> Sent;
    fn is_available(&self, output: &str) -> bool;
    /// Draws `output`'s program, sink or not (the monitor reads it).
    fn composes(&self, output: &str) -> bool {
        self.is_available(output)
    }
    fn unavailable_reason(&self, output: &str) -> Option<String>;
    fn surface_state(&self, output: &str) -> Option<SurfaceState>;
    fn surface_status(&self, output: &str) -> Option<SurfaceStatus>;
    fn surfaces(&self) -> Vec<String>;
    fn displays(&self) -> Vec<DisplayInfo>;
    /// The engine is up (`EngineStatus::Running`).
    fn running(&self) -> bool;
    fn subscribe(&self) -> broadcast::Receiver<EngineEvent>;
    fn query(&self, query: Query) -> EngineFuture<'_, Option<Reply>>;
    fn wait_frame<'a>(
        &'a self,
        output: &'a str,
        seq: u64,
        timeout: Duration,
    ) -> EngineFuture<'a, bool>;
    fn identify_displays(&self) -> bool;
    fn show_display_test_pattern(&self, input: &kairo_domain::overlay::TestPatternInput) -> bool;
}

impl OutputEngine for EngineHandle {
    fn command(&self, command: Command) -> Sent {
        EngineHandle::command(self, command)
    }
    fn is_available(&self, output: &str) -> bool {
        EngineHandle::is_available(self, output)
    }
    fn composes(&self, output: &str) -> bool {
        EngineHandle::composes(self, output)
    }
    fn unavailable_reason(&self, output: &str) -> Option<String> {
        EngineHandle::unavailable_reason(self, output)
    }
    fn surface_state(&self, output: &str) -> Option<SurfaceState> {
        EngineHandle::surface_state(self, output)
    }
    fn surface_status(&self, output: &str) -> Option<SurfaceStatus> {
        EngineHandle::surface_status(self, output)
    }
    fn surfaces(&self) -> Vec<String> {
        EngineHandle::surfaces(self)
    }
    fn displays(&self) -> Vec<DisplayInfo> {
        EngineHandle::displays(self)
    }
    fn running(&self) -> bool {
        matches!(self.status(), EngineStatus::Running { .. })
    }
    fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        EngineHandle::subscribe(self)
    }
    fn query(&self, query: Query) -> EngineFuture<'_, Option<Reply>> {
        Box::pin(EngineHandle::query(self, query))
    }
    fn wait_frame<'a>(
        &'a self,
        output: &'a str,
        seq: u64,
        timeout: Duration,
    ) -> EngineFuture<'a, bool> {
        Box::pin(EngineHandle::wait_frame(self, output, seq, timeout))
    }
    fn identify_displays(&self) -> bool {
        EngineHandle::identify_displays(self)
    }
    fn show_display_test_pattern(&self, input: &kairo_domain::overlay::TestPatternInput) -> bool {
        EngineHandle::show_display_test_pattern(self, input)
    }
}

impl<T: OutputEngine + ?Sized> OutputEngine for Arc<T> {
    fn command(&self, command: Command) -> Sent {
        (**self).command(command)
    }
    fn is_available(&self, output: &str) -> bool {
        (**self).is_available(output)
    }
    fn composes(&self, output: &str) -> bool {
        (**self).composes(output)
    }
    fn unavailable_reason(&self, output: &str) -> Option<String> {
        (**self).unavailable_reason(output)
    }
    fn surface_state(&self, output: &str) -> Option<SurfaceState> {
        (**self).surface_state(output)
    }
    fn surface_status(&self, output: &str) -> Option<SurfaceStatus> {
        (**self).surface_status(output)
    }
    fn surfaces(&self) -> Vec<String> {
        (**self).surfaces()
    }
    fn displays(&self) -> Vec<DisplayInfo> {
        (**self).displays()
    }
    fn running(&self) -> bool {
        (**self).running()
    }
    fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        (**self).subscribe()
    }
    fn query(&self, query: Query) -> EngineFuture<'_, Option<Reply>> {
        (**self).query(query)
    }
    fn wait_frame<'a>(
        &'a self,
        output: &'a str,
        seq: u64,
        timeout: Duration,
    ) -> EngineFuture<'a, bool> {
        (**self).wait_frame(output, seq, timeout)
    }
    fn identify_displays(&self) -> bool {
        (**self).identify_displays()
    }
    fn show_display_test_pattern(&self, input: &kairo_domain::overlay::TestPatternInput) -> bool {
        (**self).show_display_test_pattern(input)
    }
}

#[cfg(test)]
mod heartbeat_tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(3);

    #[test]
    fn a_silent_engine_hangs_only_while_the_supervisor_kept_running() {
        let start = Instant::now();
        let now = start + Duration::from_secs(5);
        let tick = now - Duration::from_millis(20);
        assert_eq!(
            heartbeat(now, tick, start, start, TIMEOUT),
            Heartbeat::Hung(Duration::from_secs(5))
        );
        assert_eq!(
            heartbeat(now, tick, now - Duration::from_secs(1), start, TIMEOUT),
            Heartbeat::Fine
        );
    }

    #[test]
    fn sleeping_through_the_timeout_restarts_the_wait() {
        // Windows' clock counts through sleep: an hour passes between two
        // ticks, and the engine is not to blame for the silence.
        let start = Instant::now();
        let now = start + Duration::from_secs(3600);
        assert_eq!(
            heartbeat(now, start, start, start, TIMEOUT),
            Heartbeat::Suspended(Duration::from_secs(3600))
        );
    }

    #[test]
    fn after_waking_the_engine_gets_the_grace_period() {
        let woke = Instant::now();
        let grace = woke + RESUME_GRACE;
        let tick = |t: Instant| t - Duration::from_millis(20);
        let at = woke + Duration::from_secs(6);
        assert_eq!(
            heartbeat(at, tick(at), woke, grace, TIMEOUT),
            Heartbeat::Fine
        );
        let late = woke + Duration::from_secs(11);
        assert_eq!(
            heartbeat(late, tick(late), woke, grace, TIMEOUT),
            Heartbeat::Hung(Duration::from_secs(11))
        );
    }
}

#[cfg(test)]
mod transport_tests {
    use super::*;
    use kairo_engine_proto::{Json, SinkSpec, SurfaceSpec};

    fn surface(command: Command) -> ClientSurface {
        let mut state = SurfaceState::new(SurfaceSpec {
            output: "main".into(),
            label: "Main Screen".into(),
            sink: SinkSpec::Ndi {
                name: "main".into(),
            },
        });
        assert!(state.apply(&command, true));
        ClientSurface {
            state,
            status: Some(SurfaceStatus::Ready),
        }
    }

    fn view() -> Json {
        Json::from_value(&serde_json::json!({
            "mode": "teleprompter",
            "view": {"revision": 1, "text": "Hello", "fontPx": 64.0, "anchor": 0}
        }))
    }

    #[test]
    fn a_prompter_on_an_audience_screen_takes_play_and_pause() {
        let audience = surface(Command::SetPrompter {
            output: "main".into(),
            view: Some(view()),
        });
        assert!(audience.state.stage.is_none());
        assert!(
            takes_transport(&audience),
            "the prompter over an audience screen scrolls"
        );
        let stage = surface(Command::SetStage {
            output: "main".into(),
            view: view(),
        });
        assert!(takes_transport(&stage));
    }
}
