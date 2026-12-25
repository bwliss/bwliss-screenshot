use super::*;

/// One cell of the single toolbar pill, in Lucid's left-to-right order:
/// pick controls (or the editor's tools while marking up), then Bwliss's
/// confirm group (size chip + Save/Copy/Cancel). Lucid swaps the pick and
/// mark rows inside one pill and hangs the FAB off its right end; Bwliss
/// keeps its labelled confirm group in the same pill instead of drawing a
/// second overlapping pill over (or under) the first.
enum Cell {
    Chip,
    Divider,
    Extra(ExtraSpec),
    Primary(ToolbarAction),
}

pub fn compute_layout_inner(
    state: &OverlayState,
    look: &LookConfig,
    live_sample: Option<[u8; 3]>,
) -> OverlayLayout {
    let vw = state.viewport_width;
    let vh = state.viewport_height;
    // Lucid ShotToolbar: a 64dp pill holding 48dp buttons, FAB at its end.
    let bar_h = look.dp(64.0).max(40.0);
    let item_h = look.dp(48.0).min(bar_h - look.dp(8.0)).max(28.0);
    let chip_h = look.dp(40.0).min(item_h).max(24.0);
    let text_size = look.fs(13.5).max(10.0);
    let chip_text_size = look.fs(13.0).max(10.0);
    let extra_text_size = look.fs(13.0).max(9.0);
    let icon_size = look.dp(24.0).max(16.0);
    let gap = look.dp(6.0).max(3.0);
    let pad_x = look.dp(12.0).max(6.0);
    let divider_w = look.dp(1.0).max(1.0);
    let divider_h = look.dp(24.0).max(8.0);
    let chip_pad = look.dp(16.0);
    let fab_size = look.dp(56.0).max(40.0);
    let fab_gap = look.dp(8.0);

    let pixels = state.capture_pixels();
    let size_text = format_dimensions(pixels.w, pixels.h);
    let chip_w_natural =
        (text_width(&size_text, chip_text_size) + chip_pad * 2.0).max(look.dp(88.0));

    let editing = state.is_marking();

    // --- Pill cells -------------------------------------------------------
    let extra = |action, icon, label, active, danger, badge, wide, text_only| ExtraSpec {
        action,
        icon,
        label,
        active,
        danger,
        badge,
        wide,
        text_only,
    };
    let mut cells: Vec<Cell> = Vec::new();
    if editing {
        cells.push(Cell::Extra(extra(
            OverlayAction::LeaveMarkup,
            "arrow_back",
            "Back",
            false,
            false,
            None,
            false,
            false,
        )));
        cells.push(Cell::Divider);
        for tool in AnnotationTool::ALL {
            cells.push(Cell::Extra(extra(
                OverlayAction::Tool(tool),
                tool.icon(),
                tool.label(),
                state.tool == tool,
                false,
                None,
                false,
                false,
            )));
        }
        cells.push(Cell::Divider);
        cells.push(Cell::Extra(extra(
            OverlayAction::ToggleStyles,
            "palette",
            "Colour and size",
            state.styles_open,
            false,
            None,
            false,
            false,
        )));
        cells.push(Cell::Extra(extra(
            OverlayAction::Undo,
            "undo",
            "Undo",
            false,
            false,
            None,
            false,
            false,
        )));
        cells.push(Cell::Extra(extra(
            OverlayAction::Redo,
            "redo",
            "Redo",
            false,
            false,
            None,
            false,
            false,
        )));
        cells.push(Cell::Divider);
        cells.push(Cell::Extra(extra(
            OverlayAction::Pin,
            "keep",
            "Pin it",
            false,
            false,
            None,
            false,
            false,
        )));
        cells.push(Cell::Extra(extra(
            OverlayAction::ReadText,
            "document_scanner",
            "Copy text",
            false,
            false,
            None,
            false,
            false,
        )));
    } else {
        for mode in OverlayMode::ALL
            .into_iter()
            .filter(|m| *m != OverlayMode::Record)
        {
            let active = state.mode == mode;
            let is_recording = mode == OverlayMode::Record && state.recording_active;
            cells.push(Cell::Extra(extra(
                OverlayAction::Mode(mode),
                if is_recording {
                    "stop_circle"
                } else {
                    mode.icon()
                },
                if is_recording {
                    "Recording"
                } else {
                    mode.label()
                },
                active,
                mode == OverlayMode::Record,
                None,
                active,
                false,
            )));
        }
        cells.push(Cell::Divider);
        if state.mode == OverlayMode::Colour {
            for format in OverlayColourFormat::ALL {
                cells.push(Cell::Extra(extra(
                    OverlayAction::ColourFormat(format),
                    "",
                    format.label(),
                    state.colour_format == format,
                    false,
                    None,
                    false,
                    true,
                )));
            }
        } else {
            for target in [OverlayTarget::Region, OverlayTarget::Window] {
                cells.push(Cell::Extra(extra(
                    OverlayAction::Target(target),
                    OverlayAction::Target(target).icon(),
                    target_label(target),
                    state.target == target,
                    false,
                    None,
                    state.target == target,
                    false,
                )));
            }
            cells.push(Cell::Divider);
            let timer_value = if state.mode == OverlayMode::Record {
                state.record_countdown
            } else {
                state.countdown_remaining.unwrap_or(state.timer_secs)
            };
            cells.push(Cell::Extra(extra(
                OverlayAction::CycleTimer,
                "timer",
                "Timer",
                timer_value > 0,
                false,
                (timer_value > 0).then(|| timer_value.to_string()),
                false,
                false,
            )));
            if state.mode == OverlayMode::Screenshot {
                cells.push(Cell::Extra(extra(
                    OverlayAction::ToggleMarkup,
                    "edit",
                    "Mark up",
                    state.markup,
                    false,
                    None,
                    state.markup,
                    false,
                )));
            }
            if state.mode == OverlayMode::Record {
                cells.push(Cell::Extra(extra(
                    OverlayAction::ToggleMic,
                    if state.mic { "mic" } else { "mic_off" },
                    "Microphone",
                    state.mic,
                    false,
                    None,
                    false,
                    false,
                )));
                cells.push(Cell::Extra(extra(
                    OverlayAction::ToggleSystem,
                    if state.system {
                        "volume_up"
                    } else {
                        "volume_off"
                    },
                    "System audio",
                    state.system,
                    false,
                    None,
                    false,
                    false,
                )));
            }
        }
        cells.push(Cell::Divider);
        cells.push(Cell::Extra(extra(
            OverlayAction::Settings,
            "settings",
            "Capture settings",
            false,
            false,
            None,
            false,
            false,
        )));
    }
    cells.push(Cell::Divider);
    let has_chip = !editing;
    if has_chip {
        cells.push(Cell::Chip);
    }
    for action in ToolbarAction::ALL {
        cells.push(Cell::Primary(action));
    }

    // --- Fit the row into the pill (+ FAB), shrinking like Lucid's row:
    // labels first, then the chip, then icon buttons uniformly. ----------
    let avail_total = (vw - look.dp(16.0)).max(1.0);
    let cell_width = |cell: &Cell, labels: bool, chip_w: f32, icon_w: f32| -> f32 {
        match cell {
            Cell::Chip => chip_w,
            Cell::Divider => divider_w,
            Cell::Primary(action) => {
                if labels {
                    look.dp(16.0)
                        + icon_size
                        + look.dp(8.0)
                        + text_width(action.label(), text_size)
                        + look.dp(20.0)
                } else {
                    icon_w
                }
            }
            Cell::Extra(spec) => {
                if spec.text_only {
                    (text_width(spec.label, extra_text_size) + look.dp(20.0)).max(look.dp(44.0))
                } else if spec.wide && labels {
                    look.dp(16.0)
                        + icon_size
                        + look.dp(8.0)
                        + text_width(spec.label, extra_text_size)
                        + look.dp(20.0)
                } else {
                    icon_w
                }
            }
        }
    };
    let widths_for = |labels: bool, chip_w: f32, icon_w: f32| -> Vec<f32> {
        cells
            .iter()
            .map(|cell| cell_width(cell, labels, chip_w, icon_w))
            .collect()
    };
    let row_total = |widths: &[f32]| -> f32 {
        pad_x * 2.0 + widths.iter().sum::<f32>() + gap * (widths.len().saturating_sub(1) as f32)
    };
    let has_chip_cell = has_chip;

    let mut chosen: Option<(Vec<f32>, bool, bool)> = None;
    let mut fallback: Option<Vec<f32>> = None;
    'fit: for fab_reserved in [true, false] {
        let avail = avail_total
            - if fab_reserved {
                fab_size + fab_gap
            } else {
                0.0
            };
        for labels in [true, false] {
            let widths = widths_for(labels, chip_w_natural, item_h);
            fallback = Some(widths.clone());
            if row_total(&widths) <= avail {
                chosen = Some((widths, labels, fab_reserved));
                break 'fit;
            }
        }
        if has_chip_cell {
            // Shrink the chip into whatever the labels-off row leaves.
            let bare = widths_for(false, 0.0, item_h);
            let room = avail - row_total(&bare);
            let chip_w = room.clamp(look.dp(56.0), chip_w_natural);
            let widths = widths_for(false, chip_w, item_h);
            fallback = Some(widths.clone());
            if row_total(&widths) <= avail {
                chosen = Some((widths, false, fab_reserved));
                break 'fit;
            }
        }
        // Shrink icon cells uniformly, then as a last resort drop the chip.
        let icon_cells = cells
            .iter()
            .filter(|cell| match cell {
                Cell::Primary(_) => true,
                Cell::Extra(spec) => !spec.text_only,
                _ => false,
            })
            .count();
        for (chip_w, min_icon) in [
            (chip_w_natural, look.dp(28.0)),
            (
                if has_chip_cell { look.dp(56.0) } else { 0.0 },
                look.dp(28.0),
            ),
            (0.0, look.dp(18.0)),
            (0.0, look.dp(12.0)),
        ] {
            if icon_cells == 0 {
                break;
            }
            let mut widths = widths_for(false, chip_w, 0.0);
            let fixed = row_total(&widths);
            let each = ((avail - fixed) / icon_cells as f32).clamp(min_icon, item_h);
            for (cell, width) in cells.iter().zip(widths.iter_mut()) {
                let shrinkable = match cell {
                    Cell::Primary(_) => true,
                    Cell::Extra(spec) => !spec.text_only,
                    _ => false,
                };
                if shrinkable {
                    *width = each;
                }
            }
            fallback = Some(widths.clone());
            if row_total(&widths) <= avail {
                chosen = Some((widths, false, fab_reserved));
                break 'fit;
            }
        }
    }
    let (widths, show_label, fab_reserved) = match chosen {
        Some((widths, labels, fab)) => (widths, labels, fab),
        None => (
            fallback.unwrap_or_else(|| widths_for(false, chip_w_natural, item_h)),
            false,
            false,
        ),
    };
    let pill_w = row_total(&widths);
    let unit_w = pill_w
        + if fab_reserved {
            fab_gap + fab_size
        } else {
            0.0
        };
    let toolbar_x =
        ((vw - unit_w) * 0.5).clamp(look.dp(8.0), (vw - unit_w - look.dp(8.0)).max(look.dp(8.0)));

    // Lucid ShotStage placement: the pill rests 40dp above the dock/bar
    // band, or at 24dp when a low selection would cover it and the top of
    // the selection is clear of it.
    let dock_band = if look.dock.enabled {
        look.dp(look.dock.icon_size) + look.dp(20.0) + look.dock_bottom_margin_px()
    } else if look.bar.enabled && look.bar.position == "bottom" {
        look.bar_top_margin_px() + look.dp(look.bar.height)
    } else {
        0.0
    };
    let low_y = vh - dock_band - look.dp(40.0) - bar_h;
    let high_y = look.dp(24.0);
    let has_sel = state.phase != OverlayPhase::Select && state.has_selection();
    let reaches_low = state.selection_bottom() > low_y - look.dp(16.0);
    let clear_high = state.selection.y > high_y + bar_h + look.dp(16.0);
    let high = has_sel && reaches_low && clear_high;
    let flip_t = state
        .toolbar_high_t
        .unwrap_or(if high { 1.0 } else { 0.0 })
        .clamp(0.0, 1.0);
    let toolbar_y = (low_y + (high_y - low_y) * flip_t).clamp(0.0, (vh - bar_h).max(0.0));

    let toolbar = Rect {
        x: toolbar_x.round(),
        y: toolbar_y.round(),
        w: pill_w.round(),
        h: bar_h.round(),
    };
    let toolbar_radius = toolbar.h * 0.5;
    let item_y = toolbar.y + (toolbar.h - item_h).round() * 0.5;

    let mut size_chip = Rect::default();
    let mut dividers: Vec<Rect> = Vec::new();
    let mut buttons: Vec<ToolbarButton> = Vec::new();
    let mut mode_buttons: Vec<OverlayExtraButton> = Vec::new();
    let mut editor_buttons: Vec<OverlayExtraButton> = Vec::new();
    let mut cursor = toolbar.x + pad_x;
    for (cell, width) in cells.into_iter().zip(widths.iter()) {
        let w = width.round();
        match cell {
            Cell::Chip => {
                if w > 0.5 {
                    size_chip = Rect {
                        x: cursor.round(),
                        y: toolbar.y + (toolbar.h - chip_h).round() * 0.5,
                        w,
                        h: chip_h.round(),
                    };
                } else {
                    continue;
                }
            }
            Cell::Divider => {
                dividers.push(Rect {
                    x: cursor.round(),
                    y: toolbar.y + (toolbar.h - divider_h).round() * 0.5,
                    w: divider_w.round(),
                    h: divider_h.round(),
                });
            }
            Cell::Extra(spec) => {
                let rect = Rect {
                    x: cursor.round(),
                    y: item_y.round(),
                    w,
                    h: item_h.round(),
                };
                let button = OverlayExtraButton {
                    action: spec.action,
                    rect,
                    icon: spec.icon,
                    label: spec.label,
                    show_label: spec.wide && show_label,
                    active: spec.active,
                    danger: spec.danger,
                    badge: spec.badge,
                };
                if editing {
                    editor_buttons.push(button);
                } else {
                    mode_buttons.push(button);
                }
            }
            Cell::Primary(action) => {
                buttons.push(ToolbarButton {
                    action,
                    rect: Rect {
                        x: cursor.round(),
                        y: item_y.round(),
                        w,
                        h: item_h.round(),
                    },
                    icon: action.icon(),
                    label: action.label(),
                    show_label,
                });
            }
        }
        cursor += w + gap;
    }
    let divider = dividers.first().copied().unwrap_or_default();
    let button_radius = look.rad(16.0).max(8.0);
    // The one pill is the mode bar while picking and the editor bar while
    // marking up (Lucid swaps the rows in place inside the same pill).
    let mode_bar = if editing { Rect::default() } else { toolbar };
    let editor_bar = if editing { toolbar } else { Rect::default() };

    // --- Annotation ink/size style sheet ----------------------------------
    let mut style_panel = Rect::default();
    let mut style_buttons = Vec::new();
    if editing && state.styles_open {
        let mut specs = Vec::new();
        for index in 0..state.ink_palette().len() {
            specs.push(ExtraSpec {
                action: OverlayAction::SelectInk(index),
                icon: "",
                label: "Ink",
                active: state.ink_index == index,
                danger: false,
                badge: None,
                wide: false,
                text_only: false,
            });
        }
        for index in 0..3 {
            specs.push(ExtraSpec {
                action: OverlayAction::SelectSize(index),
                icon: "",
                label: "Size",
                active: state.size_index == index,
                danger: false,
                badge: None,
                wide: false,
                text_only: false,
            });
        }
        let mut row = layout_extra_row(specs, look, avail_total);
        let panel_h = look.dp(56.0).max(item_h + 16.0);
        let above = editor_bar.y - look.dp(12.0) - panel_h;
        let panel_y = if above >= 0.0 {
            above
        } else {
            (editor_bar.y + editor_bar.h + look.dp(12.0))
                .min((vh - panel_h).max(0.0))
                .max(0.0)
        };
        let mut placed = place_extra_row(&mut row, editor_bar.center().x, panel_y, item_h);
        placed.h = panel_h.round();
        style_panel = placed;
        style_buttons = row.1.into_iter().map(|(_, button)| button).collect();
    }

    // --- Colour picker palette --------------------------------------------
    let mut palette_bar = Rect::default();
    let mut palette_buttons = Vec::new();
    if state.mode == OverlayMode::Colour && !state.palette.is_empty() {
        let mut specs = Vec::new();
        for index in 0..state.palette.len().min(10) {
            specs.push(ExtraSpec {
                action: OverlayAction::CopyPalette(index),
                icon: "",
                label: "Colour",
                active: false,
                danger: false,
                badge: None,
                wide: false,
                text_only: false,
            });
        }
        specs.push(ExtraSpec {
            action: OverlayAction::ClearPalette,
            icon: "delete_sweep",
            label: "Clear palette",
            active: false,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        });
        let mut row = layout_extra_row(specs, look, avail_total);
        let panel_h = look.dp(56.0).max(item_h + 16.0);
        let above = mode_bar.y - look.dp(12.0) - panel_h;
        let panel_y = if above >= 0.0 {
            above
        } else {
            (mode_bar.y + mode_bar.h + look.dp(12.0))
                .min((vh - panel_h).max(0.0))
                .max(0.0)
        };
        let mut placed = place_extra_row(&mut row, mode_bar.center().x, panel_y, item_h);
        placed.h = panel_h.round();
        palette_bar = placed;
        palette_buttons = row.1.into_iter().map(|(_, button)| button).collect();
    }

    // --- Shutter FAB beside the pill --------------------------------------
    let fab = if fab_reserved {
        Rect {
            x: (toolbar.x + toolbar.w + fab_gap).round(),
            y: (toolbar.y + (toolbar.h - fab_size) * 0.5).round(),
            w: fab_size.round(),
            h: fab_size.round(),
        }
    } else {
        Rect::default()
    };
    let fab_button = (fab.w > 0.0).then(|| OverlayExtraButton {
        action: OverlayAction::Confirm,
        rect: fab,
        icon: if editing {
            "check"
        } else if state.mode == OverlayMode::Colour {
            "content_copy"
        } else if state.mode == OverlayMode::Text {
            "document_scanner"
        } else if state.mode == OverlayMode::Record {
            "fiber_manual_record"
        } else {
            "photo_camera"
        },
        label: "Take it",
        show_label: false,
        active: true,
        danger: state.mode == OverlayMode::Record,
        badge: None,
    });

    // --- Hint / toast chip ------------------------------------------------
    // Lucid shows no hint while marking up and puts the chip on the
    // opposite edge from the toolbar; a toast (or the text-entry hint)
    // still shows, clear of the selection.
    let hint_is_toast = state.toast.is_some();
    let hint_warn = state.toast.as_ref().is_some_and(|toast| toast.warn);
    let hint_success = state
        .toast
        .as_ref()
        .is_some_and(|toast| !toast.warn && toast.text.starts_with("Copied:"));
    let hint_slide = state.toast_anim.clamp(0.0, 1.0);
    let hint_icon = if let Some(toast) = &state.toast {
        toast.icon
    } else {
        "info"
    };
    let hint_text = if state.toast.is_some() {
        state.mode_hint()
    } else if editing && state.text_input.is_none() {
        String::new()
    } else if state.hint_fresh || state.countdown_remaining.is_some() || state.text_input.is_some()
    {
        if state.countdown_remaining.is_some() {
            String::new()
        } else {
            state.mode_hint()
        }
    } else {
        String::new()
    };
    let hint_h = if hint_is_toast {
        look.dp(48.0).max(36.0)
    } else {
        look.dp(32.0).max(24.0)
    };
    let hint_text_size = if hint_is_toast {
        look.fs(16.0).max(12.0)
    } else {
        look.fs(13.0).max(9.0)
    };
    let hint_icon_size = if hint_is_toast {
        look.dp(24.0).max(17.0)
    } else {
        look.dp(18.0).max(12.0)
    };
    // Symmetric padding: 16dp | icon | 10dp | text | 16dp for toasts.
    let hint_pad = if hint_is_toast {
        look.dp(16.0)
    } else {
        look.dp(12.0)
    };
    let hint_w = if hint_text.is_empty() {
        0.0
    } else {
        (hint_pad
            + hint_icon_size
            + if hint_is_toast { look.dp(10.0) } else { look.dp(8.0) }
            + text_width(&hint_text, hint_text_size)
            + hint_pad)
        .min(vw - look.dp(16.0))
    };
    let (hint_x, mut hint_y) = if hint_is_toast && hint_w > 0.0 {
        let px = (state.pointer.x + look.dp(18.0)).clamp(look.dp(8.0), (vw - hint_w - look.dp(8.0)).max(look.dp(8.0)));
        let py = if state.pointer.y + look.dp(24.0) + hint_h <= vh - look.dp(8.0) {
            state.pointer.y + look.dp(24.0)
        } else {
            (state.pointer.y - hint_h - look.dp(14.0)).max(look.dp(8.0))
        };
        (px, py)
    } else {
        let hx = ((vw - hint_w) * 0.5).max(look.dp(8.0));
        let hy = (if high {
            vh - dock_band - look.dp(40.0) - hint_h
        } else {
            look.dp(28.0)
        })
        .clamp(0.0, (vh - hint_h).max(0.0));
        (hx, hy)
    };
    if has_sel && hint_w > 0.0 && !hint_is_toast {
        let sel = state.selection;
        let overlaps = |y: f32| {
            hint_x < sel.x + sel.w + look.dp(8.0)
                && hint_x + hint_w > sel.x - look.dp(8.0)
                && y < sel.y + sel.h + look.dp(8.0)
                && y + hint_h > sel.y - look.dp(8.0)
        };
        if overlaps(hint_y) {
            let below = sel.y + sel.h + look.dp(12.0);
            if below + hint_h <= vh - look.dp(8.0) {
                hint_y = below;
            } else {
                let above = (sel.y - hint_h - look.dp(12.0)).max(0.0);
                if !overlaps(above) {
                    hint_y = above;
                }
            }
        }
    }
    let hint_chip = if hint_w > 0.0 {
        Rect {
            x: hint_x.round(),
            y: hint_y.round(),
            w: hint_w.round(),
            h: hint_h.round(),
        }
    } else {
        Rect::default()
    };

    // --- Countdown badge --------------------------------------------------
    let (countdown_badge, countdown_text, countdown_caption) =
        if let Some(remaining) = state.countdown_remaining.filter(|value| *value > 0) {
            let badge_size = look.dp(176.0).min(vw.max(96.0)).min(vh.max(96.0)).max(96.0);
            let (center_x, center_y) = if state.has_selection() {
                (
                    state.selection.x + state.selection.w * 0.5,
                    state.selection.y + state.selection.h * 0.5,
                )
            } else {
                (vw * 0.5, vh * 0.5)
            };
            let bx = (center_x - badge_size * 0.5)
                .clamp(0.0, (vw - badge_size).max(0.0))
                .round();
            let by = (center_y - badge_size * 0.5 - look.dp(16.0))
                .clamp(0.0, (vh - badge_size).max(0.0))
                .round();
            let caption_text = "Click to cancel";
            let caption_size = look.fs(13.0).max(9.0);
            let caption_w = text_width(caption_text, caption_size) + look.dp(28.0);
            let caption_h = look.dp(34.0).max(22.0);
            let caption = Rect {
                x: (center_x - caption_w * 0.5)
                    .clamp(0.0, (vw - caption_w).max(0.0))
                    .round(),
                y: (by + badge_size + look.dp(14.0))
                    .clamp(0.0, (vh - caption_h).max(0.0))
                    .round(),
                w: caption_w.round(),
                h: caption_h.round(),
            };
            (
                Some(Rect {
                    x: bx,
                    y: by,
                    w: badge_size.round(),
                    h: badge_size.round(),
                }),
                Some(remaining.to_string()),
                caption,
            )
        } else {
            (None, None, Rect::default())
        };

    // --- Loupe, text editor and selection frame chips ---------------------
    let loupe = loupe_layout(state, look, live_sample);
    let text_editor = state.text_input.as_ref().map(|input| {
        let editor_text_size = look.fs(13.0).max(10.0);
        let width = (text_width(&input.text, input.size) + look.dp(14.0) + editor_text_size * 0.7)
            .max(look.dp(40.0))
            .min(vw - look.dp(16.0));
        let height = (input.size * LINE_HEIGHT_FACTOR + look.dp(12.0))
            .max(look.dp(28.0))
            .min(vh - look.dp(16.0));
        Rect {
            x: input.position.x.clamp(0.0, (vw - width).max(0.0)).round(),
            y: input.position.y.clamp(0.0, (vh - height).max(0.0)).round(),
            w: width.round(),
            h: height.round(),
        }
    });

    let frame_chip = if state.phase != OverlayPhase::Select && state.has_selection() {
        let frame_text_size = look.fs(12.0).max(9.0);
        let w = (text_width(&size_text, frame_text_size) + look.dp(24.0)).max(look.dp(56.0));
        let h = look.dp(28.0).max(20.0);
        let x = (state.selection.x + state.selection.w * 0.5 - w * 0.5)
            .clamp(0.0, (vw - w).max(0.0))
            .round();
        let below = state.selection.y + state.selection.h + look.dp(12.0);
        let above = state.selection.y - h - look.dp(12.0);
        let y = if below + h + look.dp(20.0) <= vh {
            below
        } else {
            above
        }
        .clamp(0.0, (vh - h).max(0.0))
        .round();
        Some(Rect {
            x,
            y,
            w: w.round(),
            h: h.round(),
        })
    } else {
        None
    };
    let frame_caption = state
        .selection_window()
        .map(|window| window.caption().to_owned())
        .unwrap_or_default();
    let frame_caption_chip = frame_chip.and_then(|chip| {
        if frame_caption.is_empty() {
            return None;
        }
        let caption_size = look.fs(12.0).max(9.0);
        let w = (text_width(&frame_caption, caption_size) + look.dp(24.0)).min(vw - look.dp(16.0));
        let h = chip.h;
        let x = (chip.x - w - look.dp(6.0)).max(look.dp(8.0));
        Some(Rect {
            x: x.round(),
            y: chip.y,
            w: w.round(),
            h,
        })
    });

    OverlayLayout {
        toolbar,
        toolbar_radius,
        size_chip,
        size_text,
        divider,
        dividers,
        buttons,
        text_size,
        chip_text_size,
        icon_size,
        button_radius,
        mode_bar,
        mode_buttons,
        editor_bar,
        editor_buttons,
        style_panel,
        style_buttons,
        palette_bar,
        palette_buttons,
        fab,
        fab_button,
        hint_chip,
        hint_text,
        hint_icon,
        hint_warn,
        hint_is_toast,
        hint_success,
        hint_slide,
        countdown_badge,
        countdown_text,
        countdown_caption,
        loupe,
        text_editor,
        frame_chip,
        frame_caption_chip,
        frame_caption,
    }
}

pub fn target_label(target: OverlayTarget) -> &'static str {
    match target {
        OverlayTarget::Region => "Region",
        OverlayTarget::Window => "Window",
    }
}

/// Computes the single-pill toolbar placement, size chip and button hit
/// boxes. The pill (pick or editor row, plus the confirm group) sits
/// centered as one unit with the FAB at its right end, near the bottom
/// clear of the dock band, and jumps above the selection when the
/// selection would cover it and the top is free.
pub fn compute_layout(state: &OverlayState, look: &LookConfig) -> OverlayLayout {
    compute_layout_inner(state, look, None)
}
