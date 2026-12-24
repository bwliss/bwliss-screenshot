// SPDX-License-Identifier: BSD-3-Clause
//! Selection geometry, overlay modes and annotation data types.

use super::*;

// ---------------------------------------------------------------------------
// Overlay state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Selection {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }

    pub fn center(self) -> Point {
        Point {
            x: self.x + self.w * 0.5,
            y: self.y + self.h * 0.5,
        }
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayPhase {
    Select,
    Drag,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    Save,
    Copy,
    Cancel,
}

impl ToolbarAction {
    pub const ALL: [Self; 3] = [Self::Save, Self::Copy, Self::Cancel];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Save => "Save",
            Self::Copy => "Copy",
            Self::Cancel => "Cancel",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Save => "save",
            Self::Copy => "content_copy",
            Self::Cancel => "close",
        }
    }
}

// ---------------------------------------------------------------------------
// Capture modes, modifiers, annotations and supporting data
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverlayMode {
    #[default]
    Screenshot,
    Record,
    Text,
    Colour,
}

impl OverlayMode {
    pub const ALL: [Self; 4] = [Self::Screenshot, Self::Record, Self::Text, Self::Colour];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Screenshot => "Screenshot",
            Self::Record => "Record",
            Self::Text => "Text",
            Self::Colour => "Colour",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Screenshot => "screenshot_region",
            Self::Record => "screen_record",
            Self::Text => "text_fields",
            Self::Colour => "colorize",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Screenshot => "Drag to select, or click a window",
            Self::Record => "Drag over what to record, or click a window",
            Self::Text => "Drag over the text, or click a window",
            Self::Colour => "Click to copy a colour  ·  Shift-click to collect a few",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverlayTarget {
    #[default]
    Region,
    Window,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayColourFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

impl OverlayColourFormat {
    pub const ALL: [Self; 3] = [Self::Hex, Self::Rgb, Self::Hsl];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
            Self::Hsl => "HSL",
        }
    }
}

/// Modifier state forwarded from the compositor keyboard/pointer handlers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayModifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    /// Space held while dragging moves the whole selection instead of growing it.
    pub space: bool,
}

impl OverlayModifiers {
    pub const NONE: Self = Self {
        shift: false,
        alt: false,
        ctrl: false,
        space: false,
    };

    pub const fn shift() -> Self {
        Self {
            shift: true,
            ..Self::NONE
        }
    }

    pub const fn alt() -> Self {
        Self {
            alt: true,
            ..Self::NONE
        }
    }

    pub const fn ctrl() -> Self {
        Self {
            ctrl: true,
            ..Self::NONE
        }
    }
}

pub fn colour_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub fn colour_rgb_string(rgb: [u8; 3]) -> String {
    format!("rgb({}, {}, {})", rgb[0], rgb[1], rgb[2])
}

pub fn colour_hsl_string(rgb: [u8; 3]) -> String {
    let r = f32::from(rgb[0]) / 255.0;
    let g = f32::from(rgb[1]) / 255.0;
    let b = f32::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let mut h = 0.0f32;
    let mut s = 0.0f32;
    if (max - min).abs() > f32::EPSILON {
        let d = max - min;
        s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        if max == r {
            h = (g - b) / d + if g < b { 6.0 } else { 0.0 };
        } else if max == g {
            h = (b - r) / d + 2.0;
        } else {
            h = (r - g) / d + 4.0;
        }
        h *= 60.0;
    }
    format!(
        "hsl({}, {}%, {}%)",
        h.round() as i32,
        (s * 100.0).round() as i32,
        (l * 100.0).round() as i32
    )
}

pub fn format_colour(rgb: [u8; 3], format: OverlayColourFormat) -> String {
    match format {
        OverlayColourFormat::Hex => colour_hex(rgb),
        OverlayColourFormat::Rgb => colour_rgb_string(rgb),
        OverlayColourFormat::Hsl => colour_hsl_string(rgb),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnnotationTool {
    Move,
    Pen,
    Highlighter,
    Arrow,
    Rect,
    Oval,
    Text,
    Step,
    Redact,
}

impl AnnotationTool {
    pub const TOOLS: [Self; 8] = [
        Self::Pen,
        Self::Highlighter,
        Self::Arrow,
        Self::Rect,
        Self::Oval,
        Self::Text,
        Self::Step,
        Self::Redact,
    ];

    pub const ALL: [Self; 9] = [
        Self::Move,
        Self::Pen,
        Self::Highlighter,
        Self::Arrow,
        Self::Rect,
        Self::Oval,
        Self::Text,
        Self::Step,
        Self::Redact,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Pen => "Pen",
            Self::Highlighter => "Highlighter",
            Self::Arrow => "Arrow",
            Self::Rect => "Box",
            Self::Oval => "Ellipse",
            Self::Text => "Text",
            Self::Step => "Steps",
            Self::Redact => "Redact",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Move => "crop_free",
            Self::Pen => "draw",
            Self::Highlighter => "ink_highlighter",
            Self::Arrow => "arrow_outward",
            Self::Rect => "rectangle",
            Self::Oval => "circle",
            Self::Text => "title",
            Self::Step => "123",
            Self::Redact => "blur_on",
        }
    }

    pub const fn shortcut(self) -> char {
        match self {
            Self::Move => 'M',
            Self::Pen => 'P',
            Self::Highlighter => 'H',
            Self::Arrow => 'A',
            Self::Rect => 'B',
            Self::Oval => 'O',
            Self::Text => 'T',
            Self::Step => 'N',
            Self::Redact => 'X',
        }
    }

    pub const fn sizes(self) -> [f32; 3] {
        match self {
            Self::Pen => [3.0, 5.0, 9.0],
            Self::Arrow | Self::Rect | Self::Oval => [3.0, 5.0, 8.0],
            Self::Highlighter => [14.0, 22.0, 32.0],
            Self::Text => [18.0, 26.0, 38.0],
            Self::Step => [26.0, 34.0, 44.0],
            Self::Redact => [8.0, 12.0, 18.0],
            Self::Move => [5.0, 8.0, 12.0],
        }
    }

    pub fn size_for(self, size_index: usize, look: &LookConfig) -> f32 {
        let sizes = self.sizes();
        let index = size_index.min(sizes.len() - 1);
        look.dp(sizes[index]).max(1.0)
    }

    pub const fn preserves_text(self) -> bool {
        matches!(self, Self::Text)
    }
}

impl Default for AnnotationTool {
    fn default() -> Self {
        Self::Arrow
    }
}

/// One mark drawn on the frozen frame. Coordinates are in overlay logical
/// pixels, exactly like `ShotMarks.qml`'s plain mark objects.
#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub tool: AnnotationTool,
    pub color: [u8; 3],
    pub size: f32,
    pub start: Point,
    pub end: Point,
    pub points: Vec<Point>,
    pub text: String,
    pub number: u32,
    /// Alt-drawn shapes are mirrored around `start` (from-centre selection).
    pub centered: bool,
}

impl Annotation {
    pub fn segment(
        tool: AnnotationTool,
        color: [u8; 3],
        size: f32,
        start: Point,
        end: Point,
    ) -> Self {
        Self {
            tool,
            color,
            size,
            start,
            end,
            points: Vec::new(),
            text: String::new(),
            number: 0,
            centered: false,
        }
    }

    pub fn stroke(tool: AnnotationTool, color: [u8; 3], size: f32, start: Point) -> Self {
        Self {
            tool,
            color,
            size,
            start,
            points: vec![start],
            end: start,
            text: String::new(),
            number: 0,
            centered: false,
        }
    }

    pub fn text_note(color: [u8; 3], size: f32, position: Point, text: impl Into<String>) -> Self {
        Self {
            tool: AnnotationTool::Text,
            color,
            size,
            start: position,
            end: position,
            points: Vec::new(),
            text: text.into(),
            number: 0,
            centered: false,
        }
    }

    pub fn step(color: [u8; 3], size: f32, position: Point, number: u32) -> Self {
        Self {
            tool: AnnotationTool::Step,
            color,
            size,
            start: position,
            end: position,
            points: Vec::new(),
            text: String::new(),
            number,
            centered: false,
        }
    }

    /// The normalized rectangle for boxed marks (rect/oval/redact), applying
    /// Alt's from-centre mirroring.
    pub fn box_rect(&self) -> Rect {
        let dx = (self.end.x - self.start.x).abs();
        let dy = (self.end.y - self.start.y).abs();
        if self.centered {
            Rect {
                x: self.start.x - dx,
                y: self.start.y - dy,
                w: dx * 2.0,
                h: dy * 2.0,
            }
        } else {
            Rect {
                x: self.start.x.min(self.end.x),
                y: self.start.y.min(self.end.y),
                w: (self.end.x - self.start.x).abs(),
                h: (self.end.y - self.start.y).abs(),
            }
        }
    }

    pub fn bounds(&self) -> Rect {
        match self.tool {
            AnnotationTool::Pen | AnnotationTool::Highlighter => {
                let mut min_x = self.start.x;
                let mut max_x = self.start.x;
                let mut min_y = self.start.y;
                let mut max_y = self.start.y;
                for point in &self.points {
                    min_x = min_x.min(point.x);
                    max_x = max_x.max(point.x);
                    min_y = min_y.min(point.y);
                    max_y = max_y.max(point.y);
                }
                let reach = self.size;
                Rect {
                    x: min_x - reach,
                    y: min_y - reach,
                    w: (max_x - min_x) + reach * 2.0,
                    h: (max_y - min_y) + reach * 2.0,
                }
            }
            AnnotationTool::Step => Rect {
                x: self.start.x - self.size * 0.5,
                y: self.start.y - self.size * 0.5,
                w: self.size,
                h: self.size,
            },
            AnnotationTool::Text => Rect {
                x: self.start.x,
                y: self.start.y,
                w: text_width(&self.text, self.size) + 4.0,
                h: self.size * LINE_HEIGHT_FACTOR + 4.0,
            },
            AnnotationTool::Redact => self.box_rect(),
            _ => {
                let reach = if self.tool == AnnotationTool::Arrow {
                    self.size * 3.0
                } else {
                    self.size
                };
                let box_rect = self.box_rect();
                Rect {
                    x: box_rect.x - reach,
                    y: box_rect.y - reach,
                    w: box_rect.w + reach * 2.0,
                    h: box_rect.h + reach * 2.0,
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextInputState {
    pub position: Point,
    pub text: String,
    pub size: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColourSample {
    pub rgb: [u8; 3],
    pub hex: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastFeedback {
    pub text: String,
    pub icon: &'static str,
    pub warn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayAction {
    Confirm,
    Mode(OverlayMode),
    Target(OverlayTarget),
    ColourFormat(OverlayColourFormat),
    ToggleMarkup,
    LeaveMarkup,
    CycleTimer,
    ToggleStyles,
    ToggleMic,
    ToggleSystem,
    Undo,
    Redo,
    Tool(AnnotationTool),
    SelectInk(usize),
    SelectSize(usize),
    Pin,
    ReadText,
    ClearPalette,
    CopyPalette(usize),
    Settings,
}

impl OverlayAction {
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Confirm => "check",
            Self::Mode(mode) => mode.icon(),
            Self::Target(OverlayTarget::Region) => "screenshot_region",
            Self::Target(OverlayTarget::Window) => "select_window",
            Self::ColourFormat(_) => "",
            Self::ToggleMarkup => "edit",
            Self::LeaveMarkup => "arrow_back",
            Self::CycleTimer => "timer",
            Self::ToggleStyles => "palette",
            Self::ToggleMic => "mic",
            Self::ToggleSystem => "volume_up",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Tool(tool) => tool.icon(),
            Self::SelectInk(_) | Self::SelectSize(_) => "",
            Self::Pin => "keep",
            Self::ReadText => "document_scanner",
            Self::ClearPalette => "delete_sweep",
            Self::CopyPalette(_) => "",
            Self::Settings => "settings",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Confirm => "Take it",
            Self::Mode(mode) => mode.label(),
            Self::Target(OverlayTarget::Region) => "Region",
            Self::Target(OverlayTarget::Window) => "Window",
            Self::ColourFormat(format) => format.label(),
            Self::ToggleMarkup => "Mark up",
            Self::LeaveMarkup => "Back",
            Self::CycleTimer => "Timer",
            Self::ToggleStyles => "Colour and size",
            Self::ToggleMic => "Microphone",
            Self::ToggleSystem => "System audio",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Tool(tool) => tool.label(),
            Self::SelectInk(_) => "Ink",
            Self::SelectSize(_) => "Size",
            Self::Pin => "Pin it",
            Self::ReadText => "Copy text",
            Self::ClearPalette => "Clear palette",
            Self::CopyPalette(_) => "Colour",
            Self::Settings => "Capture settings",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayExtraButton {
    pub action: OverlayAction,
    pub rect: Rect,
    pub icon: &'static str,
    pub label: &'static str,
    pub show_label: bool,
    pub active: bool,
    pub danger: bool,
    pub badge: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKey {
    Escape,
    Enter,
    Tab,
    Backspace,
    Delete,
    Space,
    Left,
    Right,
    Up,
    Down,
    Char(char),
}
