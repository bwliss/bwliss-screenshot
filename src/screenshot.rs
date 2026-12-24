// SPDX-License-Identifier: BSD-3-Clause
//! Native Lucidshot phase-1 screenshot capture core.

use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cosmic_text::{
    Attrs, Buffer, Color as CosmicColor, Family, FontSystem, Metrics, Shaping, SwashCache,
    SwashContent, Weight, Wrap,
};
use serde::{Deserialize, Serialize};

use bwliss_core::datetime::DateTime;
use bwliss_core::kit::Kit;
use configure_system::look::LookConfig;
use glint::theme::ThemePalette;

// Submodules split out of the original monolithic capture module.
mod capture;
mod layout;
mod ocr_pins;
mod overlay;
mod paint;
mod recording;
mod selection;

#[allow(unused_imports)]
pub use capture::*;
#[allow(unused_imports)]
pub use layout::*;
#[allow(unused_imports)]
pub use ocr_pins::*;
#[allow(unused_imports)]
pub use overlay::*;
#[allow(unused_imports)]
pub use paint::*;
#[allow(unused_imports)]
pub use recording::*;
#[allow(unused_imports)]
pub use selection::*;

/// Bundled font data so text annotation rasterization never depends on the
/// host's font configuration.
const BUNDLED_SANS_FONT: &[u8] = include_bytes!("../assets/fonts/GoogleSansFlex.ttf");
const BUNDLED_UI_FONT: &[u8] = include_bytes!("../assets/fonts/Figtree.ttf");
const MIN_ANNOTATION_AREA: f32 = 3.0;

/// Directory beneath `$HOME` where saved captures go.
pub const SCREENSHOTS_DIR_NAME: &str = "Pictures/Screenshots";
/// File name prefix used by Lucidshot (`screenshot_<timestamp>.png`).
pub const SCREENSHOT_PREFIX: &str = "screenshot_";
/// Largest accepted width or height of a decoded frozen frame.
pub const MAX_FROZEN_DIMENSION: u32 = 16_384;
/// Largest accepted decoded pixel count (64M pixels -> 256 MiB RGBA8).
pub const MAX_FROZEN_PIXELS: u64 = 64 * 1024 * 1024;
/// Minimum drag size before the selection is committed on release.
pub const MIN_DRAG_SIZE: f32 = 4.0;
/// Minimum selection size considered real (`has_selection`).
pub const MIN_SELECTION_SIZE: f32 = 2.0;
const MAX_UNIQUE_NAMES: u32 = 10_000;
const LINE_HEIGHT_FACTOR: f32 = 1.32;

pub type Rgba = [f32; 4];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotError(String);

impl ScreenshotError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ScreenshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScreenshotError {}

fn io_error(context: &str, err: io::Error) -> ScreenshotError {
    ScreenshotError::new(format!("{context}: {err}"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip(i8, i8);

impl Grip {
    fn center(self, s: Selection) -> Point {
        Point {
            x: s.x + f32::from(self.0 + 1) * s.w * 0.5,
            y: s.y + f32::from(self.1 + 1) * s.h * 0.5,
        }
    }
}

fn grips(s: Selection, look: &LookConfig) -> impl Iterator<Item = Grip> {
    let limit = look.dp(72.);
    [
        Grip(-1, -1),
        Grip(1, -1),
        Grip(-1, 1),
        Grip(1, 1),
        Grip(0, -1),
        Grip(0, 1),
        Grip(-1, 0),
        Grip(1, 0),
    ]
    .into_iter()
    .filter(move |g| (g.0 != 0 || s.w > limit) && (g.1 != 0 || s.h > limit))
}

fn adjust_axis(start: f32, size: f32, delta: f32, side: i8, limit: f32) -> (f32, f32) {
    let end = start + size;
    match side {
        -1 => {
            let pos = (start + delta).clamp(0., (end - MIN_DRAG_SIZE).max(0.));
            (pos, end - pos)
        }
        1 => (
            start,
            (size + delta).clamp(MIN_DRAG_SIZE, (limit - start).max(MIN_DRAG_SIZE)),
        ),
        _ => (start, size),
    }
}
fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha.clamp(0.0, 1.0)]
}

fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.58
}

/// Line-box top for text optically centred on `center_y`. Callers use the
/// renderer's line-box convention (cosmic-text centres the font's
/// ascent+descent in the 1.32em line height, so the baseline sits at
/// line_top + ((1.32 − (ascent+descent))/2 + ascent)·size). Measured on the
/// bundled faces that puts the cap-height centre 0.642em (Google Sans
/// Flex/Code: ascent .966, descent −.286, capH .716) to 0.660em (Figtree:
/// .950/−.250/.700) below the line top — i.e. within 0.02em of the line-box
/// centre this returns, sub-pixel at UI text sizes. Material Symbols items
/// follow the same convention via their em-in-line-box inset at the
/// translation layer (screenshot_view), not here.
fn text_vcenter(center_y: f32, size: f32) -> f32 {
    center_y - size * LINE_HEIGHT_FACTOR * 0.5
}
fn push_rect(
    items: &mut Vec<ShotDrawItem>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    fill: Rgba,
) {
    if w > 0.0 && h > 0.0 && fill[3] > 0.0 {
        items.push(ShotDrawItem::Rect {
            x,
            y,
            w,
            h,
            radii: [radius.max(0.0); 4],
            fill,
            border: None,
        });
    }
}
fn luma_rgb(rgb: [u8; 3]) -> f32 {
    (0.2126 * f32::from(rgb[0]) + 0.7152 * f32::from(rgb[1]) + 0.0722 * f32::from(rgb[2])) / 255.0
}
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecorderPending {
    Pause,
    Stop,
}

/// Spawns and tracks one `wf-recorder` process. Nothing is spawned until
/// [`RecordingController::start`] (or [`RecordingController::resume`]) is
/// explicitly called; `Drop` interrupts and reaps any child left running.
pub struct RecordingController {
    pub state: RecorderState,
    pub options: RecordingOptions,
    pub seconds: u64,
    pub countdown: u32,
    pub file: Option<PathBuf>,
    pub last_error: Option<String>,
    pub hidden: bool,
    child: Option<Child>,
    child_pid: Option<u32>,
    started_at: Option<Instant>,
    banked: Duration,
    pending: Option<RecorderPending>,
    segments: Vec<PathBuf>,
    part: u32,
    monitor_origin: (f32, f32),
    device: Option<String>,
}
// ---------------------------------------------------------------------------
// Capture settings data/schema helpers (CapturePage.qml parity)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapturePreview {
    #[default]
    #[serde(rename = "preview")]
    Card,
    #[serde(rename = "notify")]
    Notification,
    None,
}

impl CapturePreview {
    pub const ALL: [Self; 3] = [Self::Card, Self::Notification, Self::None];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Card => "Card",
            Self::Notification => "Notification",
            Self::None => "Nothing",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Card => "preview",
            Self::Notification => "notify",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaptureSettings {
    pub shot_preview: CapturePreview,
    pub shot_preview_seconds: u32,
    pub shot_save_file: bool,
    pub shot_folder: String,
    pub shot_round_windows: bool,
    pub shot_loupe: bool,
    pub shot_ocr_lang: String,
    pub record_folder: String,
    pub record_countdown: u32,
    pub record_fps: u32,
    pub record_encoder: RecordingEncoder,
    // overlay options remembered between opens (ShotOverlay.qml opts)
    pub markup: bool,
    pub target: OverlayTargetSetting,
    pub format: OverlayColourFormat,
    pub tool: AnnotationToolSetting,
    pub ink: usize,
    pub size: usize,
    pub mic: bool,
    pub system: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayTargetSetting {
    #[default]
    Region,
    Window,
}

impl From<OverlayTargetSetting> for OverlayTarget {
    fn from(value: OverlayTargetSetting) -> Self {
        match value {
            OverlayTargetSetting::Region => Self::Region,
            OverlayTargetSetting::Window => Self::Window,
        }
    }
}

impl From<OverlayTarget> for OverlayTargetSetting {
    fn from(value: OverlayTarget) -> Self {
        match value {
            OverlayTarget::Region => Self::Region,
            OverlayTarget::Window => Self::Window,
        }
    }
}

/// Serde-capable mirror of the annotation tool names stored in options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationToolSetting {
    #[default]
    #[serde(rename = "arrow")]
    Arrow,
    #[serde(rename = "move")]
    Move,
    #[serde(rename = "pen")]
    Pen,
    #[serde(rename = "hl")]
    Highlighter,
    #[serde(rename = "rect")]
    Rect,
    #[serde(rename = "oval")]
    Oval,
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "step")]
    Step,
    #[serde(rename = "redact")]
    Redact,
}

impl From<AnnotationToolSetting> for AnnotationTool {
    fn from(value: AnnotationToolSetting) -> Self {
        match value {
            AnnotationToolSetting::Move => Self::Move,
            AnnotationToolSetting::Pen => Self::Pen,
            AnnotationToolSetting::Highlighter => Self::Highlighter,
            AnnotationToolSetting::Arrow => Self::Arrow,
            AnnotationToolSetting::Rect => Self::Rect,
            AnnotationToolSetting::Oval => Self::Oval,
            AnnotationToolSetting::Text => Self::Text,
            AnnotationToolSetting::Step => Self::Step,
            AnnotationToolSetting::Redact => Self::Redact,
        }
    }
}

impl From<AnnotationTool> for AnnotationToolSetting {
    fn from(value: AnnotationTool) -> Self {
        match value {
            AnnotationTool::Move => Self::Move,
            AnnotationTool::Pen => Self::Pen,
            AnnotationTool::Highlighter => Self::Highlighter,
            AnnotationTool::Arrow => Self::Arrow,
            AnnotationTool::Rect => Self::Rect,
            AnnotationTool::Oval => Self::Oval,
            AnnotationTool::Text => Self::Text,
            AnnotationTool::Step => Self::Step,
            AnnotationTool::Redact => Self::Redact,
        }
    }
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            shot_preview: CapturePreview::Card,
            shot_preview_seconds: 6,
            shot_save_file: true,
            shot_folder: String::new(),
            shot_round_windows: true,
            shot_loupe: true,
            shot_ocr_lang: "eng".to_owned(),
            record_folder: String::new(),
            record_countdown: 3,
            record_fps: 0,
            record_encoder: RecordingEncoder::Auto,
            markup: false,
            target: OverlayTargetSetting::Region,
            format: OverlayColourFormat::Hex,
            tool: AnnotationToolSetting::Pen,
            ink: DEFAULT_MARKUP_INK_INDEX,
            size: 1,
            mic: false,
            system: true,
        }
    }
}

/// Reads a persisted preference number as `u32` across its spellings:
/// JSON integer, integer-valued float (`3.0`, as Bwliss's number
/// controls save) and numeric string. Fractional values round;
/// negatives, non-finite values and other types read as `None`.
fn json_u32(value: &serde_json::Value) -> Option<u32> {
    let number = value.as_f64().or_else(|| {
        value
            .as_str()
            .and_then(|text| text.trim().parse::<f64>().ok())
    })?;
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    u32::try_from(number.round() as u64).ok()
}

impl CaptureSettings {
    pub fn from_json(json: &str) -> Self {
        let mut settings: Self = serde_json::from_str(json).unwrap_or_default();
        settings.validate();
        settings
    }

    pub fn from_prefs_json(bytes: &[u8]) -> Self {
        let mut settings = Self::default();
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return settings;
        };
        let read_bool = |key: &str, fallback: bool| {
            value
                .get(key)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(fallback)
        };
        // Lucid persists these as JSON integers, but values saved by
        // Bwliss's own number controls arrive as floats (`3.0`), and a
        // numeric string is one more spelling to survive. `as_u64`
        // alone drops every float, silently falling back to defaults.
        let read_u32 =
            |key: &str, fallback: u32| value.get(key).and_then(json_u32).unwrap_or(fallback);
        let read_str = |key: &str, fallback: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| fallback.to_owned())
        };
        settings.shot_preview = match read_str("shotPreview", "preview").as_str() {
            "notify" => CapturePreview::Notification,
            "none" => CapturePreview::None,
            _ => CapturePreview::Card,
        };
        settings.shot_preview_seconds =
            read_u32("shotPreviewSeconds", read_u32("captureToastSeconds", 6));
        settings.shot_save_file = read_bool("shotSaveFile", read_bool("captureSave", true));
        settings.shot_folder = read_str("shotFolder", "");
        settings.shot_round_windows = read_bool("shotRoundWindows", true);
        settings.shot_loupe = read_bool("shotLoupe", read_bool("captureMagnifier", true));
        settings.shot_ocr_lang = read_str("shotOcrLang", "eng");
        settings.record_folder = read_str("recordFolder", "");
        settings.record_countdown = read_u32("recordCountdown", 3);
        settings.record_fps = read_u32("recordFps", 0);
        settings.record_encoder = match read_str("recordEncoder", "auto").as_str() {
            "hardware" => RecordingEncoder::Hardware,
            "software" => RecordingEncoder::Software,
            _ if value.get("recordEncoder").is_none() => {
                // Pre-parity spelling: the old page offered VA-API or
                // software only.
                match read_str("captureEncoder", "").as_str() {
                    "vaapi" | "hardware" => RecordingEncoder::Hardware,
                    "software" => RecordingEncoder::Software,
                    _ => RecordingEncoder::Auto,
                }
            }
            _ => RecordingEncoder::Auto,
        };
        settings.mic = read_bool("mic", false);
        settings.system = read_bool("system", true);
        settings.validate();
        settings
    }

    pub fn validate(&mut self) {
        self.shot_preview_seconds = self.shot_preview_seconds.clamp(3, 20);
        if !matches!(self.record_countdown, 0 | 3 | 5 | 10) {
            self.record_countdown = if self.record_countdown == 0 {
                0
            } else {
                [0, 3, 5, 10]
                    .into_iter()
                    .min_by_key(|step| (*step as i64 - self.record_countdown as i64).abs())
                    .unwrap_or(3)
            };
        }
        if !matches!(self.record_fps, 0 | 30 | 60) {
            // Values saved by the pre-parity slider (24..120) snap to the
            // nearest offered rate instead of dropping to adaptive.
            self.record_fps = [0, 30, 60]
                .into_iter()
                .min_by_key(|step| (*step as i64 - self.record_fps as i64).abs())
                .unwrap_or(0);
        }
        if self.shot_ocr_lang.trim().is_empty() {
            self.shot_ocr_lang = "eng".to_owned();
        }
        let language_parts: Vec<&str> = self
            .shot_ocr_lang
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        self.shot_ocr_lang = if language_parts.is_empty() {
            "eng".to_owned()
        } else {
            language_parts.join("+")
        };
        self.ink = self.ink.min(ANNOTATION_INK_TAIL.len());
        self.size = self.size.min(2);
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Resolves the screenshot folder (`shotFolder` with `~`, falling back to
    /// `$HOME/Pictures/Screenshots`).
    pub fn shot_folder_for(&self, home: &Path) -> PathBuf {
        expand_home_path(&self.shot_folder, home).unwrap_or_else(|| {
            screenshots_dir_under(home).unwrap_or_else(|_| home.join(SCREENSHOTS_DIR_NAME))
        })
    }

    pub fn record_folder_for(&self, home: &Path) -> PathBuf {
        expand_home_path(&self.record_folder, home).unwrap_or_else(|| home.join("Videos"))
    }

    pub fn ocr_languages(&self) -> Vec<String> {
        self.shot_ocr_lang
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }

    pub fn apply_to_state(&self, state: &mut OverlayState) {
        state.loupe_enabled = self.shot_loupe;
        state.markup = self.markup;
        state.target = self.target.into();
        state.colour_format = self.format;
        state.tool = self.tool.into();
        state.ink_index = self.ink.min(ANNOTATION_INK_TAIL.len());
        state.size_index = self.size.min(2);
        state.mic = self.mic;
        state.system = self.system;
        state.record_countdown = self.record_countdown;
        state.record_fps = self.record_fps;
        state.record_encoder = self.record_encoder;
        state.snap_radius = state.snap_radius.max(0.0);
    }

    pub fn capture_settings_from_state(
        state: &OverlayState,
        base: &CaptureSettings,
    ) -> CaptureSettings {
        let mut settings = base.clone();
        settings.markup = state.markup;
        settings.target = state.target.into();
        settings.format = state.colour_format;
        settings.tool = state.tool.into();
        settings.ink = state.ink_index;
        settings.size = state.size_index;
        settings.mic = state.mic;
        settings.system = state.system;
        settings.record_countdown = state.record_countdown;
        settings.record_fps = state.record_fps;
        settings.record_encoder = state.record_encoder;
        settings
    }
}

fn expand_home_path(value: &str, home: &Path) -> Option<PathBuf> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "~" {
        return Some(home.to_path_buf());
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return Some(home.join(rest));
    }
    let path = PathBuf::from(trimmed);
    path.is_absolute().then_some(path)
}

/// Schema descriptors for a Capture settings page (Screenshots / Recording /
/// Pins sections of `CapturePage.qml`), consumed by Configure System.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSettingDescriptor {
    pub section: &'static str,
    pub key: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub kind: CaptureSettingKind,
    pub options: Vec<(&'static str, &'static str)>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub reset_on: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSettingKind {
    Segmented,
    Slider,
    Switch,
    Folder,
    Chips,
    Action,
}

pub fn capture_settings_schema() -> Vec<CaptureSettingDescriptor> {
    let segmented = |section, key, title, description, options, reset| CaptureSettingDescriptor {
        section,
        key,
        title,
        description,
        kind: CaptureSettingKind::Segmented,
        options,
        min: None,
        max: None,
        reset_on: reset,
    };
    vec![
        segmented(
            "Screenshots",
            "shotPreview",
            "After a capture",
            "It flies into a card in the corner, a notification says where it went, or nothing shows.",
            vec![("preview", "Card"), ("notify", "Notification"), ("none", "Nothing")],
            Some("shotPreview"),
        ),
        CaptureSettingDescriptor {
            section: "Screenshots",
            key: "shotPreviewSeconds",
            title: "The card stays for",
            description: "Resting the pointer on the card holds it for as long as you like.",
            kind: CaptureSettingKind::Slider,
            options: Vec::new(),
            min: Some(3),
            max: Some(20),
            reset_on: Some("shotPreviewSeconds"),
        },
        CaptureSettingDescriptor {
            section: "Screenshots",
            key: "shotSaveFile",
            title: "Keep a file",
            description: "Every capture is saved as a PNG and copied to the clipboard.",
            kind: CaptureSettingKind::Switch,
            options: Vec::new(),
            min: None,
            max: None,
            reset_on: Some("shotSaveFile"),
        },
        CaptureSettingDescriptor {
            section: "Screenshots",
            key: "shotFolder",
            title: "Folder",
            description: "Where saved screenshots go.",
            kind: CaptureSettingKind::Folder,
            options: Vec::new(),
            min: None,
            max: None,
            reset_on: Some("shotFolder"),
        },
        CaptureSettingDescriptor {
            section: "Screenshots",
            key: "shotRoundWindows",
            title: "Window corners",
            description: "A window taken whole keeps its rounded corners, cut out clear.",
            kind: CaptureSettingKind::Switch,
            options: Vec::new(),
            min: None,
            max: None,
            reset_on: Some("shotRoundWindows"),
        },
        CaptureSettingDescriptor {
            section: "Screenshots",
            key: "shotLoupe",
            title: "Magnifier",
            description: "A lens shows the pixels under the pointer while you drag out a region.",
            kind: CaptureSettingKind::Switch,
            options: Vec::new(),
            min: None,
            max: None,
            reset_on: Some("shotLoupe"),
        },
        CaptureSettingDescriptor {
            section: "Screenshots",
            key: "shotOcrLang",
            title: "Reading text in",
            description: "Pick every language your screens are in.",
            kind: CaptureSettingKind::Chips,
            options: vec![
                ("eng", "English"),
                ("deu", "German"),
                ("fra", "French"),
                ("spa", "Spanish"),
            ],
            min: None,
            max: None,
            reset_on: Some("shotOcrLang"),
        },
        CaptureSettingDescriptor {
            section: "Recording",
            key: "recordFolder",
            title: "Folder",
            description: "Where recordings go.",
            kind: CaptureSettingKind::Folder,
            options: Vec::new(),
            min: None,
            max: None,
            reset_on: Some("recordFolder"),
        },
        segmented(
            "Recording",
            "recordCountdown",
            "Count down first",
            "A count before it starts; the overlay's timer button changes it for one recording.",
            vec![("0", "Off"), ("3", "3 s"), ("5", "5 s"), ("10", "10 s")],
            Some("recordCountdown"),
        ),
        segmented(
            "Recording",
            "recordFps",
            "Frame rate",
            "A steady frame rate, or adaptive frames taken as the screen changes.",
            vec![("0", "Adaptive"), ("30", "30"), ("60", "60")],
            Some("recordFps"),
        ),
        segmented(
            "Recording",
            "recordEncoder",
            "Encoder",
            "Hardware VA-API with x264 fallback, hardware only, or x264 software.",
            vec![
                ("auto", "Automatic"),
                ("hardware", "Hardware"),
                ("software", "Software"),
            ],
            Some("recordEncoder"),
        ),
        CaptureSettingDescriptor {
            section: "Pins",
            key: "pins",
            title: "Pinned captures",
            description: "Pin a capture from the editor and it floats over your windows.",
            kind: CaptureSettingKind::Action,
            options: vec![("unpin", "Unpin all")],
            min: None,
            max: None,
            reset_on: None,
        },
    ]
}

pub const CAPTURE_SETTINGS_KEYS: &[&str] = &[
    "shotPreview",
    "shotPreviewSeconds",
    "shotSaveFile",
    "shotFolder",
    "shotRoundWindows",
    "shotLoupe",
    "shotOcrLang",
    "recordFolder",
    "recordCountdown",
    "recordFps",
    "recordEncoder",
];

impl OverlayState {
    pub fn recording_options(
        &self,
        output: Option<String>,
        settings: Option<&CaptureSettings>,
    ) -> RecordingOptions {
        recording_options_from_state(self, output, settings)
    }

    pub fn apply_settings(&mut self, settings: &CaptureSettings) {
        settings.apply_to_state(self);
    }

    /// Creates a pin descriptor for the current capture selection (or whole
    /// display), using display-local logical coordinates.
    pub fn pin_from_capture(
        &self,
        file: impl Into<PathBuf>,
        screen: impl Into<String>,
    ) -> Option<Pin> {
        let file = file.into();
        if file.as_os_str().is_empty() {
            return None;
        }
        let rect = if self.has_selection() {
            self.selection
        } else {
            Selection {
                x: 0.0,
                y: 0.0,
                w: self.viewport_width,
                h: self.viewport_height,
            }
        };
        Some(Pin {
            id: 0,
            file,
            screen: screen.into(),
            x: rect.x,
            y: rect.y,
            width: rect.w.max(1.0),
            height: rect.h.max(1.0),
            zoom: 1.0,
            opacity: 1.0,
        })
    }
}

// ---------------------------------------------------------------------------
// Capture operations tying state + frozen frame + commands together
// ---------------------------------------------------------------------------

pub fn crop_selection(
    image: &FrozenImage,
    state: &OverlayState,
) -> Result<FrozenImage, ScreenshotError> {
    compose_annotations(image, state)
}

pub fn save_selection(
    image: &FrozenImage,
    state: &OverlayState,
    screenshots_dir: &Path,
    unix_secs: i64,
) -> Result<PathBuf, ScreenshotError> {
    let cropped = crop_selection(image, state)?;
    save_png(screenshots_dir, unix_secs, &cropped)
}

/// Saves an already-cropped image into `$HOME/Pictures/Screenshots`.
pub fn save_image_to_home(image: &FrozenImage, unix_secs: i64) -> Result<PathBuf, ScreenshotError> {
    let dir = screenshots_dir_from_env()?;
    save_png(&dir, unix_secs, image)
}

/// Saves into `$HOME/Pictures/Screenshots` using the environment's home.
pub fn save_selection_to_home(
    image: &FrozenImage,
    state: &OverlayState,
    unix_secs: i64,
) -> Result<PathBuf, ScreenshotError> {
    let dir = screenshots_dir_from_env()?;
    save_selection(image, state, &dir, unix_secs)
}

/// Encodes the selection to `scratch_png` and offers it to `wl-copy`.
/// Returns `Ok(copied)` where `copied` is false when wl-copy is missing or
/// fails (clipboard support is optional).
pub fn copy_selection<C: CommandRunner + ?Sized>(
    image: &FrozenImage,
    state: &OverlayState,
    commands: &C,
    scratch_png: &Path,
) -> Result<bool, ScreenshotError> {
    let cropped = crop_selection(image, state)?;
    cropped.write_png(scratch_png)?;
    Ok(commands.copy_png(scratch_png).is_ok())
}

// ---------------------------------------------------------------------------
// Shot card (Lucidshot capture notification, bottom-right stack)
// ---------------------------------------------------------------------------

fn shot_line_height(size: f32) -> f32 {
    size * LINE_HEIGHT_FACTOR
}

fn shot_capped_text(text: &str, max_w: f32, size: f32) -> String {
    if text_width(text, size) <= max_w {
        return text.to_owned();
    }
    let char_w = (size * 0.56).max(1.0);
    let max_chars = ((max_w / char_w).floor() as usize).max(1);
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

#[derive(Clone, Debug)]
pub struct ShotCardEntry {
    pub path: PathBuf,
    pub saved: bool,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotCardHit {
    Markup,
    Copy,
    Pin,
    Ocr,
    Save,
    Folder,
    Delete,
    Close,
    Open,
}

#[derive(Clone, Debug)]
pub struct ShotCardLayout {
    pub card: Rect,
    pub thumb: Rect,
    pub markup_button: Rect,
    pub buttons: Vec<(ShotCardHit, Rect)>,
    pub close: Rect,
}

#[derive(Clone, Debug)]
pub struct ShotCardUi {
    pub items: Vec<ShotDrawItem>,
    pub layout: ShotCardLayout,
    pub hits: Vec<(Rect, ShotCardHit)>,
}

impl ShotCardUi {
    pub fn hit_test(&self, x: f32, y: f32) -> Option<ShotCardHit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit)
    }
}

fn shot_card_size_text(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        format!("{} KB", (bytes / 1024).max(1))
    } else {
        let mb = bytes as f64 / 1024.0 / 1024.0;
        if mb < 10.0 {
            format!("{mb:.1} MB")
        } else {
            format!("{:.0} MB", mb.round())
        }
    }
}

/// Builds Lucid's capture card: thumbnail, title/meta, life-ring close
/// button and the action row (Mark up style primary button + icon buttons).
#[allow(clippy::too_many_arguments)]
pub fn build_shot_card_ui(
    entry: &ShotCardEntry,
    theme: &ThemePalette,
    look: &LookConfig,
    screen_w: f32,
    screen_h: f32,
    life: f32,
    armed_delete: bool,
    hover: Option<ShotCardHit>,
    pressed: Option<ShotCardHit>,
) -> ShotCardUi {
    let vw = if screen_w.is_finite() && screen_w > 0.0 {
        screen_w
    } else {
        1280.0
    };
    let vh = if screen_h.is_finite() && screen_h > 0.0 {
        screen_h
    } else {
        800.0
    };
    let margin = look.dp(16.0).max(8.0);
    let card_w = look
        .dp(352.0)
        .max(240.0)
        .min((vw - margin * 2.0).max(200.0));
    let pad = look.dp(8.0).max(4.0);
    let thumb_w = (card_w - pad * 2.0).max(60.0);
    let thumb_h = if entry.width > 0 && entry.height > 0 {
        (thumb_w * entry.height as f32 / entry.width as f32)
            .clamp(look.dp(110.0).max(60.0), look.dp(216.0).max(110.0))
    } else {
        look.dp(140.0).max(80.0)
    };
    let info_h = look.dp(44.0).max(30.0);
    let actions_h = look.dp(40.0).max(28.0);
    let card_h = pad + thumb_h + look.dp(10.0) + info_h + look.dp(4.0) + actions_h + look.dp(10.0);
    let card = Rect {
        x: (vw - margin - card_w).max(margin),
        y: (vh - margin - card_h).max(margin),
        w: card_w,
        h: card_h,
    };
    let thumb = Rect {
        x: card.x + pad,
        y: card.y + pad,
        w: thumb_w,
        h: thumb_h,
    };
    let thumb_radius = (look.rad(24.0).max(12.0) - pad).max(look.dp(4.0).max(2.0));
    let info_y = thumb.bottom() + look.dp(10.0);
    let actions_y = card.bottom() - look.dp(10.0) - actions_h;
    let close_size = look.dp(40.0).max(28.0);
    let close_rect = Rect {
        x: card.right() - pad - close_size,
        y: info_y + (info_h - close_size) * 0.5,
        w: close_size,
        h: close_size,
    };

    let mut buttons: Vec<(ShotCardHit, Rect)> = Vec::new();
    let markup_button = {
        let btn_h = actions_h;
        let markup_label_w = text_width("Mark up", look.fs(13.0).max(10.0));
        let markup_w =
            look.dp(20.0) + look.dp(20.0) + look.dp(8.0) + markup_label_w + look.dp(16.0);
        let mut x = thumb.x;
        let markup_button = Rect {
            x,
            y: actions_y,
            w: markup_w,
            h: btn_h,
        };
        buttons.push((ShotCardHit::Markup, markup_button));
        x += markup_w + look.dp(6.0).max(3.0);
        let icon_btn = look.dp(40.0).max(28.0);
        let icon_gap = look.dp(2.0).max(1.0);
        for hit in [ShotCardHit::Copy, ShotCardHit::Pin, ShotCardHit::Ocr] {
            buttons.push((
                hit,
                Rect {
                    x,
                    y: actions_y + (btn_h - icon_btn) * 0.5,
                    w: icon_btn,
                    h: icon_btn,
                },
            ));
            x += icon_btn + icon_gap;
        }
        let save_hit = if entry.saved {
            ShotCardHit::Folder
        } else {
            ShotCardHit::Save
        };
        buttons.push((
            save_hit,
            Rect {
                x,
                y: actions_y + (btn_h - icon_btn) * 0.5,
                w: icon_btn,
                h: icon_btn,
            },
        ));
        x += icon_btn + icon_gap;
        buttons.push((
            ShotCardHit::Delete,
            Rect {
                x,
                y: actions_y + (btn_h - icon_btn) * 0.5,
                w: icon_btn,
                h: icon_btn,
            },
        ));
        markup_button
    };

    let is_light = luma_rgb(theme.surface) > 0.5;
    let on_surface = rgba(theme.on_surface, 1.0);
    let on_surface_variant = rgba(theme.on_surface_variant, 1.0);
    let mut items: Vec<ShotDrawItem> = Vec::new();
    // Shadow + face.
    push_rect(
        &mut items,
        card.x,
        card.y + look.dp(4.0).max(2.0),
        card.w,
        card.h,
        look.rad(24.0).max(12.0),
        [0.0, 0.0, 0.0, if is_light { 0.18 } else { 0.4 }],
    );
    items.push(ShotDrawItem::Rect {
        x: card.x,
        y: card.y,
        w: card.w,
        h: card.h,
        radii: [look.rad(24.0).max(12.0); 4],
        fill: rgba(theme.surface_container, look.glass_alpha.clamp(0.86, 0.94)),
        border: Some((1.0, with_alpha(on_surface, 0.08))),
    });
    // Thumbnail.
    push_rect(
        &mut items,
        thumb.x,
        thumb.y,
        thumb.w,
        thumb.h,
        thumb_radius,
        rgba(theme.surface_container_highest, 1.0),
    );
    items.push(ShotDrawItem::Image {
        x: thumb.x,
        y: thumb.y,
        w: thumb.w,
        h: thumb.h,
        source: entry.path.to_string_lossy().into_owned(),
        alpha: 1.0,
        radius: thumb_radius,
    });

    // Title + meta.
    let title_size = look.fs(13.0).max(10.5);
    let meta_size = look.fs(11.0).max(9.0);
    let title = if armed_delete {
        "Click again to delete".to_owned()
    } else if entry.saved {
        "Screenshot saved".to_owned()
    } else {
        "Copied".to_owned()
    };
    let mut parts: Vec<String> = Vec::new();
    if entry.width > 0 && entry.height > 0 {
        parts.push(format!("{} × {}", entry.width, entry.height));
    }
    if entry.bytes > 0 {
        parts.push(shot_card_size_text(entry.bytes));
    }
    if parts.is_empty() {
        if let Some(name) = entry
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
        {
            parts.push(name);
        }
    }
    let text_x = thumb.x + look.dp(8.0).max(4.0);
    let text_w = (close_rect.x - look.dp(8.0).max(4.0) - text_x).max(40.0);
    items.push(ShotDrawItem::Text {
        x: text_x,
        y: text_vcenter(
            info_y + info_h * 0.5 - shot_line_height(title_size) * 0.5,
            title_size,
        ),
        text: shot_capped_text(&title, text_w, title_size),
        size: title_size,
        weight: 600,
        color: if armed_delete {
            rgba(theme.error, 1.0)
        } else {
            on_surface
        },
        family: ShotTextFamily::Sans,
        anchor: ShotTextAnchor::Start,
    });
    items.push(ShotDrawItem::Text {
        x: text_x,
        y: text_vcenter(
            info_y + info_h * 0.5 + shot_line_height(title_size) * 0.5,
            meta_size,
        ),
        text: shot_capped_text(&parts.join("  ·  "), text_w, meta_size),
        size: meta_size,
        weight: 450,
        color: on_surface_variant,
        family: ShotTextFamily::Sans,
        anchor: ShotTextAnchor::Start,
    });

    // Life ring around the close button.
    {
        let progress = life.clamp(0.0, 1.0);
        if progress > 0.001 {
            let cx = close_rect.cx();
            let cy = close_rect.cy();
            let radius = close_size * 0.5 - look.dp(1.5).max(1.0);
            let steps = 48usize;
            let mut path = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let angle = -std::f32::consts::FRAC_PI_2
                    + std::f32::consts::TAU * progress * i as f32 / steps as f32;
                path.push(Point {
                    x: cx + angle.cos() * radius,
                    y: cy + angle.sin() * radius,
                });
            }
            let alpha = if hover.is_some() { 0.35 } else { 0.85 };
            items.push(ShotDrawItem::Polyline {
                paths: vec![path],
                width: look.dp(3.0).max(1.5),
                color: with_alpha(rgba(theme.primary, 1.0), alpha),
            });
        }
    }
    // Close icon.
    {
        let icon_size = look.dp(18.0).max(12.0);
        items.push(ShotDrawItem::Icon {
            name: "close".to_owned(),
            x: close_rect.cx() - icon_size * 0.5,
            y: close_rect.cy() - icon_size * 0.5,
            size: icon_size,
            color: on_surface,
            alpha: 1.0,
            fill: 0.0,
        });
    }

    // Action row.
    for (hit, rect) in &buttons {
        let is_pressed = pressed == Some(*hit);
        let is_hover = hover == Some(*hit);
        match hit {
            ShotCardHit::Markup => {
                push_rect(
                    &mut items,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    rect.h * 0.5,
                    rgba(theme.primary_container, 1.0),
                );
                if is_hover || is_pressed {
                    push_rect(
                        &mut items,
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        rect.h * 0.5,
                        with_alpha(
                            rgba(theme.on_primary_container, 1.0),
                            if is_pressed { 0.14 } else { 0.08 },
                        ),
                    );
                }
                let icon_size = look.dp(20.0).max(14.0);
                let label_w = text_width("Mark up", look.fs(13.0).max(10.0));
                let total = icon_size + look.dp(8.0).max(4.0) + label_w;
                let start_x = rect.cx() - total * 0.5;
                items.push(ShotDrawItem::Icon {
                    name: "edit".to_owned(),
                    x: start_x,
                    y: rect.cy() - icon_size * 0.5,
                    size: icon_size,
                    color: rgba(theme.on_primary_container, 1.0),
                    alpha: 1.0,
                    fill: 0.0,
                });
                items.push(ShotDrawItem::Text {
                    x: start_x + icon_size + look.dp(8.0).max(4.0),
                    y: text_vcenter(rect.cy(), look.fs(13.0).max(10.0)),
                    text: "Mark up".to_owned(),
                    size: look.fs(13.0).max(10.0),
                    weight: 600,
                    color: rgba(theme.on_primary_container, 1.0),
                    family: ShotTextFamily::Sans,
                    anchor: ShotTextAnchor::Start,
                });
            }
            _ => {
                let armed = *hit == ShotCardHit::Delete && armed_delete;
                if is_hover || is_pressed || armed {
                    let fill = if armed {
                        rgba(theme.error_container, 1.0)
                    } else {
                        rgba(theme.surface_container_highest, 1.0)
                    };
                    push_rect(
                        &mut items,
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        rect.h * 0.5,
                        fill,
                    );
                }
                if (is_hover || is_pressed) && !armed {
                    push_rect(
                        &mut items,
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        rect.h * 0.5,
                        with_alpha(on_surface, if is_pressed { 0.14 } else { 0.08 }),
                    );
                }
                let (icon, ink) = match hit {
                    ShotCardHit::Copy => ("content_copy".to_owned(), on_surface_variant),
                    ShotCardHit::Pin => ("keep".to_owned(), on_surface_variant),
                    ShotCardHit::Ocr => ("document_scanner".to_owned(), on_surface_variant),
                    ShotCardHit::Save => ("save".to_owned(), on_surface_variant),
                    ShotCardHit::Folder => ("folder_open".to_owned(), on_surface_variant),
                    ShotCardHit::Delete => {
                        if armed {
                            (
                                "delete_forever".to_owned(),
                                rgba(theme.on_error_container, 1.0),
                            )
                        } else {
                            ("delete".to_owned(), on_surface_variant)
                        }
                    }
                    _ => (String::new(), on_surface_variant),
                };
                if !icon.is_empty() {
                    let icon_size = look.dp(20.0).max(14.0).min(rect.h * 0.55);
                    items.push(ShotDrawItem::Icon {
                        name: icon,
                        x: rect.cx() - icon_size * 0.5,
                        y: rect.cy() - icon_size * 0.5,
                        size: icon_size,
                        color: ink,
                        alpha: 1.0,
                        fill: 0.0,
                    });
                }
            }
        }
    }

    let layout = ShotCardLayout {
        card,
        thumb,
        markup_button,
        buttons: buttons.clone(),
        close: close_rect,
    };
    let mut hits: Vec<(Rect, ShotCardHit)> =
        buttons.iter().map(|(hit, rect)| (*rect, *hit)).collect();
    hits.push((close_rect, ShotCardHit::Close));
    hits.push((thumb, ShotCardHit::Open));
    ShotCardUi {
        items,
        layout,
        hits,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod feature_tests;
