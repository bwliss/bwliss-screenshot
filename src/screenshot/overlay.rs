// SPDX-License-Identifier: BSD-3-Clause
//! Monitor/window targeting and the interactive overlay state machine.

use super::*;

// ---------------------------------------------------------------------------
// Window and monitor targeting helpers
// ---------------------------------------------------------------------------

/// One display in global logical coordinates. Wayland can build this from
/// `OutputState`, or it can be parsed from compositor JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureMonitor {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub focused: bool,
}

impl CaptureMonitor {
    pub fn new(
        name: impl Into<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        scale: f32,
    ) -> Self {
        Self {
            name: name.into(),
            x,
            y,
            width: width.max(1.0),
            height: height.max(1.0),
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            focused: false,
        }
    }

    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.width,
            h: self.height,
        }
    }

    /// Converts a global logical rectangle into monitor-local logical
    /// coordinates.
    pub fn to_local(&self, global: Rect) -> Rect {
        Rect {
            x: global.x - self.x,
            y: global.y - self.y,
            w: global.w,
            h: global.h,
        }
    }

    pub fn to_global(&self, local: Rect) -> Rect {
        Rect {
            x: self.x + local.x,
            y: self.y + local.y,
            w: local.w,
            h: local.h,
        }
    }

    pub fn contains_global(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// A targetable window in monitor-local logical pixels, ordered the way the
/// compositor stacks it (topmost first).
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureWindow {
    pub id: u64,
    pub title: String,
    pub class: String,
    pub monitor: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub floating: bool,
    pub fullscreen: bool,
    pub focused: bool,
    pub minimized: bool,
    pub tags: Vec<u32>,
}

impl CaptureWindow {
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.width,
            h: self.height,
        }
    }

    pub fn selection(&self) -> Selection {
        Selection {
            x: self.x,
            y: self.y,
            w: self.width,
            h: self.height,
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn caption(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else {
            &self.class
        }
    }

    /// Shifts a global-geometry window into a monitor's local coordinates.
    pub fn local_to(&self, monitor: &CaptureMonitor) -> Self {
        let mut window = self.clone();
        window.x -= monitor.x;
        window.y -= monitor.y;
        window
    }

    /// Clips the window box to the display and returns `None` when nothing of
    /// it is visible.
    pub fn visible_in(&self, monitor: &CaptureMonitor) -> Option<Self> {
        let x0 = self.x.max(monitor.x);
        let y0 = self.y.max(monitor.y);
        let x1 = (self.x + self.width).min(monitor.x + monitor.width);
        let y1 = (self.y + self.height).min(monitor.y + monitor.height);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let mut window = self.clone();
        window.x = x0 - monitor.x;
        window.y = y0 - monitor.y;
        window.width = x1 - x0;
        window.height = y1 - y0;
        Some(window)
    }
}

impl Default for CaptureWindow {
    fn default() -> Self {
        Self {
            id: 0,
            title: String::new(),
            class: String::new(),
            monitor: None,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            floating: false,
            fullscreen: false,
            focused: false,
            minimized: false,
            tags: Vec::new(),
        }
    }
}

pub const MAX_CAPTURE_WINDOWS: usize = 512;

pub fn window_value_to_capture(
    value: &serde_json::Value,
    monitor: Option<&CaptureMonitor>,
) -> Option<CaptureWindow> {
    let object = value.as_object()?;
    let id = object
        .get("id")
        .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|n| n.max(0) as u64)))
        .unwrap_or(0);
    let title = object
        .get("title")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let class = object
        .get("app_id")
        .or_else(|| object.get("appid"))
        .or_else(|| object.get("class"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let monitor_name = object
        .get("monitor")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let minimized = object
        .get("minimized")
        .or_else(|| object.get("is_minimized"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if minimized {
        return None;
    }
    let floating = object
        .get("floating")
        .or_else(|| object.get("is_floating"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let fullscreen = object
        .get("fullscreen")
        .or_else(|| object.get("is_fullscreen"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let focused = object
        .get("focused")
        .or_else(|| object.get("is_focused"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let x = object
        .get("x")
        .or_else(|| object.get("at").and_then(|at| at.get(0)))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0) as f32;
    let y = object
        .get("y")
        .or_else(|| object.get("at").and_then(|at| at.get(1)))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0) as f32;
    let width = object
        .get("width")
        .or_else(|| object.get("size").and_then(|size| size.get(0)))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0) as f32;
    let height = object
        .get("height")
        .or_else(|| object.get("size").and_then(|size| size.get(1)))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0) as f32;
    if width < 1.0 || height < 1.0 || !x.is_finite() || !y.is_finite() {
        return None;
    }
    let tags = object
        .get("tags")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect()
        })
        .unwrap_or_default();
    let mut window = CaptureWindow {
        id,
        title,
        class,
        monitor: monitor_name.or_else(|| monitor.map(|m| m.name.clone())),
        x,
        y,
        width,
        height,
        floating,
        fullscreen,
        focused,
        minimized,
        tags,
    };
    if let Some(monitor) = monitor {
        window = window.visible_in(monitor)?;
    }
    Some(window)
}

pub fn sort_capture_windows(windows: &mut [CaptureWindow]) {
    windows.sort_by(|a, b| {
        b.fullscreen
            .cmp(&a.fullscreen)
            .then_with(|| b.floating.cmp(&a.floating))
            .then_with(|| b.focused.cmp(&a.focused))
            .then_with(|| {
                b.width
                    .partial_cmp(&a.width)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Pure parser for Kit's `get all-clients` response or a Hyprland-style
/// `{"clients":[...]}` fixture. Coordinates are monitor-local when a monitor
/// is supplied.
pub fn parse_capture_windows(
    json: &str,
    monitor: Option<&CaptureMonitor>,
) -> Result<Vec<CaptureWindow>, ScreenshotError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|err| ScreenshotError::new(format!("parse windows JSON: {err}")))?;
    let array = match &value {
        serde_json::Value::Array(items) => items.as_slice(),
        serde_json::Value::Object(object) => object
            .get("clients")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| ScreenshotError::new("windows JSON has no clients array"))?,
        _ => {
            return Err(ScreenshotError::new(
                "windows JSON must be an object or array",
            ))
        }
    };
    let mut windows: Vec<CaptureWindow> = array
        .iter()
        .take(MAX_CAPTURE_WINDOWS)
        .filter_map(|value| window_value_to_capture(value, monitor))
        .collect();
    sort_capture_windows(&mut windows);
    Ok(windows)
}

pub fn parse_capture_monitors(json: &str) -> Result<Vec<CaptureMonitor>, ScreenshotError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|err| ScreenshotError::new(format!("parse monitors JSON: {err}")))?;
    let array = match &value {
        serde_json::Value::Array(items) => items.as_slice(),
        serde_json::Value::Object(object) => object
            .get("monitors")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| ScreenshotError::new("monitors JSON has no monitors array"))?,
        _ => {
            return Err(ScreenshotError::new(
                "monitors JSON must be an object or array",
            ))
        }
    };
    let mut monitors = Vec::with_capacity(array.len());
    for item in array {
        let Some(object) = item.as_object() else {
            continue;
        };
        let name = object
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let x = object
            .get("x")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0) as f32;
        let y = object
            .get("y")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0) as f32;
        let scale = object
            .get("scale")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(1.0) as f32;
        let width = object
            .get("width")
            .or_else(|| object.get("logical_width"))
            .or_else(|| object.get("w"))
            .and_then(serde_json::Value::as_f64)
            .map(|value| value as f32)
            .unwrap_or_else(|| {
                let physical = object
                    .get("transform")
                    .and_then(|_| object.get("width"))
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0) as f32;
                physical / scale.max(1.0)
            });
        let height = object
            .get("height")
            .or_else(|| object.get("logical_height"))
            .or_else(|| object.get("h"))
            .and_then(serde_json::Value::as_f64)
            .map(|value| value as f32)
            .unwrap_or(0.0);
        if name.is_empty() || width < 1.0 || height < 1.0 {
            continue;
        }
        let mut monitor = CaptureMonitor::new(name, x, y, width, height, scale);
        monitor.focused = object
            .get("focused")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        monitors.push(monitor);
    }
    Ok(monitors)
}

/// Reads live windows from Kit's pinned IPC socket. Blocking I/O: call from a
/// worker thread, never on the shell UI thread.
pub fn fetch_kit_capture_windows(
    monitor: Option<&CaptureMonitor>,
) -> Result<Vec<CaptureWindow>, ScreenshotError> {
    let kit =
        Kit::from_env().map_err(|err| ScreenshotError::new(format!("Kit unavailable: {err}")))?;
    let clients = kit
        .clients()
        .map_err(|err| ScreenshotError::new(format!("Kit all-clients failed: {err}")))?;
    let mut windows: Vec<CaptureWindow> = clients
        .into_iter()
        .take(MAX_CAPTURE_WINDOWS)
        .filter(|client| !client.minimized && client.width > 0 && client.height > 0)
        .filter_map(|client| {
            let window = CaptureWindow {
                id: client.id,
                title: client.title.unwrap_or_default(),
                class: client.app_id.unwrap_or_default(),
                monitor: client.monitor,
                x: client.x as f32,
                y: client.y as f32,
                width: client.width as f32,
                height: client.height as f32,
                floating: client.floating,
                fullscreen: client.fullscreen,
                focused: client.focused,
                minimized: client.minimized,
                tags: client.tags,
            };
            match monitor {
                Some(monitor) => window.visible_in(monitor),
                None => Some(window),
            }
        })
        .collect();
    sort_capture_windows(&mut windows);
    Ok(windows)
}

/// Topmost window at a point (windows must be ordered topmost first).
pub fn window_at_point(windows: &[CaptureWindow], x: f32, y: f32) -> Option<usize> {
    windows.iter().position(|window| window.contains(x, y))
}

/// Geometry argument for `grim -g` / `wf-recorder -g`: global position and even
/// dimensions, matching `Capture.qml`'s `geometry()`.
pub fn capture_geometry_arg(monitor: &CaptureMonitor, region: Rect) -> String {
    let w = ((region.w / 2.0).floor() * 2.0).max(2.0) as i32;
    let h = ((region.h / 2.0).floor() * 2.0).max(2.0) as i32;
    let x = (monitor.x + region.x).round() as i32;
    let y = (monitor.y + region.y).round() as i32;
    format!("{x},{y} {w}x{h}")
}

/// Default annotation ink palette after the theme primary swatch. Matches
/// `ShotStage.qml`'s fixed ink tail.
pub const ANNOTATION_INK_TAIL: [[u8; 3]; 6] = [
    [0xff, 0x54, 0x49],
    [0xff, 0xb3, 0x00],
    [0x2e, 0xcc, 0x71],
    [0x4c, 0x8d, 0xff],
    [0xff, 0xff, 0xff],
    [0x20, 0x21, 0x24],
];

/// Markup-entry default tool. Deliberate Bwliss deviation from Lucidshot,
/// whose editor opens on the arrow tool: every new markup session starts
/// with the pen selected. Switching tools afterwards is unaffected, and
/// re-entering markup re-applies this default.
pub const DEFAULT_MARKUP_TOOL: AnnotationTool = AnnotationTool::Pen;
/// Markup-entry default ink: index into `ink_palette()` picking the red
/// swatch (`ANNOTATION_INK_TAIL[0]`, `#ff5449`) after the theme primary.
pub const DEFAULT_MARKUP_INK_INDEX: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
struct IconFillTween {
    value: f32,
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
    active: bool,
}

impl IconFillTween {
    fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            elapsed: 0.0,
            duration: 0.0,
            active: false,
        }
    }

    fn snap_to(&mut self, value: f32) {
        self.value = value;
        self.from = value;
        self.to = value;
        self.elapsed = 0.0;
        self.duration = 0.0;
        self.active = false;
    }

    fn retarget(&mut self, to: f32, duration: f32) {
        if (self.to - to).abs() < 1e-5 && (self.active || (self.value - to).abs() < 1e-5) {
            return;
        }
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = duration.max(0.0);
        if self.duration <= 1e-5 || (self.value - to).abs() < 1e-6 {
            self.value = to;
            self.active = false;
        } else {
            self.active = true;
        }
    }

    fn advance(&mut self, dt: f32) {
        if !self.active || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.elapsed += dt;
        if self.elapsed >= self.duration {
            self.value = self.to;
            self.active = false;
        } else {
            let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
            self.value = self.from + (self.to - self.from) * screenshot_emphasized_decel(t);
        }
    }
}

fn screenshot_emphasized_decel(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bezier = |u: f32, a: f32, b: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    };
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if bezier(mid, 0.05, 0.1) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier((lo + hi) * 0.5, 0.7, 1.0)
}

/// Pure overlay state: viewport geometry, frozen image identity, selection
/// drag state and the pointer. Rendering and hit-testing are derived from it.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayState {
    pub frozen_path: PathBuf,
    pub image_width: u32,
    pub image_height: u32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub phase: OverlayPhase,
    pub selection: Selection,
    pub pointer: Point,
    pub pointer_in: bool,
    pub mode: OverlayMode,
    pub target: OverlayTarget,
    pub colour_format: OverlayColourFormat,
    pub modifiers: OverlayModifiers,
    pub windows: Vec<CaptureWindow>,
    pub hover_window: Option<usize>,
    pub sample_rgb: Option<[u8; 3]>,
    pub palette: Vec<ColourSample>,
    pub loupe_enabled: bool,
    pub timer_secs: u32,
    pub countdown_remaining: Option<u32>,
    pub timer_fired: bool,
    pub record_countdown: u32,
    pub record_fps: u32,
    pub record_encoder: RecordingEncoder,
    pub mic: bool,
    pub system: bool,
    pub recording_active: bool,
    pub markup: bool,
    /// Markup preview stage (ShotStage): the captured image sits centred
    /// over a dimmed backdrop instead of filling the screen.
    pub preview: bool,
    pub tool: AnnotationTool,
    pub ink_index: usize,
    pub size_index: usize,
    pub styles_open: bool,
    pub annotations: Vec<Annotation>,
    pub redo_annotations: Vec<Annotation>,
    pub draft: Option<Annotation>,
    pub text_input: Option<TextInputState>,
    pub toast: Option<ToastFeedback>,
    pub toast_anim: f32,
    pub target_slide: f32,
    pub hint_fresh: bool,
    /// Edge/window snapping reach in logical pixels; `0` disables snapping.
    pub snap_radius: f32,
    /// Current theme primary, kept in sync by callers so annotations opened
    /// with the first swatch match the active palette.
    pub primary_rgb: [u8; 3],
    anchor: Point,
    pub adjustment: Option<(Selection, Grip)>,
    last_pointer: Point,
    icon_fills: std::collections::HashMap<OverlayAction, IconFillTween>,
    /// Animated `0.0` (bottom) -> `1.0` (top) override for the toolbar flip.
    pub toolbar_high_t: Option<f32>,
}

pub fn sanitize_viewport(value: f32, fallback: u32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback.max(1) as f32
    }
}

pub fn clamp_point(x: f32, y: f32, width: f32, height: f32) -> Point {
    Point {
        x: if x.is_finite() {
            x.clamp(0.0, width)
        } else {
            0.0
        },
        y: if y.is_finite() {
            y.clamp(0.0, height)
        } else {
            0.0
        },
    }
}

impl OverlayState {
    pub fn new(
        frozen_path: impl Into<PathBuf>,
        image_width: u32,
        image_height: u32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Self {
        let image_width = image_width.max(1);
        let image_height = image_height.max(1);
        let mut state = Self {
            frozen_path: frozen_path.into(),
            image_width,
            image_height,
            viewport_width: sanitize_viewport(viewport_width, image_width),
            viewport_height: sanitize_viewport(viewport_height, image_height),
            phase: OverlayPhase::Select,
            selection: Selection::default(),
            pointer: Point::default(),
            pointer_in: false,
            mode: OverlayMode::Screenshot,
            target: OverlayTarget::Region,
            colour_format: OverlayColourFormat::Hex,
            modifiers: OverlayModifiers::NONE,
            windows: Vec::new(),
            hover_window: None,
            sample_rgb: None,
            palette: Vec::new(),
            loupe_enabled: true,
            timer_secs: 0,
            countdown_remaining: None,
            timer_fired: false,
            record_countdown: 3,
            record_fps: 0,
            record_encoder: RecordingEncoder::Auto,
            mic: false,
            system: true,
            recording_active: false,
            markup: false,
            preview: false,
            tool: DEFAULT_MARKUP_TOOL,
            ink_index: DEFAULT_MARKUP_INK_INDEX,
            size_index: 1,
            styles_open: false,
            annotations: Vec::new(),
            redo_annotations: Vec::new(),
            draft: None,
            text_input: None,
            toast: None,
            toast_anim: 1.0,
            target_slide: 0.0,
            hint_fresh: true,
            snap_radius: 0.0,
            primary_rgb: [0xff, 0xb8, 0x94],
            anchor: Point::default(),
            adjustment: None,
            last_pointer: Point::default(),
            icon_fills: std::collections::HashMap::new(),
            toolbar_high_t: None,
        };
        state.snap_icon_fills();
        state
    }

    fn icon_fill_target(&self, action: OverlayAction) -> Option<bool> {
        match action {
            OverlayAction::Mode(mode) => Some(self.mode == mode),
            OverlayAction::Target(target) => Some(self.target == target),
            OverlayAction::Tool(tool) => Some(self.tool == tool),
            OverlayAction::ToggleMarkup => Some(self.markup),
            OverlayAction::ToggleStyles => Some(self.styles_open),
            OverlayAction::ToggleMic => Some(self.mic),
            OverlayAction::ToggleSystem => Some(self.system),
            OverlayAction::CycleTimer => {
                let timer_value = if self.mode == OverlayMode::Record {
                    self.record_countdown
                } else {
                    self.countdown_remaining.unwrap_or(self.timer_secs)
                };
                Some(timer_value > 0)
            }
            _ => None,
        }
    }

    fn stateful_icon_actions() -> Vec<OverlayAction> {
        let mut actions = Vec::new();
        actions.extend(OverlayMode::ALL.map(OverlayAction::Mode));
        actions.extend([OverlayTarget::Region, OverlayTarget::Window].map(OverlayAction::Target));
        actions.extend(AnnotationTool::ALL.map(OverlayAction::Tool));
        actions.extend([
            OverlayAction::ToggleMarkup,
            OverlayAction::ToggleStyles,
            OverlayAction::ToggleMic,
            OverlayAction::ToggleSystem,
            OverlayAction::CycleTimer,
        ]);
        actions
    }

    /// Snaps active-state icon fills to the current state (used on creation so
    /// only subsequent state changes morph).
    pub fn snap_icon_fills(&mut self) {
        for action in Self::stateful_icon_actions() {
            let target = if self.icon_fill_target(action).unwrap_or(false) {
                1.0
            } else {
                0.0
            };
            self.icon_fills.insert(action, IconFillTween::new(target));
        }
    }

    /// Current Material Symbols FILL value for a toolbar button icon.
    pub fn icon_fill(&self, action: OverlayAction) -> f32 {
        self.icon_fills
            .get(&action)
            .map(|tween| tween.value)
            .unwrap_or_else(|| {
                if self.icon_fill_target(action).unwrap_or(false) {
                    1.0
                } else {
                    0.0
                }
            })
            .clamp(0.0, 1.0)
    }

    /// Advances active-tool icon fill tweens (emphasized decel, `look.ms(200)`).
    /// Reduced motion snaps to the target.
    pub fn advance_icon_fills(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let duration = if reduced {
            0.0
        } else {
            (look.ms(200.0) / 1000.0).max(0.0)
        };
        let mut changed = false;
        for action in Self::stateful_icon_actions() {
            let target = if self.icon_fill_target(action).unwrap_or(false) {
                1.0
            } else {
                0.0
            };
            let tween = self
                .icon_fills
                .entry(action)
                .or_insert_with(|| IconFillTween::new(target));
            if reduced {
                if (tween.value - target).abs() > 1e-5 || tween.active {
                    changed = true;
                }
                tween.snap_to(target);
            } else {
                let before = tween.value;
                tween.retarget(target, duration);
                if dt.is_finite() {
                    tween.advance(dt.max(0.0));
                }
                changed |= (tween.value - before).abs() > 1e-5 || tween.active;
            }
        }
        changed
    }

    pub fn set_theme_primary(&mut self, rgb: [u8; 3]) {
        self.primary_rgb = rgb;
    }

    /// Keeps annotation ink swatch 0 in sync with the active shell theme.
    pub fn sync_theme(&mut self, theme: &ThemePalette) {
        self.primary_rgb = theme.primary;
    }

    pub fn ink_palette(&self) -> [[u8; 3]; 7] {
        [
            self.primary_rgb,
            ANNOTATION_INK_TAIL[0],
            ANNOTATION_INK_TAIL[1],
            ANNOTATION_INK_TAIL[2],
            ANNOTATION_INK_TAIL[3],
            ANNOTATION_INK_TAIL[4],
            ANNOTATION_INK_TAIL[5],
        ]
    }

    pub fn current_ink_rgb(&self) -> [u8; 3] {
        let palette = self.ink_palette();
        palette[self.ink_index.min(palette.len() - 1)]
    }

    pub fn is_marking(&self) -> bool {
        self.markup && self.phase == OverlayPhase::Selected && self.has_selection()
    }

    pub fn set_modifiers(&mut self, modifiers: OverlayModifiers) {
        self.modifiers = modifiers;
    }

    pub fn set_windows(&mut self, windows: Vec<CaptureWindow>) {
        self.windows = windows;
        self.hover_window = if self.pointer_in && self.phase == OverlayPhase::Select {
            window_at_point(&self.windows, self.pointer.x, self.pointer.y)
        } else {
            None
        };
    }

    pub fn window_at(&self, x: f32, y: f32) -> Option<usize> {
        window_at_point(&self.windows, x, y)
    }

    pub fn hovered_window(&self) -> Option<&CaptureWindow> {
        self.hover_window.and_then(|index| self.windows.get(index))
    }

    pub fn selection_window(&self) -> Option<&CaptureWindow> {
        self.windows.iter().find(|window| {
            let selection = window.selection();
            (selection.x - self.selection.x).abs() < 0.75
                && (selection.y - self.selection.y).abs() < 0.75
                && (selection.w - self.selection.w).abs() < 0.75
                && (selection.h - self.selection.h).abs() < 0.75
        })
    }

    fn clamp_selection(&self, x: f32, y: f32, w: f32, h: f32) -> Selection {
        let max_w = self.viewport_width.max(0.0);
        let max_h = self.viewport_height.max(0.0);
        let w = if w.is_finite() {
            w.clamp(0.0, max_w)
        } else {
            0.0
        };
        let h = if h.is_finite() {
            h.clamp(0.0, max_h)
        } else {
            0.0
        };
        let x = if x.is_finite() {
            x.clamp(0.0, (max_w - w).max(0.0))
        } else {
            0.0
        };
        let y = if y.is_finite() {
            y.clamp(0.0, (max_h - h).max(0.0))
        } else {
            0.0
        };
        Selection { x, y, w, h }
    }

    /// Sets the selection from a window, clipped to the viewport.
    pub fn select_window_index(&mut self, index: usize) -> bool {
        let Some(window) = self.windows.get(index).cloned() else {
            return false;
        };
        self.adjustment = None;
        self.draft = None;
        self.text_input = None;
        self.selection = self.clamp_selection(window.x, window.y, window.width, window.height);
        if !self.has_selection() {
            return false;
        }
        self.phase = OverlayPhase::Selected;
        if self.markup {
            self.apply_markup_defaults();
        }
        self.hover_window = Some(index);
        true
    }

    pub fn select_window_at(&mut self, x: f32, y: f32) -> bool {
        let Some(index) = self.window_at(x, y) else {
            return false;
        };
        self.select_window_index(index)
    }

    pub fn set_toast(&mut self, text: impl Into<String>, icon: &'static str, warn: bool) {
        self.toast = Some(ToastFeedback {
            text: text.into(),
            icon,
            warn,
        });
        self.toast_anim = 0.0;
        self.hint_fresh = true;
    }

    pub fn advance_toast(&mut self, dt: f32) -> bool {
        let mut changed = false;
        if self.toast.is_some() && self.toast_anim < 1.0 {
            let next = (self.toast_anim + dt.max(0.0) / 0.28).min(1.0);
            if (next - self.toast_anim).abs() > 1e-4 {
                self.toast_anim = next;
                changed = true;
            }
        }
        let target_goal = if self.target == OverlayTarget::Window {
            1.0
        } else {
            0.0
        };
        let diff = target_goal - self.target_slide;
        if diff.abs() > 0.002 {
            let k = (1.0 - (-dt.max(0.0) * 18.0).exp()).clamp(0.0, 1.0);
            self.target_slide += diff * k;
            if (target_goal - self.target_slide).abs() <= 0.002 {
                self.target_slide = target_goal;
            }
            changed = true;
        } else if self.target_slide != target_goal {
            self.target_slide = target_goal;
            changed = true;
        }
        changed
    }

    pub fn clear_toast(&mut self) {
        self.toast = None;
        self.toast_anim = 1.0;
    }

    pub fn notify_saved(&mut self, path: &Path) {
        self.set_toast(
            format!("Saved to {}", path.display()),
            "check_circle",
            false,
        );
    }

    pub fn notify_copied(&mut self) {
        self.set_toast("Copied to clipboard", "content_copy", false);
    }

    pub fn notify_copied_text(&mut self, text: &str) {
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            self.set_toast("Copied: \"\"", "check_circle", false);
            return;
        }
        let limit = 42;
        let preview = if collapsed.chars().count() > limit {
            let cut: String = collapsed.chars().take(limit - 1).collect();
            format!("{cut}…")
        } else {
            collapsed
        };
        self.set_toast(format!("Copied: \"{preview}\""), "check_circle", false);
    }

    pub fn notify_error(&mut self, message: impl Into<String>) {
        self.set_toast(message, "warning", true);
    }

    /// Refreshes the colour-picker sample from the current pointer position.
    pub fn update_sample(&mut self, image: &FrozenImage) {
        if self.mode == OverlayMode::Colour {
            self.sample_rgb = image.rgb_for_logical(
                self.pointer.x,
                self.pointer.y,
                self.viewport_width,
                self.viewport_height,
            );
        }
    }

    pub fn mode_hint(&self) -> String {
        if let Some(toast) = &self.toast {
            return toast.text.clone();
        }
        if self.text_input.is_some() {
            return "Type your text  ·  Enter to commit  ·  Esc to cancel".to_owned();
        }
        if self.phase == OverlayPhase::Select {
            if self.mode == OverlayMode::Colour {
                return OverlayMode::Colour.hint().to_owned();
            }
            if self.target == OverlayTarget::Window {
                return "Click a window".to_owned();
            }
            return self.mode.hint().to_owned();
        }
        if self.is_marking() {
            return format!(
                "{}  ·  drag inside the selection  ·  Enter to save",
                self.tool.label()
            );
        }
        if self.phase == OverlayPhase::Selected && self.mode == OverlayMode::Record {
            return "Enter starts recording".to_owned();
        }
        String::new()
    }

    /// Physical pixels per logical overlay pixel (horizontal scale).
    pub fn ratio(&self) -> f32 {
        self.image_width as f32 / self.viewport_width
    }

    pub fn has_selection(&self) -> bool {
        self.selection.w >= MIN_SELECTION_SIZE && self.selection.h >= MIN_SELECTION_SIZE
    }

    pub fn selection_bottom(&self) -> f32 {
        self.selection.y + self.selection.h
    }

    pub fn selection_right(&self) -> f32 {
        self.selection.x + self.selection.w
    }

    /// Converts the current selection into clamped physical pixels. Returns
    /// `None` when no real selection exists.
    pub fn selection_pixels(&self) -> Option<PixelRect> {
        if !self.has_selection() {
            return None;
        }
        Some(self.rect_to_pixels(self.selection))
    }

    /// Pixels that Save/Copy/Enter capture: the selection when present,
    /// otherwise the whole frozen frame (matching Lucidshot's Enter action).
    pub fn capture_pixels(&self) -> PixelRect {
        self.selection_pixels().unwrap_or(PixelRect {
            x: 0,
            y: 0,
            w: self.image_width,
            h: self.image_height,
        })
    }

    fn rect_to_pixels(&self, sel: Selection) -> PixelRect {
        let span = |start: f32, len: f32, logical_total: f32, pixels_total: u32| -> (u32, u32) {
            let total = logical_total.max(1.0);
            let scale = pixels_total as f32 / total;
            let a = (start.clamp(0.0, total) * scale)
                .round()
                .clamp(0.0, pixels_total as f32) as u32;
            let b = ((start + len).clamp(0.0, total) * scale)
                .round()
                .clamp(0.0, pixels_total as f32) as u32;
            let begin = a.min(pixels_total.saturating_sub(1));
            let mut size = b.saturating_sub(a).max(1);
            if size > pixels_total - begin {
                size = pixels_total - begin;
            }
            (begin, size.max(1))
        };
        let (x, w) = span(sel.x, sel.w, self.viewport_width, self.image_width);
        let (y, h) = span(sel.y, sel.h, self.viewport_height, self.image_height);
        PixelRect { x, y, w, h }
    }

    pub fn select_whole(&mut self) {
        self.adjustment = None;
        self.timer_fired = false;
        self.selection = Selection {
            x: 0.0,
            y: 0.0,
            w: self.viewport_width,
            h: self.viewport_height,
        };
        self.phase = OverlayPhase::Selected;
        if self.markup {
            self.apply_markup_defaults();
        }
    }

    pub fn set_timer_secs(&mut self, seconds: u32) {
        self.timer_secs = seconds;
        self.timer_fired = false;
        if self.timer_secs == 0 {
            self.countdown_remaining = None;
        }
    }

    pub fn set_record_countdown(&mut self, seconds: u32) {
        self.record_countdown = seconds;
    }

    pub fn set_loupe_enabled(&mut self, enabled: bool) {
        self.loupe_enabled = enabled;
    }

    pub fn clear_selection(&mut self) {
        self.adjustment = None;
        self.selection = Selection::default();
        self.phase = OverlayPhase::Select;
        self.timer_fired = false;
    }

    fn snap_value(&self, value: f32, horizontal: bool) -> f32 {
        if self.snap_radius <= 0.0 {
            return value;
        }
        let reach = self.snap_radius;
        let mut lines = if horizontal {
            vec![0.0, self.viewport_width]
        } else {
            vec![0.0, self.viewport_height]
        };
        for window in &self.windows {
            if horizontal {
                lines.push(window.x);
                lines.push(window.x + window.width);
            } else {
                lines.push(window.y);
                lines.push(window.y + window.height);
            }
        }
        let mut best = value;
        let mut gap = reach + 0.001;
        for line in lines {
            let distance = (line - value).abs();
            if distance < gap {
                gap = distance;
                best = line;
            }
        }
        best
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        let point = clamp_point(x, y, self.viewport_width, self.viewport_height);
        self.pointer = point;
        self.pointer_in = true;
        if let Some(mut draft) = self.draft.take() {
            let modifiers = self.modifiers;
            match draft.tool {
                AnnotationTool::Pen | AnnotationTool::Highlighter => {
                    let last = draft.points.last().copied().unwrap_or(draft.start);
                    let dx = point.x - last.x;
                    let dy = point.y - last.y;
                    if dx * dx + dy * dy >= 2.25 || draft.points.len() < 2 {
                        draft.points.push(point);
                    }
                    draft.end = point;
                }
                _ => {
                    let mut end = point;
                    if !modifiers.ctrl && self.snap_radius > 0.0 {
                        end.x = self.snap_value(end.x, true);
                        end.y = self.snap_value(end.y, false);
                    }
                    if modifiers.shift {
                        let dx = end.x - draft.start.x;
                        let dy = end.y - draft.start.y;
                        if draft.tool == AnnotationTool::Arrow {
                            let length = dx.hypot(dy);
                            let angle = (dy.atan2(dx) / (std::f32::consts::PI / 4.0)).round()
                                * (std::f32::consts::PI / 4.0);
                            end.x = draft.start.x + angle.cos() * length;
                            end.y = draft.start.y + angle.sin() * length;
                        } else {
                            let side = dx.abs().max(dy.abs());
                            end.x = draft.start.x + if dx < 0.0 { -side } else { side };
                            end.y = draft.start.y + if dy < 0.0 { -side } else { side };
                        }
                    }
                    draft.end = end;
                    if modifiers.alt && draft.tool != AnnotationTool::Arrow {
                        draft.centered = true;
                    }
                }
            }
            self.draft = Some(draft);
            self.last_pointer = point;
            return;
        }
        if self.phase == OverlayPhase::Drag {
            if self.modifiers.space && self.selection.w > 0.0 && self.selection.h > 0.0 {
                let dx = point.x - self.last_pointer.x;
                let dy = point.y - self.last_pointer.y;
                self.selection.x = (self.selection.x + dx)
                    .clamp(0.0, (self.viewport_width - self.selection.w).max(0.0));
                self.selection.y = (self.selection.y + dy)
                    .clamp(0.0, (self.viewport_height - self.selection.h).max(0.0));
                self.anchor.x += dx;
                self.anchor.y += dy;
                self.last_pointer = point;
                return;
            }
            if let Some((s, grip)) = self.adjustment {
                let dx = point.x - self.anchor.x;
                let dy = point.y - self.anchor.y;
                if grip == Grip(0, 0) {
                    self.selection.x = (s.x + dx).clamp(0., (self.viewport_width - s.w).max(0.));
                    self.selection.y = (s.y + dy).clamp(0., (self.viewport_height - s.h).max(0.));
                } else {
                    let (mut x, w) = adjust_axis(s.x, s.w, dx, grip.0, self.viewport_width);
                    let (mut y, mut h) = adjust_axis(s.y, s.h, dy, grip.1, self.viewport_height);
                    if self.modifiers.shift && grip.0 != 0 && grip.1 != 0 {
                        // Lock the original aspect ratio while reshaping a corner.
                        let aspect = if s.h > 0.0 { s.w / s.h } else { 1.0 };
                        let target_h = if aspect > 0.0 { w / aspect } else { h };
                        h = target_h.clamp(MIN_DRAG_SIZE, self.viewport_height.max(MIN_DRAG_SIZE));
                        if grip.0 < 0 {
                            x = (s.x + s.w - w).max(0.0);
                        }
                        if grip.1 < 0 {
                            y = (s.y + s.h - h).max(0.0);
                        }
                    }
                    self.selection = self.clamp_selection(x, y, w, h);
                }
                self.last_pointer = point;
                return;
            }
            let mut target = point;
            if !self.modifiers.ctrl && self.snap_radius > 0.0 && !self.windows.is_empty() {
                target.x = self.snap_value(target.x, true);
                target.y = self.snap_value(target.y, false);
            }
            let mut dx = target.x - self.anchor.x;
            let mut dy = target.y - self.anchor.y;
            if self.modifiers.shift {
                let side = dx.abs().max(dy.abs());
                dx = if dx < 0.0 { -side } else { side };
                dy = if dy < 0.0 { -side } else { side };
            }
            let selection = if self.modifiers.alt {
                Selection {
                    x: self.anchor.x - dx.abs(),
                    y: self.anchor.y - dy.abs(),
                    w: dx.abs() * 2.0,
                    h: dy.abs() * 2.0,
                }
            } else {
                Selection {
                    x: self.anchor.x.min(self.anchor.x + dx),
                    y: self.anchor.y.min(self.anchor.y + dy),
                    w: dx.abs(),
                    h: dy.abs(),
                }
            };
            self.selection =
                self.clamp_selection(selection.x, selection.y, selection.w, selection.h);
        }
        if self.phase == OverlayPhase::Select {
            let hover = if self.mode == OverlayMode::Colour || self.target == OverlayTarget::Window
            {
                self.window_at(point.x, point.y)
            } else {
                self.window_at(point.x, point.y)
            };
            self.hover_window = hover;
            if self.mode == OverlayMode::Colour {
                self.sample_rgb = None;
            }
        } else if self.phase == OverlayPhase::Selected {
            self.hover_window = None;
        }
        self.last_pointer = point;
    }

    pub fn pointer_leave(&mut self) {
        self.pointer_in = false;
        self.hover_window = None;
        if self.mode == OverlayMode::Colour {
            self.sample_rgb = None;
        }
    }

    pub fn pointer_move_with_modifiers(&mut self, x: f32, y: f32, modifiers: OverlayModifiers) {
        self.modifiers = modifiers;
        self.pointer_move(x, y);
    }

    pub fn pointer_down_with_modifiers(&mut self, x: f32, y: f32, modifiers: OverlayModifiers) {
        self.modifiers = modifiers;
        self.pointer_down(x, y);
    }

    pub fn pointer_up_with_modifiers(&mut self, x: f32, y: f32, modifiers: OverlayModifiers) {
        self.modifiers = modifiers;
        self.pointer_up(x, y);
    }

    pub fn stage_press_with_modifiers(
        &mut self,
        x: f32,
        y: f32,
        modifiers: OverlayModifiers,
        look: &LookConfig,
    ) {
        self.modifiers = modifiers;
        self.stage_press(x, y, look);
    }

    pub fn stage_press(&mut self, x: f32, y: f32, look: &LookConfig) {
        if self.mode == OverlayMode::Colour {
            self.pointer = clamp_point(x, y, self.viewport_width, self.viewport_height);
            self.pointer_in = true;
            return;
        }
        if self.is_marking() {
            if self.text_input.is_some() {
                self.commit_text();
            }
            if self.tool != AnnotationTool::Move {
                self.begin_annotation_at(x, y, look);
                return;
            }
        }
        let s = self.selection;
        if self.phase == OverlayPhase::Selected {
            let radius = look.dp(28.) * 0.5;
            let grip = grips(s, look)
                .filter(|g| {
                    let p = g.center(s);
                    (x - p.x).abs() <= radius && (y - p.y).abs() <= radius
                })
                .min_by(|a, b| {
                    let distance = |g: Grip| {
                        let p = g.center(s);
                        (x - p.x).hypot(y - p.y)
                    };
                    distance(*a).total_cmp(&distance(*b))
                });
            let inside = x >= s.x && x <= s.x + s.w && y >= s.y && y <= s.y + s.h;
            if let Some(g) = grip.or_else(|| inside.then_some(Grip(0, 0))) {
                self.anchor = Point { x, y };
                self.last_pointer = Point { x, y };
                self.adjustment = Some((s, g));
                self.phase = OverlayPhase::Drag;
                self.pointer_move(x, y);
                return;
            }
        }
        self.pointer_down(x, y);
    }

    fn begin_annotation_at(&mut self, x: f32, y: f32, look: &LookConfig) {
        let point = clamp_point(x, y, self.viewport_width, self.viewport_height);
        let tool = self.tool;
        let color = self.current_ink_rgb();
        let size = tool.size_for(self.size_index, look);
        self.pointer = point;
        self.pointer_in = true;
        self.draft = None;
        match tool {
            AnnotationTool::Move => {}
            AnnotationTool::Text => {
                self.text_input = Some(TextInputState {
                    position: point,
                    text: String::new(),
                    size,
                });
            }
            AnnotationTool::Step => {
                let number = self.next_step_number();
                self.add_annotation(Annotation::step(color, size, point, number));
            }
            AnnotationTool::Pen | AnnotationTool::Highlighter => {
                self.draft = Some(Annotation::stroke(tool, color, size, point));
            }
            _ => {
                self.draft = Some(Annotation::segment(tool, color, size, point, point));
            }
        }
    }

    fn next_step_number(&self) -> u32 {
        self.annotations
            .iter()
            .filter(|annotation| annotation.tool == AnnotationTool::Step)
            .map(|annotation| annotation.number)
            .max()
            .unwrap_or(0)
            + 1
    }

    pub fn add_annotation(&mut self, annotation: Annotation) {
        self.annotations.push(annotation);
        if self.annotations.len() > 1024 {
            self.annotations.remove(0);
        }
        self.redo_annotations.clear();
        self.hint_fresh = true;
    }

    pub fn commit_text(&mut self) {
        let Some(input) = self.text_input.take() else {
            return;
        };
        let text = input.text.trim();
        if text.is_empty() {
            return;
        }
        let annotation = Annotation::text_note(
            self.current_ink_rgb(),
            input.size.max(8.0),
            input.position,
            text.to_owned(),
        );
        self.add_annotation(annotation);
    }

    pub fn cancel_text(&mut self) {
        self.text_input = None;
    }

    /// Starts a fresh region drag. Callers should hit-test the toolbar before
    /// forwarding pointer presses to the stage.
    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.adjustment = None;
        self.draft = None;
        let mut point = clamp_point(x, y, self.viewport_width, self.viewport_height);
        if !self.modifiers.ctrl
            && self.snap_radius > 0.0
            && !self.windows.is_empty()
            && self.target == OverlayTarget::Region
        {
            point.x = self.snap_value(point.x, true);
            point.y = self.snap_value(point.y, false);
        }
        self.anchor = point;
        self.last_pointer = point;
        self.pointer = point;
        self.pointer_in = true;
        self.timer_fired = false;
        self.selection = Selection {
            x: point.x,
            y: point.y,
            w: 0.0,
            h: 0.0,
        };
        self.phase = OverlayPhase::Drag;
    }

    /// Finishes a drag. A click or sub-4px drag clears the selection and
    /// returns to selecting, matching Lucidshot; a real drag enters Selected.
    pub fn pointer_up(&mut self, x: f32, y: f32) {
        self.pointer_move(x, y);
        if let Some(draft) = self.draft.take() {
            let keep = match draft.tool {
                AnnotationTool::Pen | AnnotationTool::Highlighter => !draft.points.is_empty(),
                AnnotationTool::Arrow => {
                    let dx = draft.end.x - draft.start.x;
                    let dy = draft.end.y - draft.start.y;
                    dx * dx + dy * dy >= 64.0
                }
                _ => {
                    let rect = draft.box_rect();
                    rect.w >= MIN_ANNOTATION_AREA && rect.h >= MIN_ANNOTATION_AREA
                }
            };
            if keep {
                self.add_annotation(draft);
            }
            return;
        }
        self.adjustment = None;
        if self.phase != OverlayPhase::Drag {
            return;
        }
        if self.selection.w < MIN_DRAG_SIZE || self.selection.h < MIN_DRAG_SIZE {
            let previous = self.selection;
            self.selection = Selection::default();
            self.phase = OverlayPhase::Select;
            if self.select_window_at(x, y) {
                return;
            }
            let _ = previous;
        } else {
            self.phase = OverlayPhase::Selected;
            if self.markup {
                // A fresh selection with markup preset starts marking up.
                self.apply_markup_defaults();
            }
        }
    }

    pub fn pointer_cancel(&mut self) {
        if self.text_input.take().is_some() {
            return;
        }
        if self.draft.take().is_some() {
            return;
        }
        if let Some((selection, _)) = self.adjustment.take() {
            self.selection = selection;
            self.phase = OverlayPhase::Selected;
        } else {
            self.clear_selection();
        }
    }

    pub fn set_mode(&mut self, mode: OverlayMode) {
        if self.mode == mode || self.phase == OverlayPhase::Drag {
            return;
        }
        if mode == OverlayMode::Record && self.recording_active {
            return;
        }
        self.mode = mode;
        self.draft = None;
        self.text_input = None;
        self.styles_open = false;
        self.clear_selection();
        self.hover_window = None;
        self.sample_rgb = None;
        self.hint_fresh = true;
    }

    pub fn set_target(&mut self, target: OverlayTarget) {
        if self.target == target || self.phase == OverlayPhase::Drag {
            return;
        }
        self.target = target;
        self.draft = None;
        self.text_input = None;
        self.clear_selection();
        self.hover_window = if self.pointer_in {
            self.window_at(self.pointer.x, self.pointer.y)
        } else {
            None
        };
        self.hint_fresh = true;
    }

    pub fn cycle_timer(&mut self) -> u32 {
        const STEPS: [u32; 4] = [0, 3, 5, 10];
        let current = if self.mode == OverlayMode::Record {
            self.record_countdown
        } else {
            self.timer_secs
        };
        let index = STEPS.iter().position(|step| *step == current).unwrap_or(0);
        let next = STEPS[(index + 1) % STEPS.len()];
        if self.mode == OverlayMode::Record {
            self.record_countdown = next;
        } else {
            self.timer_secs = next;
        }
        next
    }

    pub fn start_countdown(&mut self) -> bool {
        if self.timer_secs == 0 {
            return false;
        }
        self.countdown_remaining = Some(self.timer_secs);
        self.timer_fired = false;
        true
    }

    /// Decrements the self-timer; returns true when the countdown just finished.
    pub fn tick_countdown(&mut self) -> bool {
        let Some(remaining) = self.countdown_remaining else {
            return false;
        };
        if remaining <= 1 {
            self.countdown_remaining = None;
            self.timer_fired = true;
            true
        } else {
            self.countdown_remaining = Some(remaining - 1);
            false
        }
    }

    pub fn cancel_countdown(&mut self) {
        self.countdown_remaining = None;
        self.timer_fired = false;
    }

    /// Applies the markup-entry defaults (pen, red ink). Called when a
    /// markup session starts, however it was entered: toggling markup on,
    /// a selection committing while markup is preset, or the shell's
    /// markup-preview stage. Later tool/ink choices are untouched.
    fn apply_markup_defaults(&mut self) {
        self.tool = DEFAULT_MARKUP_TOOL;
        self.ink_index = DEFAULT_MARKUP_INK_INDEX;
    }

    /// Enters markup mode with the entry-default pen/red selection.
    pub fn enter_markup(&mut self) {
        self.markup = true;
        self.apply_markup_defaults();
        self.styles_open = false;
        self.hint_fresh = true;
    }

    pub fn toggle_markup(&mut self) {
        if self.markup {
            self.leave_markup();
        } else {
            self.enter_markup();
        }
    }

    pub fn leave_markup(&mut self) {
        self.markup = false;
        self.styles_open = false;
        self.draft = None;
        self.text_input = None;
        self.annotations.clear();
        self.redo_annotations.clear();
        self.adjustment = None;
        self.selection = Selection::default();
        self.phase = OverlayPhase::Select;
        self.timer_fired = false;
    }

    pub fn select_tool(&mut self, tool: AnnotationTool) {
        if self.text_input.is_some() {
            self.commit_text();
        }
        self.tool = tool;
        self.styles_open = false;
        self.hint_fresh = true;
    }

    pub fn select_ink(&mut self, index: usize) {
        self.ink_index = index.min(ANNOTATION_INK_TAIL.len());
        self.styles_open = false;
    }

    pub fn select_size(&mut self, index: usize) {
        self.size_index = index.min(2);
        self.styles_open = false;
    }

    pub fn undo_annotation(&mut self) {
        if self.text_input.take().is_some() {
            return;
        }
        if self.draft.take().is_some() {
            return;
        }
        if let Some(annotation) = self.annotations.pop() {
            self.redo_annotations.push(annotation);
            self.hint_fresh = true;
        }
    }

    pub fn redo_annotation(&mut self) {
        if let Some(annotation) = self.redo_annotations.pop() {
            self.annotations.push(annotation);
            self.hint_fresh = true;
        }
    }

    pub fn nudge_selection(&mut self, dx: f32, dy: f32, grow: bool) {
        if !self.has_selection()
            || (self.phase != OverlayPhase::Selected && self.phase != OverlayPhase::Drag)
        {
            return;
        }
        let min: f32 = 8.0;
        if grow {
            let w = (self.selection.w + dx).clamp(
                min.min(self.viewport_width),
                (self.viewport_width - self.selection.x).max(min),
            );
            let h = (self.selection.h + dy).clamp(
                min.min(self.viewport_height),
                (self.viewport_height - self.selection.y).max(min),
            );
            self.selection.w = w;
            self.selection.h = h;
        } else {
            self.selection.x = (self.selection.x + dx)
                .clamp(0.0, (self.viewport_width - self.selection.w).max(0.0));
            self.selection.y = (self.selection.y + dy)
                .clamp(0.0, (self.viewport_height - self.selection.h).max(0.0));
        }
        self.hover_window = None;
    }

    /// Samples the pixel under the pointer from the frozen frame.
    pub fn sample_pointer(&mut self, image: &FrozenImage, keep: bool) -> Option<ColourSample> {
        let rgb = image.rgb_for_logical(
            self.pointer.x,
            self.pointer.y,
            self.viewport_width,
            self.viewport_height,
        )?;
        self.sample_rgb = Some(rgb);
        let sample = ColourSample {
            rgb,
            hex: colour_hex(rgb),
            value: format_colour(rgb, self.colour_format),
        };
        if keep {
            self.palette.retain(|entry| entry.hex != sample.hex);
            self.palette.push(sample.clone());
            if self.palette.len() > 10 {
                self.palette.remove(0);
            }
        }
        Some(sample)
    }

    /// Convenience colour-picker click at explicit overlay coordinates.
    pub fn pick_colour_at(
        &mut self,
        image: &FrozenImage,
        x: f32,
        y: f32,
        keep: bool,
    ) -> Option<ColourSample> {
        self.pointer = clamp_point(x, y, self.viewport_width, self.viewport_height);
        self.pointer_in = true;
        self.pick_colour(image, keep)
    }

    /// Colour-picker click: samples, copies the formatted value to the
    /// clipboard and (with Shift) collects it in the palette.
    pub fn pick_colour(&mut self, image: &FrozenImage, keep: bool) -> Option<ColourSample> {
        let sample = self.sample_pointer(image, keep)?;
        let copied = copy_text_to_clipboard(&sample.value);
        if keep {
            self.set_toast(
                format!("Added {}  ·  {} colours", sample.value, self.palette.len()),
                "palette",
                !copied,
            );
        } else {
            self.set_toast(
                if copied {
                    format!("Copied {}", sample.value)
                } else {
                    sample.value.clone()
                },
                if copied { "content_copy" } else { "warning" },
                !copied,
            );
        }
        Some(sample)
    }

    pub fn palette_text(&self) -> String {
        self.palette
            .iter()
            .map(|entry| entry.value.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn copy_palette(&mut self) -> bool {
        if self.palette.is_empty() {
            return false;
        }
        let copied = copy_text_to_clipboard(&self.palette_text());
        let count = self.palette.len();
        let message = if count == 1 {
            "Colour copied".to_owned()
        } else {
            format!("{count} colours copied")
        };
        self.set_toast(message, if copied { "palette" } else { "warning" }, !copied);
        copied
    }

    pub fn clear_palette(&mut self) {
        self.palette.clear();
        self.sample_rgb = None;
    }

    /// Handles keyboard input with modifiers. Returns a toolbar action when the
    /// key asks to leave the overlay (Save/Copy/Cancel).
    pub fn handle_key_with_modifiers(
        &mut self,
        key: OverlayKey,
        modifiers: OverlayModifiers,
    ) -> Option<ToolbarAction> {
        self.modifiers = modifiers;
        if self.text_input.is_some() {
            match key {
                OverlayKey::Escape => self.cancel_text(),
                OverlayKey::Enter => self.commit_text(),
                OverlayKey::Backspace => {
                    if let Some(input) = self.text_input.as_mut() {
                        input.text.pop();
                    }
                }
                OverlayKey::Space => {
                    if let Some(input) = self.text_input.as_mut() {
                        input.text.push(' ');
                    }
                }
                OverlayKey::Char(character) if !character.is_control() => {
                    if let Some(input) = self.text_input.as_mut() {
                        input.text.push(character);
                    }
                }
                _ => {}
            }
            return None;
        }
        match key {
            OverlayKey::Escape => {
                if self.countdown_remaining.is_some() {
                    self.cancel_countdown();
                    return None;
                }
                Some(ToolbarAction::Cancel)
            }
            OverlayKey::Enter => {
                if self.phase == OverlayPhase::Drag {
                    None
                } else if !self.markup
                    && self.mode == OverlayMode::Screenshot
                    && self.timer_secs > 0
                    && !self.timer_fired
                    && self.countdown_remaining.is_none()
                {
                    self.start_countdown();
                    None
                } else if !self.markup
                    && self.mode == OverlayMode::Screenshot
                    && self.countdown_remaining.is_some()
                {
                    None
                } else if self.mode == OverlayMode::Screenshot
                    && self.markup
                    && self.is_marking()
                    && !self.annotations.is_empty()
                {
                    Some(ToolbarAction::Save)
                } else {
                    Some(ToolbarAction::Save)
                }
            }
            OverlayKey::Tab => {
                if self.phase != OverlayPhase::Selected && self.mode != OverlayMode::Colour {
                    self.set_target(if self.target == OverlayTarget::Region {
                        OverlayTarget::Window
                    } else {
                        OverlayTarget::Region
                    });
                }
                None
            }
            OverlayKey::Left | OverlayKey::Right | OverlayKey::Up | OverlayKey::Down => {
                let step = if modifiers.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match key {
                    OverlayKey::Left => (-step, 0.0),
                    OverlayKey::Right => (step, 0.0),
                    OverlayKey::Up => (0.0, -step),
                    OverlayKey::Down => (0.0, step),
                    _ => (0.0, 0.0),
                };
                self.nudge_selection(dx, dy, modifiers.alt);
                None
            }
            OverlayKey::Delete | OverlayKey::Backspace => {
                if self.is_marking() {
                    self.undo_annotation();
                }
                None
            }
            OverlayKey::Space => None,
            OverlayKey::Char(character) => {
                let upper = character.to_ascii_uppercase();
                if modifiers.ctrl {
                    match upper {
                        'Z' => {
                            if modifiers.shift {
                                self.redo_annotation();
                            } else {
                                self.undo_annotation();
                            }
                        }
                        'Y' => self.redo_annotation(),
                        'C' if self.is_marking() => return Some(ToolbarAction::Copy),
                        'S' if self.is_marking() => return Some(ToolbarAction::Save),
                        _ => {}
                    }
                    return None;
                }
                if self.is_marking() {
                    if let Some(tool) = AnnotationTool::ALL
                        .iter()
                        .copied()
                        .find(|tool| tool.shortcut() == upper)
                    {
                        self.select_tool(tool);
                    }
                    return None;
                }
                if self.phase != OverlayPhase::Select {
                    return None;
                }
                match upper {
                    'S' => self.set_mode(OverlayMode::Screenshot),
                    'R' => self.set_mode(OverlayMode::Record),
                    'T' => self.set_mode(OverlayMode::Text),
                    'C' => self.set_mode(OverlayMode::Colour),
                    'W' => self.set_target(OverlayTarget::Window),
                    'E' => {
                        if self.mode == OverlayMode::Screenshot {
                            self.toggle_markup();
                        }
                    }
                    _ => {}
                }
                None
            }
        }
    }

    /// Keyboard support: Escape cancels the overlay; Enter confirms the
    /// primary Save action (whole frame when nothing is selected).
    pub fn handle_key(&mut self, key: OverlayKey) -> Option<ToolbarAction> {
        let modifiers = self.modifiers;
        self.handle_key_with_modifiers(key, modifiers)
    }

    /// Applies a secondary toolbar/panel action. Returns a primary toolbar
    /// action when the action also confirms (FAB).
    pub fn handle_action(
        &mut self,
        action: OverlayAction,
        look: &LookConfig,
    ) -> Option<ToolbarAction> {
        if matches!(action, OverlayAction::Confirm) {
            return Some(ToolbarAction::Save);
        }
        match action {
            OverlayAction::Confirm => unreachable!(),
            OverlayAction::Mode(mode) => self.set_mode(mode),
            OverlayAction::Target(target) => self.set_target(target),
            OverlayAction::ColourFormat(format) => self.colour_format = format,
            OverlayAction::ToggleMarkup => self.toggle_markup(),
            OverlayAction::LeaveMarkup => self.leave_markup(),
            OverlayAction::CycleTimer => {
                self.cycle_timer();
            }
            OverlayAction::ToggleStyles => self.styles_open = !self.styles_open,
            OverlayAction::ToggleMic => self.mic = !self.mic,
            OverlayAction::ToggleSystem => self.system = !self.system,
            OverlayAction::Undo => self.undo_annotation(),
            OverlayAction::Redo => self.redo_annotation(),
            OverlayAction::Tool(tool) => self.select_tool(tool),
            OverlayAction::SelectInk(index) => self.select_ink(index),
            OverlayAction::SelectSize(index) => self.select_size(index),
            OverlayAction::Pin => {
                self.set_toast("Pinned the capture to the screen", "keep", false);
            }
            OverlayAction::ReadText => {
                self.set_toast("Reading the text…", "document_scanner", false);
            }
            OverlayAction::ClearPalette => self.clear_palette(),
            OverlayAction::CopyPalette(index) => {
                if let Some(entry) = self.palette.get(index).cloned() {
                    let copied = copy_text_to_clipboard(&entry.value);
                    self.set_toast(
                        format!("Copied {}", entry.value),
                        if copied { "content_copy" } else { "warning" },
                        !copied,
                    );
                }
            }
            OverlayAction::Settings => {
                self.set_toast("Capture settings", "settings", false);
            }
        }
        let _ = look;
        None
    }
}
