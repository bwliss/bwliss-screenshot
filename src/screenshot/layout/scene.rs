use super::*;

/// Builds the complete overlay scene: frozen frame, shade outside the
/// selection, crosshair guides, selection frame/brackets and the toolbar.
pub fn build_overlay_scene(
    state: &OverlayState,
    theme: &ThemePalette,
    look: &LookConfig,
) -> OverlayScene {
    build_overlay_scene_inner(state, None, theme, look, None, None)
}

/// Builds the overlay scene with live frozen-frame sampling for the loupe
/// magnification cells and colour readout.
pub fn build_overlay_scene_with_image(
    state: &OverlayState,
    image: &FrozenImage,
    theme: &ThemePalette,
    look: &LookConfig,
) -> OverlayScene {
    build_overlay_scene_inner(state, Some(image), theme, look, None, None)
}

/// Builds the overlay scene with the shell's hover/press hits applied as
/// Material state-layer tints on the toolbar controls (Lucid's StateLayer).
pub fn build_overlay_scene_with_image_and_hover(
    state: &OverlayState,
    image: &FrozenImage,
    theme: &ThemePalette,
    look: &LookConfig,
    hover: Option<OverlayHit>,
    pressed: Option<OverlayHit>,
) -> OverlayScene {
    build_overlay_scene_inner(state, Some(image), theme, look, hover, pressed)
}

pub fn build_overlay_scene_inner(
    state: &OverlayState,
    image: Option<&FrozenImage>,
    theme: &ThemePalette,
    look: &LookConfig,
    hover: Option<OverlayHit>,
    pressed: Option<OverlayHit>,
) -> OverlayScene {
    let live_sample = if state.pointer_in {
        image.and_then(|image| {
            image.rgb_for_logical(
                state.pointer.x,
                state.pointer.y,
                state.viewport_width,
                state.viewport_height,
            )
        })
    } else {
        None
    };
    let layout = compute_layout_inner(state, look, live_sample);
    let mut items = Vec::new();
    let vw = state.viewport_width;
    let vh = state.viewport_height;
    let is_light = luma_rgb(theme.surface) > 0.5;
    let primary = rgba(theme.primary, 1.0);
    let on_surface = rgba(theme.on_surface, 1.0);
    let on_surface_variant = rgba(theme.on_surface_variant, 1.0);
    let surface_container = rgba(theme.surface_container, 1.0);
    let surface_container_highest = rgba(theme.surface_container_highest, 1.0);
    let scrim = [0.0, 0.0, 0.0, if is_light { 0.36 } else { 0.5 }];
    let shadow_alpha = if is_light { 0.18 } else { 0.4 };
    let text_color = on_surface;

    // 1. Frozen frame fills the overlay stage — or, in the markup preview,
    // the capture sits centred over a dimmed backdrop (Lucid ShotStage).
    let sel = state.selection;
    if state.preview && sel.w > 0.0 && sel.h > 0.0 {
        let preview_scrim = [0.0, 0.0, 0.0, if is_light { 0.45 } else { 0.62 }];
        let right = sel.x + sel.w;
        let bottom = sel.y + sel.h;
        push_rect(&mut items, 0.0, 0.0, vw, sel.y.max(0.0), 0.0, preview_scrim);
        push_rect(
            &mut items,
            0.0,
            bottom,
            vw,
            (vh - bottom).max(0.0),
            0.0,
            preview_scrim,
        );
        push_rect(
            &mut items,
            0.0,
            sel.y,
            sel.x.max(0.0),
            sel.h,
            0.0,
            preview_scrim,
        );
        push_rect(
            &mut items,
            right,
            sel.y,
            (vw - right).max(0.0),
            sel.h,
            0.0,
            preview_scrim,
        );
        let shadow_drop = look.dp(6.0);
        if shadow_drop > 0.0 {
            push_rect(
                &mut items,
                sel.x,
                bottom,
                sel.w,
                shadow_drop,
                0.0,
                [0.0, 0.0, 0.0, 0.35],
            );
        }
        items.push(ShotDrawItem::Image {
            x: sel.x,
            y: sel.y,
            w: sel.w,
            h: sel.h,
            source: state.frozen_path.to_string_lossy().into_owned(),
            alpha: 1.0,
            radius: look.rad(16.0).max(8.0),
        });
    } else {
        items.push(ShotDrawItem::Image {
            x: 0.0,
            y: 0.0,
            w: vw,
            h: vh,
            source: state.frozen_path.to_string_lossy().into_owned(),
            alpha: 1.0,
            radius: 0.0,
        });
    }

    // 2. Shade outside the selection (or the whole screen before one exists).
    // In colour mode no shade is shown; in window targeting the window under
    // the pointer is cut out. The preview stage already dims everything.
    let sel = state.selection;
    let shade_rect = if state.preview || state.mode == OverlayMode::Colour {
        None
    } else if state.phase == OverlayPhase::Select && state.target == OverlayTarget::Window {
        state.hovered_window().map(|window| window.rect())
    } else if state.phase != OverlayPhase::Select && sel.w > 0.0 && sel.h > 0.0 {
        Some(Rect {
            x: sel.x,
            y: sel.y,
            w: sel.w,
            h: sel.h,
        })
    } else {
        None
    };
    // The markup preview already scrims only outside the capture (step
    // 1); drawing the full-screen shade here too dimmed the very image
    // being marked up.
    if !state.preview && state.mode != OverlayMode::Colour {
        if let Some(hole) = shade_rect {
            let right = hole.x + hole.w;
            let bottom = hole.y + hole.h;
            push_rect(&mut items, 0.0, 0.0, vw, hole.y.max(0.0), 0.0, scrim);
            push_rect(
                &mut items,
                0.0,
                bottom,
                vw,
                (vh - bottom).max(0.0),
                0.0,
                scrim,
            );
            push_rect(&mut items, 0.0, hole.y, hole.x.max(0.0), hole.h, 0.0, scrim);
            push_rect(
                &mut items,
                right,
                hole.y,
                (vw - right).max(0.0),
                hole.h,
                0.0,
                scrim,
            );
        } else {
            push_rect(&mut items, 0.0, 0.0, vw, vh, 0.0, scrim);
        }
    }

    // Hovered window preview outline.
    if state.phase == OverlayPhase::Select && state.mode != OverlayMode::Colour {
        if let Some(window) = state.hovered_window() {
            let rect = window.rect();
            if state.target == OverlayTarget::Region {
                items.push(ShotDrawItem::Rect {
                    x: rect.x - 1.0,
                    y: rect.y - 1.0,
                    w: rect.w + 2.0,
                    h: rect.h + 2.0,
                    radii: [look.rad(4.0).max(2.0); 4],
                    fill: [0.0, 0.0, 0.0, 0.0],
                    border: Some((look.dp(2.0).max(1.5), with_alpha(primary, 0.6))),
                });
            }
            let size_text = format_dimensions(
                (rect.w * state.ratio()).round().max(1.0) as u32,
                (rect.h * state.image_height as f32 / state.viewport_height.max(1.0))
                    .round()
                    .max(1.0) as u32,
            );
            let chip_size = look.fs(12.0).max(9.0);
            let chip_w = (text_width(&size_text, chip_size) + look.dp(24.0))
                .max(look.dp(56.0))
                .min(vw - look.dp(16.0));
            let chip_h = look.dp(28.0).max(20.0);
            let chip_x = (rect.x + rect.w * 0.5 - chip_w * 0.5).clamp(0.0, (vw - chip_w).max(0.0));
            let below = rect.y + rect.h + look.dp(12.0);
            let chip_y = if below + chip_h + look.dp(20.0) <= vh {
                below
            } else {
                rect.y - chip_h - look.dp(12.0)
            }
            .clamp(0.0, (vh - chip_h).max(0.0));
            push_rect(
                &mut items,
                chip_x.round(),
                chip_y.round(),
                chip_w.round(),
                chip_h,
                chip_h * 0.5,
                surface_container,
            );
            items.push(ShotDrawItem::Text {
                x: (chip_x + chip_w * 0.5).round(),
                y: text_vcenter((chip_y + chip_h * 0.5).round(), chip_size),
                text: size_text,
                size: chip_size,
                weight: 600,
                color: on_surface,
                family: ShotTextFamily::Mono,
                anchor: ShotTextAnchor::Center,
            });
        }
    }

    // 3. Crosshair guides through the pointer before a drag starts.
    if state.phase == OverlayPhase::Select
        && state.pointer_in
        && state.mode != OverlayMode::Colour
        && state.target == OverlayTarget::Region
    {
        let guide = with_alpha(primary, 0.55);
        push_rect(
            &mut items,
            state.pointer.x.round(),
            0.0,
            1.0,
            vh,
            0.0,
            guide,
        );
        push_rect(
            &mut items,
            0.0,
            state.pointer.y.round(),
            vw,
            1.0,
            0.0,
            guide,
        );
    }

    // 4. Selection frame: outside outline plus viewfinder corner brackets.
    let frame_ink = if state.mode == OverlayMode::Record {
        rgba(theme.error, 1.0)
    } else {
        primary
    };
    if state.phase != OverlayPhase::Select && state.has_selection() {
        let thick = look.dp(4.0).max(2.0);
        let bracket = look.dp(26.0).max(thick * 2.0);
        items.push(ShotDrawItem::Rect {
            x: sel.x - 2.0,
            y: sel.y - 2.0,
            w: sel.w + 4.0,
            h: sel.h + 4.0,
            radii: [4.0; 4],
            fill: [0.0, 0.0, 0.0, 0.0],
            border: Some((2.0, frame_ink)),
        });
        if sel.w > bracket * 2.0 && sel.h > bracket * 2.0 {
            let corners = [
                (sel.x - 2.0 - thick, sel.y - 2.0 - thick, false),
                (
                    sel.x + sel.w + 2.0 - bracket + thick,
                    sel.y - 2.0 - thick,
                    true,
                ),
                (
                    sel.x - 2.0 - thick,
                    sel.y + sel.h + 2.0 - bracket + thick,
                    false,
                ),
                (
                    sel.x + sel.w + 2.0 - bracket + thick,
                    sel.y + sel.h + 2.0 - bracket + thick,
                    true,
                ),
            ];
            let radius = thick * 0.5;
            for (cx, cy, is_right) in corners {
                let is_bottom = cy > sel.y + sel.h * 0.5;
                let hbar_y = if is_bottom { cy + bracket - thick } else { cy };
                push_rect(&mut items, cx, hbar_y, bracket, thick, radius, frame_ink);
                let vbar_x = if is_right { cx + bracket - thick } else { cx };
                push_rect(&mut items, vbar_x, cy, thick, bracket, radius, frame_ink);
            }
        }
    }

    let show_handles = (state.phase == OverlayPhase::Selected || state.adjustment.is_some())
        && state.draft.is_none()
        && state.text_input.is_none()
        && (!state.is_marking() || state.tool == AnnotationTool::Move);
    if show_handles {
        for grip in grips(sel, look) {
            let p = grip.center(sel);
            let (w, h) = match grip {
                Grip(0, _) => (26., 6.),
                Grip(_, 0) => (6., 26.),
                _ => (14., 14.),
            };
            let (w, h) = (look.dp(w), look.dp(h));
            items.push(ShotDrawItem::Rect {
                x: p.x - w * 0.5,
                y: p.y - h * 0.5,
                w,
                h,
                radii: [w.min(h) * 0.5; 4],
                fill: frame_ink,
                border: Some((look.dp(2.), rgba(theme.surface_container, 1.))),
            });
        }
    }

    // Selection dimension/caption chips hanging off the frame (ShotFrame).
    if let Some(chip) = layout.frame_chip {
        push_rect(
            &mut items,
            chip.x,
            chip.y + look.dp(2.0),
            chip.w,
            chip.h,
            chip.h * 0.5,
            [0.0, 0.0, 0.0, shadow_alpha],
        );
        items.push(ShotDrawItem::Rect {
            x: chip.x,
            y: chip.y,
            w: chip.w,
            h: chip.h,
            radii: [chip.h * 0.5; 4],
            fill: rgba(theme.primary_container, 1.0),
            border: None,
        });
        let frame_text_size = look.fs(12.0).max(9.0);
        items.push(ShotDrawItem::Text {
            x: chip.x + chip.w * 0.5,
            y: text_vcenter(chip.y + chip.h * 0.5, frame_text_size),
            text: layout.size_text.clone(),
            size: frame_text_size,
            weight: 600,
            color: rgba(theme.on_primary_container, 1.0),
            family: ShotTextFamily::Mono,
            anchor: ShotTextAnchor::Center,
        });
    }
    if let Some(chip) = layout.frame_caption_chip {
        let frame_text_size = look.fs(12.0).max(9.0);
        items.push(ShotDrawItem::Rect {
            x: chip.x,
            y: chip.y,
            w: chip.w,
            h: chip.h,
            radii: [chip.h * 0.5; 4],
            fill: surface_container,
            border: Some((1.0, with_alpha(on_surface, 0.1))),
        });
        items.push(ShotDrawItem::Text {
            x: chip.x + chip.w * 0.5,
            y: text_vcenter(chip.y + chip.h * 0.5, frame_text_size),
            text: layout.frame_caption.clone(),
            size: frame_text_size,
            weight: 500,
            color: on_surface,
            family: ShotTextFamily::Sans,
            anchor: ShotTextAnchor::Center,
        });
    }

    // 4b. Annotation marks and the in-progress draft (clipped visually by
    // lying above the selection frame; final export clips exactly).
    if state.has_selection()
        && (!state.annotations.is_empty()
            || state.draft.is_some()
            || state.text_input.is_some()
            || state.is_marking())
    {
        let mut preview: Vec<Annotation> = state.annotations.clone();
        if let Some(draft) = &state.draft {
            preview.push(draft.clone());
        }
        for annotation in &preview {
            push_annotation_preview(
                &mut items,
                annotation,
                image,
                state,
                theme,
                look,
                &selection_clip(state),
            );
        }
    }
    if let (Some(input), Some(editor)) = (&state.text_input, layout.text_editor) {
        let ink = rgba(state.current_ink_rgb(), 1.0);
        items.push(ShotDrawItem::Rect {
            x: editor.x,
            y: editor.y,
            w: editor.w,
            h: editor.h,
            radii: [look.dp(8.0).max(4.0); 4],
            fill: with_alpha(surface_container, 0.85),
            border: Some((1.0, with_alpha(primary, 0.8))),
        });
        let text_size = input.size.max(8.0);
        let text_x = editor.x + look.dp(7.0);
        items.push(ShotDrawItem::Text {
            x: text_x,
            y: text_vcenter(editor.y + editor.h * 0.5, text_size),
            text: input.text.clone(),
            size: text_size,
            weight: 700,
            color: ink,
            family: ShotTextFamily::Sans,
            anchor: ShotTextAnchor::Start,
        });
        let caret_x = text_x + text_width(&input.text, text_size);
        let caret_h = (text_size * LINE_HEIGHT_FACTOR)
            .min(editor.h - look.dp(6.0))
            .max(4.0);
        push_rect(
            &mut items,
            caret_x.round(),
            (editor.y + (editor.h - caret_h) * 0.5).round(),
            2.0,
            caret_h,
            1.0,
            ink,
        );
    }

    // 5. Floating Material 3 expressive toolbar with dimensions + actions.
    let bar = layout.toolbar;
    push_rect(
        &mut items,
        bar.x,
        bar.y + look.dp(4.0),
        bar.w,
        bar.h,
        layout.toolbar_radius,
        [0.0, 0.0, 0.0, shadow_alpha],
    );
    push_rect(
        &mut items,
        bar.x,
        bar.y,
        bar.w,
        bar.h,
        layout.toolbar_radius,
        rgba(theme.surface_container, 1.0),
    );

    // Selection dimensions chip (strong primary container like ShotChip).
    let chip = layout.size_chip;
    if chip.w > 0.0 && chip.h > 0.0 {
        push_rect(
            &mut items,
            chip.x,
            chip.y,
            chip.w,
            chip.h,
            chip.h * 0.5,
            rgba(theme.primary_container, 1.0),
        );
        items.push(ShotDrawItem::Text {
            x: chip.x + chip.w * 0.5,
            y: text_vcenter(chip.y + chip.h * 0.5, layout.chip_text_size),
            text: layout.size_text.clone(),
            size: layout.chip_text_size,
            weight: 600,
            color: rgba(theme.on_primary_container, 1.0),
            family: ShotTextFamily::Mono,
            anchor: ShotTextAnchor::Center,
        });
    }

    for divider in &layout.dividers {
        push_rect(
            &mut items,
            divider.x,
            divider.y,
            divider.w,
            divider.h,
            0.0,
            with_alpha(rgba(theme.outline, 1.0), 0.7),
        );
    }

    for button in &layout.buttons {
        let rect = button.rect;
        let (fill, ink) = match button.action {
            ToolbarAction::Save => (
                rgba(theme.primary_container, 1.0),
                rgba(theme.on_primary_container, 1.0),
            ),
            ToolbarAction::Copy => (rgba(theme.surface_container_high, 1.0), text_color),
            ToolbarAction::Cancel => ([0.0, 0.0, 0.0, 0.0], on_surface_variant),
        };
        push_rect(
            &mut items,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            layout.button_radius,
            fill,
        );
        let is_pressed = pressed == Some(OverlayHit::Primary(button.action));
        let is_hover = hover == Some(OverlayHit::Primary(button.action));
        if is_hover || is_pressed {
            push_rect(
                &mut items,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                layout.button_radius,
                with_alpha(ink, if is_pressed { 0.14 } else { 0.08 }),
            );
        }
        let label_w = if button.show_label {
            text_width(button.label, layout.text_size)
        } else {
            0.0
        };
        let content_w = if button.show_label {
            layout.icon_size + look.dp(8.0) + label_w
        } else {
            layout.icon_size
        };
        let content_x = rect.x + (rect.w - content_w) * 0.5;
        let center_y = rect.y + rect.h * 0.5;
        items.push(ShotDrawItem::Icon {
            name: button.icon.to_owned(),
            x: content_x,
            y: center_y - layout.icon_size * 0.5,
            size: layout.icon_size,
            color: ink,
            alpha: 1.0,
            fill: 0.0,
        });
        if button.show_label {
            items.push(ShotDrawItem::Text {
                x: content_x + layout.icon_size + look.dp(8.0),
                y: text_vcenter(center_y, layout.text_size),
                text: button.label.to_owned(),
                size: layout.text_size,
                weight: 600,
                color: ink,
                family: ShotTextFamily::Sans,
                anchor: ShotTextAnchor::Start,
            });
        }
    }

    // 6. Mode/editor buttons live inside the one pill drawn above (no
    // second bar background); the style and palette sheets are separate
    // floating panels of their own, as in Lucid.
    let editing = state.is_marking();
    if !editing && !layout.mode_buttons.is_empty() {
        push_extra_buttons(
            &mut items,
            &layout.mode_buttons,
            state,
            theme,
            look,
            hover,
            pressed,
        );
    }
    if editing && !layout.editor_buttons.is_empty() {
        push_extra_buttons(
            &mut items,
            &layout.editor_buttons,
            state,
            theme,
            look,
            hover,
            pressed,
        );
        if !layout.style_buttons.is_empty() {
            push_extra_bar(
                &mut items,
                layout.style_panel,
                &layout.style_buttons,
                state,
                theme,
                look,
                hover,
                pressed,
            );
        }
    }
    if !layout.palette_buttons.is_empty() {
        push_extra_bar(
            &mut items,
            layout.palette_bar,
            &layout.palette_buttons,
            state,
            theme,
            look,
            hover,
            pressed,
        );
    }
    if let Some(fab_button) = &layout.fab_button {
        draw_extra_button(
            &mut items, fab_button, state, theme, look, true, hover, pressed,
        );
    }

    // 7. Hint / toast chip.
    if layout.hint_chip.w > 0.0 {
        let chip = layout.hint_chip;
        let is_toast = layout.hint_is_toast;
        let t = if is_toast {
            let p = layout.hint_slide.clamp(0.0, 1.0);
            1.0 - (1.0 - p) * (1.0 - p) * (1.0 - p)
        } else {
            1.0
        };
        let slide_y = if is_toast {
            (1.0 - t) * look.dp(10.0)
        } else {
            0.0
        };
        let slide_x = if is_toast {
            -(1.0 - t) * look.dp(12.0)
        } else {
            0.0
        };
        let fill = if layout.hint_success {
            [0.12, 0.56, 0.27, 0.96]
        } else {
            surface_container
        };
        let border = if layout.hint_success {
            Some((1.0, [0.38, 0.86, 0.52, 0.55]))
        } else {
            Some((1.0, with_alpha(on_surface, 0.1)))
        };
        let cy = chip.y + slide_y;
        push_rect(
            &mut items,
            chip.x,
            cy + look.dp(3.0),
            chip.w,
            chip.h,
            chip.h * 0.5,
            [0.0, 0.0, 0.0, if is_light { 0.14 } else { 0.34 }],
        );
        items.push(ShotDrawItem::Rect {
            x: chip.x,
            y: cy,
            w: chip.w,
            h: chip.h,
            radii: [chip.h * 0.5; 4],
            fill,
            border,
        });
        let pad = if is_toast {
            look.dp(16.0)
        } else {
            look.dp(12.0)
        };
        let gap = if is_toast {
            look.dp(10.0)
        } else {
            look.dp(8.0)
        };
        let icon_size = if is_toast {
            look.dp(24.0).max(17.0)
        } else {
            look.dp(18.0).max(12.0)
        };
        let icon_color = if layout.hint_success {
            [1.0, 1.0, 1.0, 1.0]
        } else if layout.hint_warn {
            rgba(theme.error, 1.0)
        } else {
            primary
        };
        let text_color = if layout.hint_success {
            [1.0, 1.0, 1.0, (0.25 + 0.75 * t).clamp(0.0, 1.0)]
        } else {
            with_alpha(on_surface, (0.25 + 0.75 * t).clamp(0.0, 1.0))
        };
        items.push(ShotDrawItem::Icon {
            name: layout.hint_icon.to_owned(),
            x: chip.x + pad + slide_x,
            y: (cy + (chip.h - icon_size) * 0.5).round(),
            size: icon_size,
            color: icon_color,
            alpha: (0.25 + 0.75 * t).clamp(0.0, 1.0),
            fill: if layout.hint_success { 1.0 } else { 0.0 },
        });
        let hint_text_size = if is_toast {
            look.fs(16.0).max(12.0)
        } else {
            look.fs(13.0).max(9.0)
        };
        items.push(ShotDrawItem::Text {
            x: chip.x + pad + icon_size + gap + slide_x,
            y: text_vcenter(cy + chip.h * 0.5, hint_text_size),
            text: layout.hint_text.clone(),
            size: hint_text_size,
            weight: if layout.hint_success { 600 } else { 500 },
            color: text_color,
            family: ShotTextFamily::Sans,
            anchor: ShotTextAnchor::Start,
        });
    }

    // 8. Self-timer countdown badge.
    if let Some(badge) = layout.countdown_badge {
        push_rect(
            &mut items,
            badge.x,
            badge.y + look.dp(6.0),
            badge.w,
            badge.h,
            badge.w * 0.5,
            [0.0, 0.0, 0.0, shadow_alpha],
        );
        push_rect(
            &mut items,
            badge.x,
            badge.y,
            badge.w,
            badge.h,
            badge.w * 0.5,
            rgba(theme.primary_container, 1.0),
        );
        if let Some(text) = &layout.countdown_text {
            let number_size = look.fs(72.0).max(28.0).min(badge.h * 0.52);
            items.push(ShotDrawItem::Text {
                x: badge.x + badge.w * 0.5,
                y: text_vcenter(badge.y + badge.h * 0.5, number_size),
                text: text.clone(),
                size: number_size,
                weight: 640,
                color: rgba(theme.on_primary_container, 1.0),
                family: ShotTextFamily::Mono,
                anchor: ShotTextAnchor::Center,
            });
        }
        let caption = layout.countdown_caption;
        if caption.w > 0.0 {
            items.push(ShotDrawItem::Rect {
                x: caption.x,
                y: caption.y,
                w: caption.w,
                h: caption.h,
                radii: [caption.h * 0.5; 4],
                fill: surface_container,
                border: Some((1.0, with_alpha(on_surface, 0.1))),
            });
            let caption_size = look.fs(13.0).max(9.0);
            items.push(ShotDrawItem::Text {
                x: caption.x + caption.w * 0.5,
                y: text_vcenter(caption.y + caption.h * 0.5, caption_size),
                text: "Click to cancel".to_owned(),
                size: caption_size,
                weight: 500,
                color: on_surface,
                family: ShotTextFamily::Sans,
                anchor: ShotTextAnchor::Center,
            });
        }
    }

    // 9. Precision loupe / colour picker lens.
    if let Some(loupe) = &layout.loupe {
        let lens = loupe.lens;
        let radius = look.rad(28.0).max(8.0);
        push_rect(
            &mut items,
            lens.x,
            lens.y + look.dp(4.0),
            lens.w,
            lens.h,
            radius,
            [0.0, 0.0, 0.0, if is_light { 0.22 } else { 0.45 }],
        );
        push_rect(
            &mut items,
            lens.x,
            lens.y,
            lens.w,
            lens.h,
            radius,
            rgba(theme.surface_container, 1.0),
        );
        let canvas = loupe.canvas;
        let mut sampled_pixels = false;
        if let Some(image) = image {
            let (fx, fy) = image.pixel_for_logical(
                state.pointer.x,
                state.pointer.y,
                state.viewport_width,
                state.viewport_height,
            );
            let half = loupe.half as i32;
            for row in 0..loupe.cells {
                for col in 0..loupe.cells {
                    let px = fx as i32 - half + col as i32;
                    let py = fy as i32 - half + row as i32;
                    if px >= 0 && py >= 0 {
                        if let Some(rgb) = image.rgb_at(px as u32, py as u32) {
                            sampled_pixels = true;
                            push_rect(
                                &mut items,
                                canvas.x + col as f32 * loupe.zoom,
                                canvas.y + row as f32 * loupe.zoom,
                                loupe.zoom + if col + 1 < loupe.cells { 0.5 } else { 0.0 },
                                loupe.zoom + if row + 1 < loupe.cells { 0.5 } else { 0.0 },
                                0.0,
                                rgba(rgb, 1.0),
                            );
                        }
                    }
                }
            }
        }
        if !sampled_pixels {
            push_rect(
                &mut items,
                canvas.x,
                canvas.y,
                canvas.w,
                canvas.h,
                0.0,
                with_alpha(surface_container_highest, 0.85),
            );
        }
        for index in 1..loupe.cells {
            let offset = index as f32 * loupe.zoom;
            push_rect(
                &mut items,
                canvas.x + offset,
                canvas.y,
                1.0,
                canvas.h,
                0.0,
                [0.0, 0.0, 0.0, 0.14],
            );
            push_rect(
                &mut items,
                canvas.x,
                canvas.y + offset,
                canvas.w,
                1.0,
                0.0,
                [0.0, 0.0, 0.0, 0.14],
            );
        }
        let light_pick = loupe.sample.map(|rgb| luma_rgb(rgb) > 0.6).unwrap_or(false);
        let cell_x = canvas.x + loupe.half as f32 * loupe.zoom;
        let cell_y = canvas.y + loupe.half as f32 * loupe.zoom;
        items.push(ShotDrawItem::Rect {
            x: cell_x - 2.0,
            y: cell_y - 2.0,
            w: loupe.zoom + 4.0,
            h: loupe.zoom + 4.0,
            radii: [look.dp(3.0).max(1.0); 4],
            fill: [0.0, 0.0, 0.0, 0.0],
            border: Some((
                2.0,
                if light_pick {
                    [0.0, 0.0, 0.0, 1.0]
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                },
            )),
        });
        items.push(ShotDrawItem::Rect {
            x: cell_x - 3.0,
            y: cell_y - 3.0,
            w: loupe.zoom + 6.0,
            h: loupe.zoom + 6.0,
            radii: [look.dp(4.0).max(2.0); 4],
            fill: [0.0, 0.0, 0.0, 0.0],
            border: Some((
                1.0,
                if light_pick {
                    rgba([255, 255, 255], 0.7)
                } else {
                    rgba([0, 0, 0], 0.55)
                },
            )),
        });
        items.push(ShotDrawItem::Rect {
            x: lens.x,
            y: lens.y,
            w: lens.w,
            h: lens.h,
            radii: [radius; 4],
            fill: [0.0, 0.0, 0.0, 0.0],
            border: Some((look.dp(3.0).max(2.0), surface_container)),
        });
        let readout = loupe.readout;
        if readout.w > 0.0 && !loupe.label.is_empty() {
            push_rect(
                &mut items,
                readout.x,
                readout.y + look.dp(2.0),
                readout.w,
                readout.h,
                readout.h * 0.5,
                [0.0, 0.0, 0.0, if is_light { 0.16 } else { 0.35 }],
            );
            push_rect(
                &mut items,
                readout.x,
                readout.y,
                readout.w,
                readout.h,
                readout.h * 0.5,
                surface_container,
            );
            let text_size = look.fs(13.0).max(9.0);
            let mut text_x = readout.x + look.dp(11.0);
            if let Some(rgb) = loupe.sample {
                if state.mode == OverlayMode::Colour {
                    let swatch = look.dp(20.0).max(12.0);
                    let swatch_x = readout.x + look.dp(7.0);
                    let swatch_y = readout.y + (readout.h - swatch) * 0.5;
                    items.push(ShotDrawItem::Rect {
                        x: swatch_x,
                        y: swatch_y,
                        w: swatch,
                        h: swatch,
                        radii: [swatch * 0.5; 4],
                        fill: rgba(rgb, 1.0),
                        border: Some((1.0, with_alpha(on_surface, 0.25))),
                    });
                    text_x = swatch_x + swatch + look.dp(8.0);
                }
            }
            items.push(ShotDrawItem::Text {
                x: text_x,
                y: text_vcenter(readout.y + readout.h * 0.5, text_size),
                text: loupe.label.clone(),
                size: text_size,
                weight: 500,
                color: on_surface,
                family: ShotTextFamily::Mono,
                anchor: ShotTextAnchor::Start,
            });
        }
    }

    OverlayScene {
        clear: [0.0, 0.0, 0.0, 1.0],
        items,
        layout,
    }
}

pub fn selection_clip(state: &OverlayState) -> Selection {
    state.selection
}

/// Draws extra buttons with no bar background of their own: the mode and
/// editor rows share the single toolbar pill's background.
pub fn push_extra_buttons(
    items: &mut Vec<ShotDrawItem>,
    buttons: &[OverlayExtraButton],
    state: &OverlayState,
    theme: &ThemePalette,
    look: &LookConfig,
    hover: Option<OverlayHit>,
    pressed: Option<OverlayHit>,
) {
    // Draw a single sliding active pill interpolating between Region and Window.
    let region_btn = buttons
        .iter()
        .find(|b| b.action == OverlayAction::Target(OverlayTarget::Region));
    let window_btn = buttons
        .iter()
        .find(|b| b.action == OverlayAction::Target(OverlayTarget::Window));
    if let (Some(reg), Some(win)) = (region_btn, window_btn) {
        let t = state.target_slide.clamp(0.0, 1.0);
        let rx = reg.rect.x + (win.rect.x - reg.rect.x) * t;
        let ry = reg.rect.y + (win.rect.y - reg.rect.y) * t;
        let rw = reg.rect.w + (win.rect.w - reg.rect.w) * t;
        let rh = reg.rect.h + (win.rect.h - reg.rect.h) * t;
        items.push(ShotDrawItem::Rect {
            x: rx,
            y: ry,
            w: rw,
            h: rh,
            radii: [rh * 0.5; 4],
            fill: rgba(theme.primary, 1.0),
            border: None,
        });
    }
    for button in buttons {
        let is_target_pair = matches!(
            button.action,
            OverlayAction::Target(OverlayTarget::Region | OverlayTarget::Window)
        ) && region_btn.is_some()
            && window_btn.is_some();
        if is_target_pair {
            let mut copy = button.clone();
            copy.active = false;
            draw_extra_button(items, &copy, state, theme, look, false, hover, pressed);
        } else {
            draw_extra_button(items, button, state, theme, look, false, hover, pressed);
        }
    }
}

pub fn push_extra_bar(
    items: &mut Vec<ShotDrawItem>,
    bar: Rect,
    buttons: &[OverlayExtraButton],
    state: &OverlayState,
    theme: &ThemePalette,
    look: &LookConfig,
    hover: Option<OverlayHit>,
    pressed: Option<OverlayHit>,
) {
    if bar.w <= 0.0 || bar.h <= 0.0 {
        return;
    }
    let is_light = luma_rgb(theme.surface) > 0.5;
    push_rect(
        items,
        bar.x,
        bar.y + look.dp(3.0),
        bar.w,
        bar.h,
        look.rad(28.0).max(bar.h * 0.5),
        [0.0, 0.0, 0.0, if is_light { 0.18 } else { 0.38 }],
    );
    items.push(ShotDrawItem::Rect {
        x: bar.x,
        y: bar.y,
        w: bar.w,
        h: bar.h,
        radii: [(bar.h * 0.5).min(look.rad(28.0).max(bar.h * 0.5)); 4],
        fill: rgba(theme.surface_container, 1.0),
        border: Some((1.0, with_alpha(rgba(theme.on_surface, 1.0), 0.06))),
    });
    for button in buttons {
        draw_extra_button(items, button, state, theme, look, false, hover, pressed);
    }
}

pub fn draw_extra_button(
    items: &mut Vec<ShotDrawItem>,
    button: &OverlayExtraButton,
    state: &OverlayState,
    theme: &ThemePalette,
    look: &LookConfig,
    fab: bool,
    hover: Option<OverlayHit>,
    pressed: Option<OverlayHit>,
) {
    let rect = button.rect;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let is_pressed = pressed == Some(OverlayHit::Action(button.action));
    let is_hover = hover == Some(OverlayHit::Action(button.action));
    let on_surface = rgba(theme.on_surface, 1.0);
    let on_surface_variant = rgba(theme.on_surface_variant, 1.0);
    let icon_size = look.dp(24.0).max(16.0);
    let text_size = look.fs(13.0).max(9.0);

    // Colour and size swatches / palette chips are drawn without fills.
    match button.action {
        OverlayAction::SelectInk(index) => {
            let palette = state.ink_palette();
            let rgb = palette[index.min(palette.len() - 1)];
            let center = rect.center();
            let dot = if button.active {
                look.dp(26.0).max(16.0)
            } else {
                look.dp(20.0).max(12.0)
            };
            if button.active {
                let ring = look.dp(34.0).max(22.0);
                items.push(ShotDrawItem::Rect {
                    x: center.x - ring * 0.5,
                    y: center.y - ring * 0.5,
                    w: ring,
                    h: ring,
                    radii: [ring * 0.5; 4],
                    fill: [0.0, 0.0, 0.0, 0.0],
                    border: Some((look.dp(2.0).max(1.5), rgba(theme.on_surface, 1.0))),
                });
            }
            items.push(ShotDrawItem::Rect {
                x: center.x - dot * 0.5,
                y: center.y - dot * 0.5,
                w: dot,
                h: dot,
                radii: [dot * 0.5; 4],
                fill: rgba(rgb, 1.0),
                border: Some((1.0, with_alpha(on_surface, 0.25))),
            });
            return;
        }
        OverlayAction::SelectSize(index) => {
            let center = rect.center();
            if button.active {
                let radius = look.rad(12.0).max(6.0);
                push_rect(
                    items,
                    rect.x + look.dp(3.0),
                    rect.y + look.dp(3.0),
                    rect.w - look.dp(6.0),
                    rect.h - look.dp(6.0),
                    radius,
                    rgba(theme.secondary_container, 1.0),
                );
            }
            let sizes = [6.0f32, 10.0, 15.0];
            let diameter = look.dp(sizes[index.min(sizes.len() - 1)]).max(4.0);
            let dot_color = if button.active {
                rgba(theme.on_secondary_container, 1.0)
            } else {
                on_surface_variant
            };
            items.push(ShotDrawItem::Rect {
                x: center.x - diameter * 0.5,
                y: center.y - diameter * 0.5,
                w: diameter,
                h: diameter,
                radii: [diameter * 0.5; 4],
                fill: dot_color,
                border: None,
            });
            return;
        }
        OverlayAction::CopyPalette(index) => {
            let Some(entry) = state.palette.get(index) else {
                return;
            };
            let center = rect.center();
            let diameter = look.dp(28.0).max(16.0);
            items.push(ShotDrawItem::Rect {
                x: center.x - diameter * 0.5,
                y: center.y - diameter * 0.5,
                w: diameter,
                h: diameter,
                radii: [diameter * 0.5; 4],
                fill: rgba(entry.rgb, 1.0),
                border: Some((1.0, with_alpha(on_surface, 0.25))),
            });
            return;
        }
        OverlayAction::ColourFormat(_) => {
            let ink = if button.active {
                rgba(theme.on_primary, 1.0)
            } else {
                on_surface_variant
            };
            let fill = if button.active {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.surface_container_highest, 1.0)
            };
            let radius = if button.active {
                look.rad(16.0).max(6.0)
            } else {
                rect.h * 0.5
            };
            push_rect(items, rect.x, rect.y, rect.w, rect.h, radius, fill);
            if is_hover || is_pressed {
                push_rect(
                    items,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    radius,
                    with_alpha(ink, if is_pressed { 0.14 } else { 0.08 }),
                );
            }
            items.push(ShotDrawItem::Text {
                x: rect.x + rect.w * 0.5,
                y: text_vcenter(rect.y + rect.h * 0.5, text_size),
                text: button.label.to_owned(),
                size: text_size,
                weight: 600,
                color: ink,
                family: ShotTextFamily::Sans,
                anchor: ShotTextAnchor::Center,
            });
            return;
        }
        _ => {}
    }

    let fill = if fab {
        if button.danger && state.mode == OverlayMode::Record {
            rgba(theme.error, 1.0)
        } else if state.is_marking() {
            rgba(theme.primary, 1.0)
        } else if state.mode == OverlayMode::Text {
            rgba(theme.tertiary, 1.0)
        } else {
            rgba(theme.primary_container, 1.0)
        }
    } else if button.active {
        if button.danger {
            rgba(theme.error_container, 1.0)
        } else {
            rgba(theme.secondary_container, 1.0)
        }
    } else if matches!(button.action, OverlayAction::ToggleStyles) {
        rgba(theme.surface_container_high, 1.0)
    } else {
        [0.0, 0.0, 0.0, 0.0]
    };
    let ink = if fab {
        if button.danger && state.mode == OverlayMode::Record {
            rgba(theme.on_error, 1.0)
        } else if state.is_marking() {
            rgba(theme.on_primary, 1.0)
        } else if state.mode == OverlayMode::Text {
            rgba(theme.on_tertiary, 1.0)
        } else {
            rgba(theme.on_primary_container, 1.0)
        }
    } else if button.active {
        if button.danger {
            rgba(theme.on_error_container, 1.0)
        } else {
            rgba(theme.on_secondary_container, 1.0)
        }
    } else {
        on_surface_variant
    };
    if fab {
        let is_light = luma_rgb(theme.surface) > 0.5;
        push_rect(
            items,
            rect.x,
            rect.y + look.dp(3.0),
            rect.w,
            rect.h,
            look.rad(16.0).max(8.0),
            [0.0, 0.0, 0.0, if is_light { 0.18 } else { 0.38 }],
        );
    }
    let radius = if is_pressed {
        look.rad(12.0).max(6.0)
    } else if fab {
        look.rad(16.0).max(8.0)
    } else if button.active {
        look.rad(16.0).max(8.0)
    } else {
        rect.h * 0.5
    };
    if fill[3] > 0.0 {
        push_rect(items, rect.x, rect.y, rect.w, rect.h, radius, fill);
    }
    if is_hover || is_pressed {
        push_rect(
            items,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            with_alpha(ink, if is_pressed { 0.14 } else { 0.08 }),
        );
    }

    // Palette / style dot inside the colour-and-size button.
    if matches!(button.action, OverlayAction::ToggleStyles) {
        let center = rect.center();
        let diameter = look.dp(22.0).max(14.0);
        items.push(ShotDrawItem::Rect {
            x: center.x - diameter * 0.5,
            y: center.y - diameter * 0.5,
            w: diameter,
            h: diameter,
            radii: [diameter * 0.5; 4],
            fill: rgba(state.current_ink_rgb(), 1.0),
            border: Some((look.dp(2.0).max(1.0), with_alpha(on_surface, 0.35))),
        });
        return;
    }

    let has_icon = !button.icon.is_empty();
    if has_icon && button.show_label {
        let label_w = text_width(button.label, text_size);
        let content_w = icon_size + look.dp(8.0) + label_w;
        let content_x = rect.x + (rect.w - content_w) * 0.5;
        let center_y = rect.y + rect.h * 0.5;
        items.push(ShotDrawItem::Icon {
            name: button.icon.to_owned(),
            x: content_x,
            y: (center_y - icon_size * 0.5).round(),
            size: icon_size,
            color: ink,
            alpha: 1.0,
            fill: state.icon_fill(button.action),
        });
        items.push(ShotDrawItem::Text {
            x: content_x + icon_size + look.dp(8.0),
            y: text_vcenter(center_y, text_size),
            text: button.label.to_owned(),
            size: text_size,
            weight: 600,
            color: ink,
            family: ShotTextFamily::Sans,
            anchor: ShotTextAnchor::Start,
        });
    } else if has_icon {
        items.push(ShotDrawItem::Icon {
            name: button.icon.to_owned(),
            x: rect.x + (rect.w - icon_size) * 0.5,
            y: rect.y + (rect.h - icon_size) * 0.5,
            size: icon_size,
            color: ink,
            alpha: 1.0,
            fill: state.icon_fill(button.action),
        });
    } else {
        items.push(ShotDrawItem::Text {
            x: rect.x + rect.w * 0.5,
            y: text_vcenter(rect.y + rect.h * 0.5, text_size),
            text: button.label.to_owned(),
            size: text_size,
            weight: 600,
            color: ink,
            family: ShotTextFamily::Sans,
            anchor: ShotTextAnchor::Center,
        });
    }

    if let Some(badge) = &button.badge {
        let badge_text_size = look.fs(10.0).max(7.0);
        let badge_h = look.dp(16.0).max(10.0);
        let badge_w = (text_width(badge, badge_text_size) + look.dp(8.0)).max(badge_h);
        let bx = rect.x + rect.w - badge_w - look.dp(3.0);
        let by = rect.y + look.dp(3.0);
        items.push(ShotDrawItem::Rect {
            x: bx,
            y: by,
            w: badge_w,
            h: badge_h,
            radii: [badge_h * 0.5; 4],
            fill: rgba(theme.primary, 1.0),
            border: None,
        });
        items.push(ShotDrawItem::Text {
            x: bx + badge_w * 0.5,
            y: text_vcenter(by + badge_h * 0.5, badge_text_size),
            text: badge.clone(),
            size: badge_text_size,
            weight: 600,
            color: rgba(theme.on_primary, 1.0),
            family: ShotTextFamily::Mono,
            anchor: ShotTextAnchor::Center,
        });
    }
}

pub fn ellipse_points(center: Point, rx: f32, ry: f32, segments: usize) -> Vec<Point> {
    let count = segments.max(12);
    (0..=count)
        .map(|index| {
            let angle = index as f32 / count as f32 * std::f32::consts::TAU;
            Point {
                x: center.x + angle.cos() * rx,
                y: center.y + angle.sin() * ry,
            }
        })
        .collect()
}

pub fn push_annotation_preview(
    items: &mut Vec<ShotDrawItem>,
    annotation: &Annotation,
    image: Option<&FrozenImage>,
    state: &OverlayState,
    theme: &ThemePalette,
    look: &LookConfig,
    clip: &Selection,
) {
    let color = rgba(annotation.color, 1.0);
    let box_rect = annotation.box_rect();
    let is_stroke = matches!(
        annotation.tool,
        AnnotationTool::Pen | AnnotationTool::Highlighter
    );
    if !is_stroke {
        let b = annotation.bounds();
        if b.x + b.w < clip.x
            || b.y + b.h < clip.y
            || b.x > clip.x + clip.w
            || b.y > clip.y + clip.h
        {
            return;
        }
    }
    match annotation.tool {
        AnnotationTool::Move => {}
        AnnotationTool::Pen | AnnotationTool::Highlighter => {
            let points = if annotation.points.is_empty() {
                vec![annotation.start]
            } else {
                annotation.points.clone()
            };
            let alpha = if annotation.tool == AnnotationTool::Highlighter {
                0.42
            } else {
                1.0
            };
            items.push(ShotDrawItem::Polyline {
                paths: vec![points],
                width: annotation.size.max(1.0),
                color: with_alpha(color, alpha),
            });
        }
        AnnotationTool::Arrow => {
            let start = annotation.start;
            let end = annotation.end;
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            let length = dx.hypot(dy);
            if length < 0.5 {
                return;
            }
            let ux = dx / length;
            let uy = dy / length;
            let nx = -uy;
            let ny = ux;
            let head = (length * 0.6).min((14.0 * look.ui_scale).max(annotation.size * 3.4));
            let wide = head * 0.92;
            let base_x = end.x - ux * head;
            let base_y = end.y - uy * head;
            let neck_x = end.x - ux * head * 0.7;
            let neck_y = end.y - uy * head * 0.7;
            let head_path = vec![
                Point { x: end.x, y: end.y },
                Point {
                    x: base_x + nx * wide * 0.5,
                    y: base_y + ny * wide * 0.5,
                },
                Point {
                    x: base_x - nx * wide * 0.5,
                    y: base_y - ny * wide * 0.5,
                },
                Point { x: end.x, y: end.y },
            ];
            let shaft = vec![
                start,
                Point {
                    x: neck_x,
                    y: neck_y,
                },
            ];
            items.push(ShotDrawItem::Polyline {
                paths: vec![shaft, head_path],
                width: annotation.size.max(1.0),
                color,
            });
        }
        AnnotationTool::Rect => {
            if box_rect.w > 0.0 && box_rect.h > 0.0 {
                items.push(ShotDrawItem::Rect {
                    x: box_rect.x,
                    y: box_rect.y,
                    w: box_rect.w,
                    h: box_rect.h,
                    radii: [(look.dp(6.0) + annotation.size).min(box_rect.w.min(box_rect.h) * 0.5);
                        4],
                    fill: [0.0, 0.0, 0.0, 0.0],
                    border: Some((annotation.size.max(1.0), color)),
                });
            }
        }
        AnnotationTool::Oval => {
            if box_rect.w > 0.0 && box_rect.h > 0.0 {
                let center = Point {
                    x: box_rect.x + box_rect.w * 0.5,
                    y: box_rect.y + box_rect.h * 0.5,
                };
                let points = ellipse_points(center, box_rect.w * 0.5, box_rect.h * 0.5, 48);
                items.push(ShotDrawItem::Polyline {
                    paths: vec![points],
                    width: annotation.size.max(1.0),
                    color,
                });
            }
        }
        AnnotationTool::Text => {
            if !annotation.text.is_empty() {
                items.push(ShotDrawItem::Text {
                    x: annotation.start.x + 2.0,
                    y: annotation.start.y + 2.0,
                    text: annotation.text.clone(),
                    size: annotation.size.max(8.0),
                    weight: 700,
                    color,
                    family: ShotTextFamily::Sans,
                    anchor: ShotTextAnchor::Start,
                });
            }
        }
        AnnotationTool::Step => {
            let radius = annotation.size * 0.5;
            let center = annotation.start;
            let light_ink = luma_rgb(annotation.color) > 0.6;
            items.push(ShotDrawItem::Rect {
                x: center.x - radius,
                y: center.y - radius,
                w: annotation.size,
                h: annotation.size,
                radii: [radius; 4],
                fill: color,
                border: Some((
                    (annotation.size * 0.07).max(1.5),
                    if light_ink {
                        rgba([0, 0, 0], 0.35)
                    } else {
                        rgba([255, 255, 255], 0.85)
                    },
                )),
            });
            items.push(ShotDrawItem::Text {
                x: center.x,
                y: text_vcenter(center.y, annotation.size * 0.5),
                text: annotation.number.to_string(),
                size: annotation.size * 0.5,
                weight: 700,
                color: if light_ink {
                    rgba([0x1b, 0x1b, 0x1f], 1.0)
                } else {
                    rgba([255, 255, 255], 1.0)
                },
                family: ShotTextFamily::Sans,
                anchor: ShotTextAnchor::Center,
            });
        }
        AnnotationTool::Redact => {
            if box_rect.w >= 1.0 && box_rect.h >= 1.0 {
                let block = annotation.size.max(4.0);
                let cols = (box_rect.w / block).ceil().clamp(1.0, 32.0) as usize;
                let rows = (box_rect.h / block).ceil().clamp(1.0, 32.0) as usize;
                let cell_w = box_rect.w / cols as f32;
                let cell_h = box_rect.h / rows as f32;
                if let Some(image) = image {
                    let sx = image.width as f32 / state.viewport_width.max(1.0);
                    let sy = image.height as f32 / state.viewport_height.max(1.0);
                    for row in 0..rows {
                        for col in 0..cols {
                            let x = box_rect.x + col as f32 * cell_w;
                            let y = box_rect.y + row as f32 * cell_h;
                            let px0 = (x * sx).floor().max(0.0) as u32;
                            let py0 = (y * sy).floor().max(0.0) as u32;
                            let pw = ((cell_w * sx).ceil() as u32).max(1);
                            let ph = ((cell_h * sy).ceil() as u32).max(1);
                            let rgb = image
                                .average_rgb(px0, py0, pw, ph)
                                .unwrap_or(theme.surface_container_highest);
                            push_rect(
                                items,
                                x,
                                y,
                                cell_w.min(box_rect.x + box_rect.w - x),
                                cell_h.min(box_rect.y + box_rect.h - y),
                                0.0,
                                rgba(rgb, 1.0),
                            );
                        }
                    }
                } else {
                    items.push(ShotDrawItem::Rect {
                        x: box_rect.x,
                        y: box_rect.y,
                        w: box_rect.w,
                        h: box_rect.h,
                        radii: [0.0; 4],
                        fill: with_alpha(rgba(theme.surface_container_highest, 1.0), 0.9),
                        border: None,
                    });
                    for row in 0..rows {
                        for col in 0..cols {
                            if (row + col) % 2 == 0 {
                                continue;
                            }
                            let x = box_rect.x + col as f32 * cell_w;
                            let y = box_rect.y + row as f32 * cell_h;
                            push_rect(
                                items,
                                x,
                                y,
                                cell_w,
                                cell_h,
                                0.0,
                                with_alpha(rgba(theme.on_surface, 1.0), 0.12),
                            );
                        }
                    }
                }
            }
        }
    }
}
