use super::*;

pub fn compute_layout_inner(
    state: &OverlayState,
    look: &LookConfig,
    live_sample: Option<[u8; 3]>,
) -> OverlayLayout {
    let vw = state.viewport_width;
    let vh = state.viewport_height;
    let bar_h = look.dp(64.0).max(40.0);
    let item_h = look.dp(48.0).min(bar_h - look.dp(8.0)).max(28.0);
    let chip_h = look.dp(40.0).min(item_h).max(24.0);
    let text_size = look.fs(13.5).max(10.0);
    let chip_text_size = look.fs(13.0).max(10.0);
    let icon_size = look.dp(24.0).max(16.0);
    let gap = look.dp(4.0).max(2.0);
    let pad_x = look.dp(8.0).max(4.0);
    let divider_w = look.dp(1.0).max(1.0);
    let divider_h = look.dp(24.0).max(8.0);
    let chip_pad = look.dp(14.0);
    let button_pad_l = look.dp(16.0);
    let button_pad_r = look.dp(20.0);

    let pixels = state.capture_pixels();
    let size_text = format_dimensions(pixels.w, pixels.h);
    let mut chip_w = (text_width(&size_text, chip_text_size) + chip_pad * 2.0).max(look.dp(88.0));

    let natural_button_w = |action: ToolbarAction| -> f32 {
        button_pad_l
            + icon_size
            + look.dp(8.0)
            + text_width(action.label(), text_size)
            + button_pad_r
    };
    let compact_button_w = look.dp(12.0) * 2.0 + icon_size;

    let available = (vw - look.dp(16.0)).max(1.0);
    let mut show_label = true;
    let mut widths: Vec<(ToolbarAction, f32)> = ToolbarAction::ALL
        .iter()
        .map(|action| (*action, natural_button_w(*action)))
        .collect();
    let total = |chip_w: f32, widths: &[(ToolbarAction, f32)]| -> f32 {
        pad_x * 2.0 + chip_w + divider_w + widths.iter().map(|(_, w)| *w).sum::<f32>() + gap * 4.0
    };
    if total(chip_w, &widths) > available {
        widths = ToolbarAction::ALL
            .iter()
            .map(|action| (*action, compact_button_w))
            .collect();
        show_label = false;
    }
    if total(chip_w, &widths) > available {
        let rest = total(0.0, &widths) - pad_x * 2.0 - divider_w - gap * 4.0;
        chip_w = (available - pad_x * 2.0 - divider_w - gap * 4.0 - rest)
            .max(look.dp(56.0))
            .min(chip_w);
    }
    let toolbar_w = total(chip_w, &widths);
    let toolbar_x = ((vw - toolbar_w) * 0.5).max(look.dp(8.0));
    let low_y = vh - look.dp(40.0) - bar_h;
    let high_y = look.dp(24.0);
    let has_sel = state.phase != OverlayPhase::Select && state.has_selection();
    let reaches_low = state.selection_bottom() > low_y - look.dp(16.0);
    let clear_high = state.selection.y > high_y + bar_h + look.dp(16.0);
    let high = has_sel && reaches_low && clear_high;
    let toolbar_y = (if high { high_y } else { low_y })
        .max(0.0)
        .min((vh - bar_h).max(0.0));

    let toolbar = Rect {
        x: toolbar_x.round(),
        y: toolbar_y.round(),
        w: toolbar_w.round(),
        h: bar_h.round(),
    };
    let toolbar_radius = toolbar.h * 0.5;
    let item_y = toolbar.y + (toolbar.h - item_h).round() * 0.5;
    let chip_rect = Rect {
        x: toolbar.x + pad_x,
        y: toolbar.y + (toolbar.h - chip_h).round() * 0.5,
        w: chip_w.round(),
        h: chip_h.round(),
    };
    let mut cursor = chip_rect.x + chip_rect.w + gap;
    let divider = Rect {
        x: cursor.round(),
        y: toolbar.y + (toolbar.h - divider_h).round() * 0.5,
        w: divider_w.round(),
        h: divider_h.round(),
    };
    cursor += divider.w + gap;
    let mut buttons = Vec::with_capacity(ToolbarAction::ALL.len());
    for (action, width) in widths {
        let rect = Rect {
            x: cursor.round(),
            y: item_y.round(),
            w: width.round(),
            h: item_h.round(),
        };
        cursor += rect.w + gap;
        buttons.push(ToolbarButton {
            action,
            rect,
            icon: action.icon(),
            label: action.label(),
            show_label,
        });
    }
    let button_radius = look.rad(16.0).max(8.0);

    // --- Mode / target / colour-format / timer strip ----------------------
    let editing = state.is_marking();
    let mut mode_specs = Vec::new();
    for mode in OverlayMode::ALL {
        let active = state.mode == mode;
        let is_recording = mode == OverlayMode::Record && state.recording_active;
        mode_specs.push(ExtraSpec {
            action: OverlayAction::Mode(mode),
            icon: if is_recording {
                "stop_circle"
            } else {
                mode.icon()
            },
            label: if is_recording {
                "Recording"
            } else {
                mode.label()
            },
            active,
            danger: mode == OverlayMode::Record,
            badge: None,
            wide: active,
            text_only: false,
        });
    }
    if state.mode == OverlayMode::Colour {
        for format in OverlayColourFormat::ALL {
            mode_specs.push(ExtraSpec {
                action: OverlayAction::ColourFormat(format),
                icon: "",
                label: format.label(),
                active: state.colour_format == format,
                danger: false,
                badge: None,
                wide: false,
                text_only: true,
            });
        }
    } else {
        for target in [OverlayTarget::Region, OverlayTarget::Window] {
            mode_specs.push(ExtraSpec {
                action: OverlayAction::Target(target),
                icon: OverlayAction::Target(target).icon(),
                label: target_label(target),
                active: state.target == target,
                danger: false,
                badge: None,
                wide: state.target == target,
                text_only: false,
            });
        }
        let timer_value = if state.mode == OverlayMode::Record {
            state.record_countdown
        } else {
            state.countdown_remaining.unwrap_or(state.timer_secs)
        };
        mode_specs.push(ExtraSpec {
            action: OverlayAction::CycleTimer,
            icon: "timer",
            label: "Timer",
            active: timer_value > 0,
            danger: false,
            badge: (timer_value > 0).then(|| timer_value.to_string()),
            wide: false,
            text_only: false,
        });
        if state.mode == OverlayMode::Screenshot {
            mode_specs.push(ExtraSpec {
                action: OverlayAction::ToggleMarkup,
                icon: "edit",
                label: "Mark up",
                active: state.markup,
                danger: false,
                badge: None,
                wide: state.markup,
                text_only: false,
            });
        }
        if state.mode == OverlayMode::Record {
            mode_specs.push(ExtraSpec {
                action: OverlayAction::ToggleMic,
                icon: if state.mic { "mic" } else { "mic_off" },
                label: "Microphone",
                active: state.mic,
                danger: false,
                badge: None,
                wide: false,
                text_only: false,
            });
            mode_specs.push(ExtraSpec {
                action: OverlayAction::ToggleSystem,
                icon: if state.system { "volume_up" } else { "volume_off" },
                label: "System audio",
                active: state.system,
                danger: false,
                badge: None,
                wide: false,
                text_only: false,
            });
        }
    }
    mode_specs.push(ExtraSpec {
        action: OverlayAction::Settings,
        icon: "settings",
        label: "Capture settings",
        active: false,
        danger: false,
        badge: None,
        wide: false,
        text_only: false,
    });
    let mut mode_row = layout_extra_row(mode_specs, look, available);
    let mode_item_h = look.dp(40.0).max(24.0);
    let mode_row_h = mode_item_h + 16.0;
    let mode_y = if toolbar.y - look.dp(8.0) - mode_row_h >= 0.0 {
        toolbar.y - look.dp(8.0) - mode_row_h
    } else {
        (toolbar.y + toolbar.h + look.dp(8.0))
            .min((vh - mode_row_h).max(0.0))
            .max(0.0)
    };
    let (mode_bar, mode_buttons) = if editing {
        (Rect::default(), Vec::new())
    } else {
        let bar = place_extra_row(&mut mode_row, vw * 0.5, mode_y, mode_item_h);
        let buttons: Vec<OverlayExtraButton> =
            mode_row.1.into_iter().map(|(_, button)| button).collect();
        (bar, buttons)
    };

    // --- Annotation editor strip ------------------------------------------
    let mut editor_bar = Rect::default();
    let mut editor_buttons = Vec::new();
    if editing {
        let mut specs = vec![ExtraSpec {
            action: OverlayAction::LeaveMarkup,
            icon: "arrow_back",
            label: "Back",
            active: false,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        }];
        for tool in AnnotationTool::ALL {
            specs.push(ExtraSpec {
                action: OverlayAction::Tool(tool),
                icon: tool.icon(),
                label: tool.label(),
                active: state.tool == tool,
                danger: false,
                badge: None,
                wide: false,
                text_only: false,
            });
        }
        specs.push(ExtraSpec {
            action: OverlayAction::ToggleStyles,
            icon: "palette",
            label: "Colour and size",
            active: state.styles_open,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        });
        specs.push(ExtraSpec {
            action: OverlayAction::Undo,
            icon: "undo",
            label: "Undo",
            active: false,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        });
        specs.push(ExtraSpec {
            action: OverlayAction::Redo,
            icon: "redo",
            label: "Redo",
            active: false,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        });
        specs.push(ExtraSpec {
            action: OverlayAction::Pin,
            icon: "keep",
            label: "Pin it",
            active: false,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        });
        specs.push(ExtraSpec {
            action: OverlayAction::ReadText,
            icon: "document_scanner",
            label: "Copy text",
            active: false,
            danger: false,
            badge: None,
            wide: false,
            text_only: false,
        });
        let mut row = layout_extra_row(specs, look, available);
        editor_bar = place_extra_row(&mut row, vw * 0.5, look.dp(16.0), mode_item_h);
        editor_buttons = row.1.into_iter().map(|(_, button)| button).collect();
    }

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
        let mut row = layout_extra_row(specs, look, available);
        let panel_h = look.dp(56.0).max(mode_row_h);
        let above = editor_bar.y - look.dp(12.0) - panel_h;
        let panel_y = if above >= 0.0 {
            above
        } else {
            (editor_bar.y + editor_bar.h + look.dp(12.0))
                .min((vh - panel_h).max(0.0))
                .max(0.0)
        };
        let item = look.dp(40.0).max(24.0);
        let mut placed = place_extra_row(&mut row, editor_bar.center().x, panel_y, item);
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
        let mut row = layout_extra_row(specs, look, available);
        let panel_h = look.dp(56.0).max(mode_row_h);
        let above = mode_bar.y - look.dp(12.0) - panel_h;
        let panel_y = if above >= 0.0 {
            above
        } else {
            (mode_bar.y + mode_bar.h + look.dp(12.0))
                .min((vh - panel_h).max(0.0))
                .max(0.0)
        };
        let item = look.dp(40.0).max(24.0);
        let mut placed = place_extra_row(&mut row, mode_bar.center().x, panel_y, item);
        placed.h = panel_h.round();
        palette_bar = placed;
        palette_buttons = row.1.into_iter().map(|(_, button)| button).collect();
    }

    // --- Shutter FAB beside the toolbar -----------------------------------
    let fab_size = look.dp(56.0).max(40.0);
    let right_x = toolbar.x + toolbar.w + look.dp(8.0);
    let left_x = toolbar.x - look.dp(8.0) - fab_size;
    let fab = if right_x + fab_size <= vw - look.dp(8.0) {
        Rect {
            x: right_x.round(),
            y: (toolbar.y + (toolbar.h - fab_size) * 0.5).round(),
            w: fab_size.round(),
            h: fab_size.round(),
        }
    } else if left_x >= look.dp(8.0) {
        Rect {
            x: left_x.round(),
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
    let hint_is_toast = state.toast.is_some();
    let hint_warn = state.toast.as_ref().is_some_and(|toast| toast.warn);
    let hint_icon = if let Some(toast) = &state.toast {
        toast.icon
    } else {
        "info"
    };
    let hint_text = if state.toast.is_some()
        || state.hint_fresh
        || state.countdown_remaining.is_some()
        || state.text_input.is_some()
    {
        if state.countdown_remaining.is_some() && state.toast.is_none() {
            String::new()
        } else {
            state.mode_hint()
        }
    } else {
        String::new()
    };
    let hint_h = look.dp(28.0).max(20.0);
    let hint_text_size = look.fs(13.0).max(9.0);
    let hint_icon_size = look.dp(16.0).max(12.0);
    let hint_w = if hint_text.is_empty() {
        0.0
    } else {
        (look.dp(22.0) + hint_icon_size + look.dp(6.0) + text_width(&hint_text, hint_text_size))
            .min(vw - look.dp(16.0))
    };
    let hint_x = ((vw - hint_w) * 0.5).max(look.dp(8.0));
    let hint_y = if editing {
        (editor_bar.y + editor_bar.h + look.dp(10.0)).min((vh - hint_h).max(0.0))
    } else if high {
        (vh - look.dp(40.0) - hint_h - look.dp(20.0)).max(0.0)
    } else {
        look.dp(28.0).min((vh - hint_h).max(0.0))
    };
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
        let width = (text_width(&input.text, input.size)
            + look.dp(14.0)
            + editor_text_size * 0.7)
            .max(look.dp(40.0))
            .min(vw - look.dp(16.0));
        let height = (input.size * LINE_HEIGHT_FACTOR + look.dp(12.0))
            .max(look.dp(28.0))
            .min(vh - look.dp(16.0));
        Rect {
            x: input
                .position
                .x
                .clamp(0.0, (vw - width).max(0.0))
                .round(),
            y: input
                .position
                .y
                .clamp(0.0, (vh - height).max(0.0))
                .round(),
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
        Some(Rect { x, y, w: w.round(), h: h.round() })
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
        size_chip: chip_rect,
        size_text,
        divider,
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

/// Computes the toolbar placement, size chip and button hit boxes. The pill
/// sits centered near the bottom (clear of the dock band) and jumps above the
/// selection when the selection would cover it and the top is free.
pub fn compute_layout(state: &OverlayState, look: &LookConfig) -> OverlayLayout {
    compute_layout_inner(state, look, None)
}


