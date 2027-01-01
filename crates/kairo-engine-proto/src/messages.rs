//! Every message on the engine socket.
//!
//! Postcard encodes by field order, so these types use no `skip`, `flatten`
//! or `untagged` attributes. Domain values whose serde shape relies on them
//! (themes, backgrounds, document slides, playback, confidence info) travel
//! as [`Json`] text and are parsed by the scene builder in the engine.

use crate::surface::SurfaceState;
use serde::{Deserialize, Serialize};

/// A domain value as JSON text, exactly as `JSON.stringify` would carry it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Json(pub String);

impl Json {
    pub fn encode<T: Serialize>(value: &T) -> Self {
        Self(serde_json::to_string(value).expect("domain values serialize"))
    }

    pub fn decode<T: serde::de::DeserializeOwned>(&self) -> serde_json::Result<T> {
        serde_json::from_str(&self.0)
    }

    pub fn value(&self) -> serde_json::Result<serde_json::Value> {
        serde_json::from_str(&self.0)
    }

    pub fn from_value(value: &serde_json::Value) -> Self {
        Self(value.to_string())
    }
}

// ─── Handshake ───────────────────────────────────────────────────────────────

/// The first message a client sends. The engine closes the connection
/// without reading further unless the version and token both match.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Hello {
    pub protocol: u32,
    pub token: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Welcome {
    pub protocol: u32,
    pub engine_version: String,
    pub pid: u32,
}

// ─── Client to engine ────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ToEngine {
    Hello(Hello),
    /// `seq` grows by one per command; `FrameCommitted` reports the newest
    /// sequence a surface's frame carries.
    Command {
        seq: u64,
        command: Command,
    },
    Query {
        id: u64,
        query: Query,
    },
    /// Heartbeat. Answered from the engine's main loop, so a hung loop
    /// stops answering even while the socket thread is alive.
    Ping {
        nonce: u64,
    },
}

/// How a surface's pixels leave the engine.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum SinkSpec {
    /// A window on one physical display.
    Display(DisplaySink),
    Ndi {
        name: String,
    },
    /// A Syphon server (macOS), named by [`SinkSpec::syphon`].
    Syphon {
        name: String,
    },
    /// A video card port (DeckLink). The engine acquires the port, opens
    /// the frame ring at the mode raster and runs the helper (prompt 062).
    Device {
        port_id: String,
        mode_id: String,
        key_fill: bool,
    },
    /// A private operator preview: GPU composition with no window, sender,
    /// device or audio sink. It can only be read through SetPreview.
    Preview,
}

impl SinkSpec {
    pub fn is_display(&self) -> bool {
        matches!(self, Self::Display(_))
    }

    /// `reconcileSyphon`: a Syphon server named after its output ("Kairo
    /// Lower Third"), or "Kairo Syphon n" (n counts enabled Syphon outputs
    /// from 1) when the output has no name. The engine uses the name as
    /// given; a new name restarts the server.
    pub fn syphon(output_name: &str, index: usize) -> Self {
        let name = if output_name.is_empty() {
            format!("Kairo Syphon {}", index + 1)
        } else {
            format!("Kairo {output_name}")
        };
        Self::Syphon { name }
    }
}

/// What an output remembers about the display it was pointed at.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DisplayBinding {
    pub display_id: Option<u32>,
    pub label: String,
    pub size: Option<(u32, u32)>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DisplaySink {
    pub binding: DisplayBinding,
    /// The bound display also holds Kairo's controls: a half-size window.
    pub rehearsal: bool,
    /// 360 to 4320; the frame is always 1920 wide.
    pub frame_height: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SurfaceSpec {
    /// The output id. Surface ids are output ids.
    pub output: String,
    /// Shown in logs and window titles.
    pub label: String,
    pub sink: SinkSpec,
}

/// `SurfaceConfig` in `program-surface.ts`, the argument of `__configure`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SurfaceConfig {
    /// Surface-manager eligibility: shows backgrounds AND follows the program.
    #[serde(default = "web_enabled_default")]
    pub web_enabled: bool,
    pub transition_ms: f64,
    /// How words come and go during `transition_ms`; other layers crossfade.
    #[serde(default)]
    pub text_effect: TextEffect,
    /// `transition_ms` and `text_effect` for lyric slides, when they differ.
    #[serde(default)]
    pub lyrics: Option<(f64, TextEffect)>,
    pub audio: AudioConfig,
    pub camera_audible: bool,
    pub ndi_audio: bool,
    /// `VideoSettings`: how the live video input sits with the slide.
    pub video_layout: Option<Json>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextEffect {
    #[default]
    Fade,
    Ease,
    Slide,
    Zoom,
    /// Lyrics as one column that glides a slide at a time; `Ease` for the rest.
    Scroll,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct AudioConfig {
    pub enabled: bool,
    pub volume: f64,
    pub output_label: String,
}

fn web_enabled_default() -> bool {
    true
}

impl Default for SurfaceConfig {
    /// `DEFAULT_CONFIG`. `video_layout: None` stands for `DEFAULT_VIDEO_SETTINGS`.
    fn default() -> Self {
        Self {
            web_enabled: true,
            transition_ms: 0.0,
            text_effect: TextEffect::Fade,
            lyrics: None,
            audio: AudioConfig {
                enabled: false,
                volume: 1.0,
                output_label: String::new(),
            },
            camera_audible: false,
            ndi_audio: false,
            video_layout: None,
        }
    }
}

/// `RenderState`: one painted slide.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SlideContent {
    pub reference: String,
    pub text: String,
    /// `OverlayTheme`.
    pub theme: Json,
    /// `OverlayColoredLine[]`.
    pub colored_lines: Option<Json>,
    /// `LyricColumn`: the song around a lyric slide, for `TextEffect::Scroll`.
    /// Having one is what makes a slide lyrics.
    pub column: Option<Json>,
}

/// The markup layers above the slide (`SurfaceLayers` minus camera, web, info).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayerKind {
    Poll,
    Question,
    Message,
    Props,
    Timer,
    Logo,
}

impl LayerKind {
    pub const ALL: [Self; 6] = [
        Self::Poll,
        Self::Question,
        Self::Message,
        Self::Props,
        Self::Timer,
        Self::Logo,
    ];
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CameraLayer {
    pub label: String,
    pub audio_label: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct WebLayer {
    pub url: String,
    pub reload: f64,
}

/// Validated again by the engine; web content cannot send these commands.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum WebInput {
    Move {
        x: f64,
        y: f64,
    },
    Click {
        x: f64,
        y: f64,
    },
    Text {
        text: String,
    },
    /// Enter, Tab, Backspace, Delete, Escape, arrows, Home, End, PageUp/Down.
    Key {
        key: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestPattern {
    Bars,
    Text,
    Motion,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum VideoTransport {
    Pause(bool),
    Seek(f64),
}

/// Architecture section 5.3, one to one with the Electron shell.
/// Where and how an output's operator preview goes (prompt 066).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PreviewTarget {
    /// The preview map the UI process made.
    pub path: String,
    /// The box the frame is fitted into, in pixels; the frame keeps the
    /// output's shape and is at most the map's capacity.
    pub width: u32,
    pub height: u32,
    /// Frames a second at most; 1 to 60.
    pub fps: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Command {
    /// Native control-window display (CGDirectDisplayID or Windows HMONITOR).
    ControlDisplay { native_id: Option<u64> },
    /// Three-second labels, one on every connected display.
    IdentifyDisplays,
    /// Forget card faults and enumerate the cards again (`refresh`).
    RefreshVideoDevices,
    /// Live → Start Capture: records surface `output` to a movie file with
    /// `settings` (`CaptureSettings` JSON). `source_name` names the file.
    /// Not replayed after a relaunch: the file of a crashed engine is lost.
    StartCapture {
        output: String,
        source_name: String,
        settings: Json,
    },
    /// Finishes the recording's file. Nothing when none is running.
    StopCapture,
    /// Five-second physical shape card. Frame height is 360..4320.
    DisplayTestPattern {
        display: u32,
        name: String,
        shape: String,
        frame_height: u32,
    },
    /// The independent stage display's complete current view.
    SetStage { output: String, view: Json },
    /// A teleprompter over everything an audience screen shows, or `None`
    /// to take it off. The screen's own content keeps updating underneath.
    SetPrompter { output: String, view: Option<Json> },
    /// Creates a surface, or retargets an existing one to a new sink.
    OpenSurface(SurfaceSpec),
    /// Destroys every surface not named. Sent first when state is replayed.
    RetainSurfaces { outputs: Vec<String> },
    /// `ManagedWindow.close` (display surfaces park until restored) or
    /// `destroy` (gone for good).
    CloseSurface { output: String, destroy: bool },
    /// `ProgramSurface.restore`: unpark and show what it last showed.
    RestoreSurface { output: String },
    /// `__configure`.
    Configure {
        output: String,
        config: SurfaceConfig,
    },
    /// `__setContent(html, instant)`.
    ShowSlide {
        output: String,
        /// The output whose deck this is; scopes page swaps.
        source: String,
        slide: SlideContent,
        instant: bool,
    },
    /// `setBackground`: the background under what is on screen.
    SetBackground { output: String, background: Json },
    /// `__patchBackground`: loop and colour without restarting the video.
    PatchBackground {
        output: String,
        /// `MediaPlayback`.
        playback: Json,
        /// `mediaFilterCss(playback)`.
        filter: String,
    },
    /// `__clearText`, optionally with a new background (`clearText(background)`).
    ClearText {
        output: String,
        background: Option<Json>,
    },
    /// `__setContent("")`.
    Clear { output: String },
    /// `__setVideoPaused`, `__seekVideo`.
    VideoTransport {
        output: String,
        transport: VideoTransport,
    },
    /// `__markDocument` plus the first page's videos.
    ShowDocument {
        output: String,
        source: String,
        slide: SlideContent,
        document: Option<Json>,
    },
    /// `__swapDocumentPage`.
    SwapPage {
        output: String,
        source: String,
        media_path: String,
        document: Option<Json>,
    },
    /// `__preloadDocumentPage`.
    PreloadPage { output: String, media_path: String },
    /// `__setDocumentVideos`.
    DocumentVideos { output: String, document: Json },
    /// `__controlDocumentVideo`.
    ControlDocumentVideo {
        output: String,
        id: String,
        page: f64,
        video: u32,
        /// `DocumentVideoCommand`.
        command: Json,
    },
    /// `__setPoll`, `__setQuestion`, `__setMessage`, `__setProps`,
    /// `__setTimerDesign`, `__setLogo`: the layer as data (`ProgramLayer`
    /// from `programLayersFor`), `None` to clear it.
    SetLayer {
        output: String,
        kind: LayerKind,
        layer: Option<Json>,
    },
    /// `__setInfo`. `ConfidenceInfo`.
    SetInfo { output: String, info: Option<Json> },
    /// `__setCamera`.
    SetCamera {
        output: String,
        camera: Option<CameraLayer>,
    },
    /// `__setWeb`.
    SetWeb {
        output: String,
        web: Option<WebLayer>,
    },
    /// `__setWebPointer`.
    WebPointer {
        output: String,
        point: Option<(f64, f64)>,
    },
    /// `scrollWeb`.
    WebScroll { output: String, x: f64, y: f64 },
    /// Direct input to the shared live page, in its 1920×1080 coordinates.
    WebInput { output: String, input: WebInput },
    SetTestPattern {
        output: String,
        pattern: Option<TestPattern>,
    },
    /// Send downscaled frames of this output to an operator preview map
    /// (`preview::PreviewMap`), or stop with `None`. Kept with the surface,
    /// so a relaunched engine resumes it.
    SetPreview {
        output: String,
        preview: Option<PreviewTarget>,
    },
    /// Close every window and exit now.
    Shutdown,
    StageTransport {
        output: String,
        revision: u64,
        sequence: u64,
        operation: StageOperation,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum StageOperation {
    Play,
    Pause,
    Seek { anchor: usize },
    Scroll { lines: f64 },
    Speed { lines_per_second: f64 },
}

impl Command {
    /// The surface this command is for, if any.
    pub fn output(&self) -> Option<&str> {
        use Command::*;
        match self {
            OpenSurface(spec) => Some(&spec.output),
            CloseSurface { output, .. }
            | RestoreSurface { output }
            | Configure { output, .. }
            | ShowSlide { output, .. }
            | SetBackground { output, .. }
            | PatchBackground { output, .. }
            | ClearText { output, .. }
            | Clear { output }
            | VideoTransport { output, .. }
            | ShowDocument { output, .. }
            | SwapPage { output, .. }
            | PreloadPage { output, .. }
            | DocumentVideos { output, .. }
            | ControlDocumentVideo { output, .. }
            | SetLayer { output, .. }
            | SetInfo { output, .. }
            | SetCamera { output, .. }
            | SetWeb { output, .. }
            | WebPointer { output, .. }
            | WebInput { output, .. }
            | WebScroll { output, .. }
            | SetTestPattern { output, .. }
            | SetPreview { output, .. }
            | SetStage { output, .. }
            | SetPrompter { output, .. }
            | StageTransport { output, .. } => Some(output),
            RetainSurfaces { .. }
            | Shutdown
            | ControlDisplay { .. }
            | IdentifyDisplays
            | RefreshVideoDevices
            | StartCapture { .. }
            | StopCapture
            | DisplayTestPattern { .. } => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Query {
    /// Native window geometry and power assertion for output qualification.
    DisplayState,
    /// `__videoEnded`: has the background video finished, or is there none.
    VideoEnded { output: String },
    /// The background video's clock for the operator's transport bar
    /// (`OverlayVideoTime`: `currentTime`, `duration`, `ended`).
    VideoTime { output: String },
    /// `__documentPlayback`.
    DocumentPlayback { output: String },
    /// Every surface's state, for diagnostics and replay checks.
    State,
    /// The video card snapshot (`VideoDeviceSnapshot`).
    VideoDevices,
    /// `ndiAudioSupported`: can this engine's NDI feeds carry program sound.
    NdiAudioSupported,
}

// ─── Engine to client ────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum FromEngine {
    Welcome(Welcome),
    /// Sent instead of `Welcome`, then the connection closes.
    Rejected {
        reason: String,
    },
    Pong {
        nonce: u64,
    },
    Reply {
        id: u64,
        reply: Reply,
    },
    Event(Event),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Reply {
    DisplayState {
        windows: Vec<WindowInfo>,
        sleep_blocked: bool,
    },
    VideoEnded(bool),
    /// `None` while the output has no background video.
    VideoTime(Option<VideoTime>),
    /// `DocumentPlaybackStatus`, or `None` outside document mode.
    DocumentPlayback(Option<Json>),
    State(Vec<SurfaceState>),
    /// `VideoDeviceSnapshot`.
    VideoDevices(Json),
    NdiAudioSupported(bool),
    /// The query named a surface the engine does not have.
    UnknownSurface,
}

/// `OverlayVideoTime`. `duration` is 0 until the stream's length is known.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct VideoTime {
    pub current_time: f64,
    pub duration: f64,
    pub ended: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DisplayInfo {
    pub id: u32,
    pub label: String,
    pub bounds: Rect,
    pub scale_factor: f64,
    /// The toolkit/OS identity used for control-window location reporting.
    pub native_id: u64,
    pub primary: bool,
    pub hosts_main_window: bool,
    pub refresh_millihertz: Option<u32>,
}

impl DisplayInfo {
    /// Stored Electron sizes are in display-independent pixels, not framebuffer pixels.
    pub fn logical_size(&self) -> (u32, u32) {
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0. {
            self.scale_factor
        } else {
            1.
        };
        (
            (self.bounds.width as f64 / scale).round() as u32,
            (self.bounds.height as f64 / scale).round() as u32,
        )
    }
    pub fn description(&self) -> String {
        let label = self.label.trim();
        format!(
            "{} · {}×{}",
            if label.is_empty() { "Display" } else { label },
            self.bounds.width,
            self.bounds.height
        )
    }
}

/// Whether a surface can take content now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum SurfaceStatus {
    Ready,
    /// The display is gone; nothing reopens it on another screen.
    Parked {
        reason: String,
    },
    /// The sink cannot run in this engine (no GPU, no driver, not built).
    Unavailable {
        reason: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct SinkStats {
    pub output: String,
    pub produced: u64,
    pub dropped: u64,
    pub late: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Health {
    pub uptime_ms: u64,
    pub surfaces: u32,
    pub windows: u32,
    pub gpu: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Event {
    /// Persist only when the stored assignment still equals old_id.
    DisplayRebound {
        output: String,
        old_id: u32,
        new_id: u32,
        stage: bool,
    },
    /// A top-level load, redirect or SPA location change of a shared live page.
    WebNavigated {
        output: String,
        url: String,
    },
    Displays(Vec<DisplayInfo>),
    /// The video card snapshot changed (`VideoDeviceSnapshot`).
    VideoDevices(Json),
    SurfaceStatus {
        output: String,
        status: SurfaceStatus,
    },
    /// The surface's frame carrying command `seq` reached its sink.
    FrameCommitted {
        output: String,
        seq: u64,
    },
    /// The answer to `SwapPage` command `seq` (`swapDocumentPage`'s
    /// result). `false`: the surface was not showing a document from that
    /// source, the page could not be decoded, or a newer turn replaced it;
    /// the caller then sends a full `ShowDocument`. Sent before the
    /// `FrameCommitted` that carries a swapped page.
    PageSwapped {
        output: String,
        seq: u64,
        swapped: bool,
    },
    Health(Health),
    Stats(Vec<SinkStats>),
    /// The recording's `CaptureStatus` JSON, on every change.
    Capture(Json),
    Error {
        output: Option<String>,
        message: String,
    },
    StagePosition(StagePosition),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct StagePosition {
    pub output: String,
    pub revision: u64,
    pub sequence: u64,
    pub anchor: usize,
    pub playing: bool,
    /// The reading line, in shaped lines from the top of the script.
    #[serde(default)]
    pub line: f64,
    /// Where the script ends, in shaped lines; previews scale to it.
    #[serde(default)]
    pub lines: f64,
    /// Lines per second the screen scrolls at.
    #[serde(default)]
    pub speed: f64,
}

/// Physical windows owned by the engine; no other process/window is inspected.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    Program,
    Stage,
    Identify,
    Pattern,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct WindowInfo {
    pub output: String,
    pub display: u32,
    pub kind: WindowKind,
    pub rehearsal: bool,
    pub bounds: Rect,
    /// CGWindowID or HWND, only for identifying our own native output in tests.
    pub native_window: u64,
}
