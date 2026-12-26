use super::*;

// ---------------------------------------------------------------------------
// Layout and draw list
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotTextFamily {
    Sans,
    Mono,
    Icons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotTextAnchor {
    Start,
    Center,
    End,
}

/// Renderer-agnostic overlay commands; the Wayland layer translates these to
/// `render::Scene` primitives.
#[derive(Clone, Debug, PartialEq)]
pub enum ShotDrawItem {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        /// `[top_left, top_right, bottom_right, bottom_left]`.
        radii: [f32; 4],
        fill: Rgba,
        border: Option<(f32, Rgba)>,
    },
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        source: String,
        alpha: f32,
        radius: f32,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        weight: u16,
        color: Rgba,
        family: ShotTextFamily,
        anchor: ShotTextAnchor,
    },
    Icon {
        name: String,
        x: f32,
        y: f32,
        size: f32,
        color: Rgba,
        alpha: f32,
        /// Material Symbols FILL axis value in `0..=1`.
        fill: f32,
    },
    /// Arbitrary stroked paths (pen/highlighter strokes, arrows and ellipse
    /// outlines) for the preview renderer.
    Polyline {
        paths: Vec<Vec<Point>>,
        width: f32,
        color: Rgba,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarButton {
    pub action: ToolbarAction,
    pub rect: Rect,
    pub icon: &'static str,
    pub label: &'static str,
    pub show_label: bool,
}

/// Geometry and text of the precision magnifier beside (or centred on) the
/// pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct LoupeLayout {
    pub lens: Rect,
    pub canvas: Rect,
    pub readout: Rect,
    pub cells: u32,
    pub zoom: f32,
    pub half: u32,
    pub label: String,
    pub sample: Option<[u8; 3]>,
    pub centred: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayHit {
    Primary(ToolbarAction),
    Action(OverlayAction),
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayLayout {
    pub toolbar: Rect,
    pub toolbar_radius: f32,
    pub size_chip: Rect,
    pub size_text: String,
    pub divider: Rect,
    /// Every group divider inside the single toolbar pill, left to right.
    pub dividers: Vec<Rect>,
    pub buttons: Vec<ToolbarButton>,
    pub text_size: f32,
    pub chip_text_size: f32,
    pub icon_size: f32,
    pub button_radius: f32,
    pub mode_bar: Rect,
    pub mode_buttons: Vec<OverlayExtraButton>,
    pub editor_bar: Rect,
    pub editor_buttons: Vec<OverlayExtraButton>,
    pub style_panel: Rect,
    pub style_buttons: Vec<OverlayExtraButton>,
    pub palette_bar: Rect,
    pub palette_buttons: Vec<OverlayExtraButton>,
    pub fab: Rect,
    pub fab_button: Option<OverlayExtraButton>,
    pub hint_chip: Rect,
    pub hint_text: String,
    pub hint_icon: &'static str,
    pub hint_warn: bool,
    pub hint_is_toast: bool,
    pub hint_success: bool,
    pub hint_slide: f32,
    pub countdown_badge: Option<Rect>,
    pub countdown_text: Option<String>,
    pub countdown_caption: Rect,
    pub loupe: Option<LoupeLayout>,
    pub text_editor: Option<Rect>,
    pub frame_chip: Option<Rect>,
    pub frame_caption_chip: Option<Rect>,
    pub frame_caption: String,
}

impl OverlayLayout {
    /// Topmost primary toolbar button under `(x, y)`, if any.
    pub fn hit(&self, x: f32, y: f32) -> Option<ToolbarAction> {
        self.buttons
            .iter()
            .rev()
            .find(|button| button.rect.contains(x, y))
            .map(|button| button.action)
    }

    /// Topmost secondary control (mode/tool/colour/style/palette/FAB) under
    /// `(x, y)`, if any.
    pub fn hit_action(&self, x: f32, y: f32) -> Option<OverlayAction> {
        let lists = [
            &self.style_buttons,
            &self.palette_buttons,
            &self.editor_buttons,
            &self.mode_buttons,
        ];
        for list in lists {
            if let Some(button) = list.iter().rev().find(|button| button.rect.contains(x, y)) {
                return Some(button.action);
            }
        }
        self.fab_button
            .as_ref()
            .filter(|button| button.rect.contains(x, y))
            .map(|button| button.action)
    }

    pub fn hit_full(&self, x: f32, y: f32) -> Option<OverlayHit> {
        self.hit(x, y)
            .map(OverlayHit::Primary)
            .or_else(|| self.hit_action(x, y).map(OverlayHit::Action))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayScene {
    pub clear: Rgba,
    pub items: Vec<ShotDrawItem>,
    pub layout: OverlayLayout,
}

impl OverlayScene {
    pub fn hit(&self, x: f32, y: f32) -> Option<ToolbarAction> {
        self.layout.hit(x, y)
    }

    pub fn hit_action(&self, x: f32, y: f32) -> Option<OverlayAction> {
        self.layout.hit_action(x, y)
    }

    pub fn hit_full(&self, x: f32, y: f32) -> Option<OverlayHit> {
        self.layout.hit_full(x, y)
    }
}

pub fn format_dimensions(width: u32, height: u32) -> String {
    format!("{width} × {height}")
}

pub fn loupe_layout(
    state: &OverlayState,
    look: &LookConfig,
    live_sample: Option<[u8; 3]>,
) -> Option<LoupeLayout> {
    let active = state.pointer_in
        && !state.is_marking()
        && ((state.mode == OverlayMode::Colour && state.phase == OverlayPhase::Select)
            || (state.phase == OverlayPhase::Drag && state.loupe_enabled));
    if !active {
        return None;
    }
    let vw = state.viewport_width;
    let vh = state.viewport_height;
    let cells = 15u32;
    let half = cells / 2;
    let zoom = look.dp(11.0).max(6.0);
    let box_size = cells as f32 * zoom;
    let sample = if state.mode == OverlayMode::Colour {
        live_sample.or(state.sample_rgb)
    } else {
        None
    };
    let label = if state.mode == OverlayMode::Colour {
        sample
            .map(|rgb| format_colour(rgb, state.colour_format))
            .unwrap_or_default()
    } else {
        let px = (state.pointer.x.max(0.0) * state.ratio())
            .round()
            .min(state.image_width.saturating_sub(1) as f32) as u32;
        let py = (state.pointer.y.max(0.0) * state.image_height as f32
            / state.viewport_height.max(1.0))
        .round()
        .min(state.image_height.saturating_sub(1) as f32) as u32;
        format!("{px}, {py}")
    };
    let text_size = look.fs(13.0).max(9.0);
    let readout_h = look.dp(32.0).max(20.0);
    let swatch_w = if sample.is_some() && state.mode == OverlayMode::Colour {
        look.dp(20.0).max(12.0) + look.dp(8.0)
    } else {
        0.0
    };
    let readout_w = if label.is_empty() {
        0.0
    } else {
        (text_width(&label, text_size) + swatch_w + look.dp(22.0)).max(look.dp(40.0))
    };
    let total_h = box_size
        + if readout_w > 0.0 {
            look.dp(8.0) + readout_h
        } else {
            0.0
        };
    let centred = state.mode == OverlayMode::Colour && state.phase == OverlayPhase::Select;
    let gap = look.dp(28.0);
    let (raw_x, raw_y) = if centred {
        (
            state.pointer.x - box_size * 0.5,
            state.pointer.y - box_size * 0.5,
        )
    } else {
        let x = if state.pointer.x + gap + box_size > vw {
            state.pointer.x - gap - box_size
        } else {
            state.pointer.x + gap
        };
        let y = if state.pointer.y + gap + total_h > vh {
            state.pointer.y - gap - total_h
        } else {
            state.pointer.y + gap
        };
        (x, y)
    };
    let x = raw_x.clamp(0.0, (vw - box_size).max(0.0)).round();
    let y = raw_y.clamp(0.0, (vh - total_h).max(0.0)).round();
    let lens = Rect {
        x,
        y,
        w: box_size.round(),
        h: box_size.round(),
    };
    let readout = Rect {
        x: (lens.x + (lens.w - readout_w) * 0.5).round(),
        y: (lens.y + lens.h + look.dp(8.0)).round(),
        w: readout_w.round(),
        h: if readout_w > 0.0 {
            readout_h.round()
        } else {
            0.0
        },
    };
    // The square grid fits inside the rounded rim even at its four corners.
    let radius = look.rad(28.0).max(8.0).min(lens.w * 0.5);
    let inset =
        (radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + look.dp(2.0)).min(lens.w * 0.25);
    let canvas = Rect {
        x: lens.x + inset,
        y: lens.y + inset,
        w: lens.w - 2.0 * inset,
        h: lens.h - 2.0 * inset,
    };
    Some(LoupeLayout {
        lens,
        canvas,
        readout,
        cells,
        zoom: canvas.w / cells as f32,
        half,
        label,
        sample,
        centred,
    })
}

pub struct ExtraSpec {
    pub(super) action: OverlayAction,
    pub(super) icon: &'static str,
    pub(super) label: &'static str,
    pub(super) active: bool,
    pub(super) danger: bool,
    pub(super) badge: Option<String>,
    pub(super) wide: bool,
    pub(super) text_only: bool,
}

pub fn layout_extra_row(
    specs: Vec<ExtraSpec>,
    look: &LookConfig,
    available: f32,
) -> (f32, Vec<(Rect, OverlayExtraButton)>) {
    let item_h = look.dp(40.0).max(24.0);
    let pad = look.dp(8.0).max(4.0);
    let gap = look.dp(6.0).max(3.0);
    let icon = look.dp(24.0).max(16.0);
    let text_size = look.fs(13.0).max(9.0);
    let mut widths: Vec<f32> = specs
        .iter()
        .map(|spec| {
            if spec.text_only {
                (text_width(spec.label, text_size) + look.dp(20.0)).max(look.dp(44.0))
            } else if spec.wide {
                look.dp(16.0)
                    + icon
                    + look.dp(8.0)
                    + text_width(spec.label, text_size)
                    + look.dp(20.0)
            } else {
                item_h
            }
        })
        .collect();
    let count = specs.len();
    let total_with = |widths: &[f32]| -> f32 {
        pad * 2.0 + widths.iter().sum::<f32>() + gap * (count.saturating_sub(1) as f32)
    };
    if count > 0 && total_with(&widths) > available {
        // Drop mode labels first, then shrink icon buttons uniformly.
        widths = specs
            .iter()
            .map(|spec| {
                if spec.text_only {
                    (text_width(spec.label, text_size) + look.dp(16.0)).max(look.dp(38.0))
                } else {
                    item_h
                }
            })
            .collect();
    }
    if count > 0 && total_with(&widths) > available {
        let text_total: f32 = specs
            .iter()
            .zip(widths.iter())
            .filter(|(spec, _)| spec.text_only)
            .map(|(_, width)| *width)
            .sum();
        let icon_count = specs.iter().filter(|spec| !spec.text_only).count();
        let gaps = gap * (count.saturating_sub(1) as f32);
        let remaining = (available - pad * 2.0 - gaps - text_total).max(icon_count as f32 * 18.0);
        let each = if icon_count > 0 {
            (remaining / icon_count as f32).clamp(18.0, item_h)
        } else {
            item_h
        };
        for (spec, width) in specs.iter().zip(widths.iter_mut()) {
            if !spec.text_only {
                *width = each.max(18.0);
            }
        }
    }
    let width = total_with(&widths).min(available.max(1.0));
    let mut cursor = 0.0;
    let mut out = Vec::with_capacity(count);
    for (spec, width) in specs.into_iter().zip(widths) {
        let rect = Rect {
            x: cursor,
            y: 0.0,
            w: width,
            h: item_h,
        };
        cursor += width + gap;
        out.push((
            rect,
            OverlayExtraButton {
                action: spec.action,
                rect,
                icon: spec.icon,
                label: spec.label,
                show_label: spec.wide,
                active: spec.active,
                danger: spec.danger,
                badge: spec.badge,
            },
        ));
    }
    (width, out)
}

pub fn place_extra_row(
    row: &mut (f32, Vec<(Rect, OverlayExtraButton)>),
    center_x: f32,
    y: f32,
    item_h: f32,
) -> Rect {
    let width = row.0;
    let x = (center_x - width * 0.5).max(0.0);
    let rect = Rect {
        x: x.round(),
        y: y.round(),
        w: width.round(),
        h: (item_h + 16.0).round(),
    };
    for (button_rect, button) in &mut row.1 {
        button_rect.x = (rect.x + 8.0 + button_rect.x).round();
        button_rect.y = (rect.y + 8.0).round();
        button.rect = *button_rect;
    }
    rect
}
