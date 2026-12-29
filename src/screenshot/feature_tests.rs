use super::*;

fn white(width: u32, height: u32) -> FrozenImage {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&[255, 255, 255, 255]);
    }
    FrozenImage::from_rgba(width, height, pixels).unwrap()
}

fn striped(width: u32, height: u32) -> FrozenImage {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[(x * 3) as u8, (y * 3) as u8, 40, 255]);
        }
    }
    FrozenImage::from_rgba(width, height, pixels).unwrap()
}

fn diff_pixels(before: &FrozenImage, after: &FrozenImage) -> usize {
    before
        .pixels
        .chunks_exact(4)
        .zip(after.pixels.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count()
}

#[test]
fn modifiers_shape_selection_and_timer_countdown() {
    let mut state = OverlayState::new("/tmp/f.png", 1000, 1000, 1000.0, 1000.0);
    state.pointer_down_with_modifiers(100.0, 100.0, OverlayModifiers::shift());
    state.pointer_move_with_modifiers(300.0, 150.0, OverlayModifiers::shift());
    assert_eq!(
        state.selection,
        Selection {
            x: 100.0,
            y: 100.0,
            w: 200.0,
            h: 200.0
        }
    );
    state.pointer_up(300.0, 150.0);
    assert_eq!(state.phase, OverlayPhase::Selected);

    state.pointer_down_with_modifiers(500.0, 500.0, OverlayModifiers::alt());
    state.pointer_move_with_modifiers(560.0, 540.0, OverlayModifiers::alt());
    assert_eq!(
        state.selection,
        Selection {
            x: 440.0,
            y: 460.0,
            w: 120.0,
            h: 80.0
        }
    );
    state.pointer_up(560.0, 540.0);

    state.timer_secs = 3;
    assert_eq!(
        state.handle_key_with_modifiers(OverlayKey::Enter, OverlayModifiers::NONE),
        None
    );
    assert_eq!(state.countdown_remaining, Some(3));
    assert!(!state.tick_countdown());
    assert_eq!(state.countdown_remaining, Some(2));
    assert!(!state.tick_countdown());
    assert!(state.tick_countdown());
    assert_eq!(state.countdown_remaining, None);
    assert_eq!(
        state.handle_key_with_modifiers(OverlayKey::Enter, OverlayModifiers::NONE),
        Some(ToolbarAction::Save)
    );
    assert_eq!(state.cycle_timer(), 5);
    assert_eq!(state.cycle_timer(), 10);
    assert_eq!(state.cycle_timer(), 0);
}

#[test]
fn colour_sampling_formats_palette_and_loupe() {
    let image = striped(8, 4);
    let mut state = OverlayState::new("/tmp/f.png", 8, 4, 8.0, 4.0);
    state.pointer_move(3.2, 1.7);
    let sample = state.sample_pointer(&image, true).unwrap();
    assert_eq!(sample.rgb, [9, 3, 40]);
    assert_eq!(sample.hex, "#090328");
    assert_eq!(sample.value, "#090328");
    assert_eq!(
        format_colour([58, 123, 213], OverlayColourFormat::Rgb),
        "rgb(58, 123, 213)"
    );
    assert!(format_colour([58, 123, 213], OverlayColourFormat::Hsl).starts_with("hsl("));
    state.sample_pointer(&image, true).unwrap();
    assert_eq!(state.palette.len(), 1);
    state.palette.push(ColourSample {
        rgb: [1, 2, 3],
        hex: "#010203".into(),
        value: "rgb(1, 2, 3)".into(),
    });
    assert_eq!(state.palette_text(), "#090328\nrgb(1, 2, 3)");

    state.set_mode(OverlayMode::Colour);
    state.colour_format = OverlayColourFormat::Rgb;
    state.pointer_move(3.2, 1.7);
    let theme = ThemePalette::default();
    let look = LookConfig::default();
    let scene = build_overlay_scene_with_image(&state, &image, &theme, &look);
    let loupe = scene
        .layout
        .loupe
        .clone()
        .expect("colour mode always shows loupe");
    assert!(loupe.centred);
    assert_eq!(loupe.label, "rgb(9, 3, 40)");
    assert_eq!(loupe.sample, Some([9, 3, 40]));
    assert!(loupe.lens.x >= 0.0 && loupe.lens.y >= 0.0);
    assert!(loupe.canvas.x > loupe.lens.x && loupe.canvas.y > loupe.lens.y);
    assert!(loupe.canvas.x + loupe.canvas.w < loupe.lens.x + loupe.lens.w);
    assert!(loupe.canvas.y + loupe.canvas.h < loupe.lens.y + loupe.lens.h);
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { x, y, w, h, fill, .. }
            if *fill == rgba([9, 3, 40], 1.0)
                && *x >= loupe.canvas.x && *x + *w <= loupe.canvas.x + loupe.canvas.w + 0.001
                && *y >= loupe.canvas.y && *y + *h <= loupe.canvas.y + loupe.canvas.h + 0.001
    )));
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Text { text, .. } if text == "rgb(9, 3, 40)"
    )));
}

#[test]
fn annotations_compose_into_saved_copy_and_undo_redo_work() {
    let image = white(100, 100);
    let look = LookConfig::default();
    let mut state = OverlayState::new("/tmp/f.png", 100, 100, 100.0, 100.0);
    state.select_whole();
    state.toggle_markup();
    assert!(state.is_marking());
    state.select_tool(AnnotationTool::Rect);
    state.stage_press(20.0, 20.0, &look);
    state.pointer_move(60.0, 50.0);
    state.pointer_up(60.0, 50.0);
    assert_eq!(state.annotations.len(), 1);
    let composed = crop_selection(&image, &state).unwrap();
    assert_ne!(composed.pixel_at(40, 20), Some([255, 255, 255, 255]));
    assert_eq!(composed.pixel_at(40, 35), Some([255, 255, 255, 255]));

    state.undo_annotation();
    assert!(state.annotations.is_empty());
    assert_eq!(state.redo_annotations.len(), 1);
    state.redo_annotation();
    assert_eq!(state.annotations.len(), 1);

    let base = striped(100, 100);
    let mut annotated = OverlayState::new("/tmp/f.png", 100, 100, 100.0, 100.0);
    annotated.select_whole();
    annotated.annotations = vec![
        Annotation {
            tool: AnnotationTool::Pen,
            color: [255, 0, 0],
            size: 6.0,
            start: Point { x: 10.0, y: 80.0 },
            end: Point { x: 90.0, y: 80.0 },
            points: vec![Point { x: 10.0, y: 80.0 }, Point { x: 90.0, y: 80.0 }],
            text: String::new(),
            number: 0,
            centered: false,
        },
        Annotation::segment(
            AnnotationTool::Arrow,
            [0, 0, 255],
            4.0,
            Point { x: 10.0, y: 10.0 },
            Point { x: 50.0, y: 10.0 },
        ),
        Annotation::segment(
            AnnotationTool::Oval,
            [0, 255, 0],
            4.0,
            Point { x: 50.0, y: 50.0 },
            Point { x: 90.0, y: 80.0 },
        ),
        Annotation::step([0, 0, 0], 24.0, Point { x: 20.0, y: 40.0 }, 1),
        Annotation::text_note([0, 0, 255], 24.0, Point { x: 10.0, y: 45.0 }, "Hi"),
    ];
    let out = compose_annotations(&base, &annotated).unwrap();
    assert!(diff_pixels(&base, &out) > 50);

    let mut redact = OverlayState::new("/tmp/f.png", 100, 100, 100.0, 100.0);
    redact.select_whole();
    redact.annotations.push(Annotation::segment(
        AnnotationTool::Redact,
        [0, 0, 0],
        8.0,
        Point { x: 20.0, y: 20.0 },
        Point { x: 60.0, y: 60.0 },
    ));
    let pixelated = compose_annotations(&base, &redact).unwrap();
    assert_eq!(pixelated.rgb_at(20, 20), pixelated.rgb_at(27, 27));
    assert_ne!(pixelated.rgb_at(20, 20), base.rgb_at(20, 20));
    assert_eq!(pixelated.rgb_at(80, 80), base.rgb_at(80, 80));
}

#[test]
fn text_input_mode_uses_overlay_keys() {
    let look = LookConfig::default();
    let mut state = OverlayState::new("/tmp/f.png", 100, 100, 100.0, 100.0);
    state.select_whole();
    state.markup = true;
    state.select_tool(AnnotationTool::Text);
    state.stage_press(10.0, 10.0, &look);
    assert!(state.text_input.is_some());
    state.handle_key_with_modifiers(OverlayKey::Char('H'), OverlayModifiers::NONE);
    state.handle_key_with_modifiers(OverlayKey::Char('i'), OverlayModifiers::NONE);
    assert_eq!(state.text_input.as_ref().unwrap().text, "Hi");
    state.handle_key_with_modifiers(OverlayKey::Enter, OverlayModifiers::NONE);
    assert!(state.text_input.is_none());
    assert_eq!(state.annotations.len(), 1);
    assert_eq!(state.annotations[0].text, "Hi");

    state.stage_press(30.0, 30.0, &look);
    state.handle_key_with_modifiers(OverlayKey::Char('X'), OverlayModifiers::NONE);
    state.handle_key_with_modifiers(OverlayKey::Escape, OverlayModifiers::NONE);
    assert!(state.text_input.is_none());
    assert_eq!(state.annotations.len(), 1);
}

#[test]
fn window_and_monitor_parsers_and_targeting_geometry() {
    let monitors = parse_capture_monitors(
        r#"{"monitors":[{"name":"DP-1","x":1920,"y":0,"width":1920,"height":1080,"scale":1.5,"focused":true}]}"#,
    )
    .unwrap();
    assert_eq!(monitors.len(), 1);
    assert_eq!(monitors[0].name, "DP-1");
    assert!(monitors[0].focused);
    assert!(parse_capture_monitors("not json").is_err());

    let windows = parse_capture_windows(
        r#"{"clients":[
            {"id":1,"title":"Editor","app_id":"code","x":2000,"y":100,"width":800,"height":600,"focused":true},
            {"id":2,"title":"Hidden","x":0,"y":0,"width":100,"height":100,"minimized":true},
            {"id":3,"title":"Float","class":"calc","x":2100,"y":200,"width":300,"height":200,"floating":true}
        ]}"#,
        Some(&monitors[0]),
    )
    .unwrap();
    assert_eq!(windows.len(), 2);
    let editor = windows.iter().find(|window| window.id == 1).unwrap();
    assert_eq!((editor.x, editor.y), (80.0, 100.0));
    assert_eq!(editor.caption(), "Editor");
    let float = windows.iter().find(|window| window.id == 3).unwrap();
    assert_eq!(float.class, "calc");
    assert_eq!((float.x, float.y), (180.0, 200.0));
    assert_eq!(windows[0].id, 3);
    assert!(parse_capture_windows("{}", None).is_err());

    let mut state = OverlayState::new("/tmp/f.png", 1920, 1080, 1920.0, 1080.0);
    state.set_windows(windows);
    state.pointer_down(100.0, 100.0);
    state.pointer_up(100.0, 100.0);
    assert_eq!(state.phase, OverlayPhase::Selected);
    assert_eq!(
        state.selection,
        Selection {
            x: 80.0,
            y: 100.0,
            w: 800.0,
            h: 600.0
        }
    );
    assert_eq!(
        state.selection_window().map(CaptureWindow::caption),
        Some("Editor")
    );
    assert_eq!(
        capture_geometry_arg(
            &monitors[0],
            Rect {
                x: 10.0,
                y: 20.0,
                w: 101.0,
                h: 51.0
            }
        ),
        "1930,20 100x50"
    );
    assert_eq!(
        recording_geometry_arg(
            (1920.0, 0.0),
            Rect {
                x: 10.0,
                y: 20.0,
                w: 101.0,
                h: 51.0
            }
        ),
        "1930,20 100x50"
    );
}

#[test]
fn ocr_tsv_reflows_wrapped_paragraphs_and_keeps_lists() {
    let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t10\t10\t60\t20\t95\tThis\n\
5\t1\t1\t1\t1\t2\t75\t10\t60\t20\t95\tline\n";
    let words = parse_tesseract_tsv(tsv);
    assert_eq!(words.len(), 2);
    assert_eq!(words[0].text, "This");
    assert_eq!(reflow_ocr_words(&words), "This line");

    let list_tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t10\t10\t80\t20\t95\tItems\n\
5\t1\t1\t1\t2\t1\t10\t36\t20\t20\t95\t•\n\
5\t1\t1\t1\t2\t2\t40\t36\t80\t20\t95\tfirst\n\
5\t1\t1\t1\t3\t1\t10\t62\t20\t20\t95\t•\n\
5\t1\t1\t1\t3\t2\t40\t62\t90\t20\t95\tsecond\n";
    let list_words = parse_tesseract_tsv(list_tsv);
    let text = reflow_ocr_words(&list_words);
    assert!(text.contains("• first") && text.contains("• second"));
    assert!(text.contains('\n'));

    let result = extract_text(&white(2, 2), "eng");
    assert!(matches!(
        result.status,
        OcrStatus::Ok | OcrStatus::Empty | OcrStatus::NoTool | OcrStatus::Fail
    ));
    assert_eq!(OcrStatus::NoTool.as_str(), "notool");
}

#[test]
fn pin_board_geometry_persistence_and_scene() {
    let mut board = PinBoard::new();
    let first = board
        .add("/tmp/a.png", "DP-1", 5.0, 5.0, 120.0, 80.0)
        .unwrap();
    for index in 0..8 {
        board
            .add(
                format!("/tmp/{index}.png"),
                "DP-1",
                10.0 * index as f32,
                10.0,
                50.0,
                50.0,
            )
            .unwrap();
    }
    assert_eq!(board.len(), MAX_PINS);
    assert!(board.pin(first).is_none());
    assert!(board.pin_at("DP-1", 15.0, 15.0).is_some());
    let id = board.pins.last().unwrap().id;
    let before = board.pin(id).unwrap().clone();
    assert!(board.zoom_at(id, 2.0, 10.0, 10.0));
    let after = board.pin(id).unwrap();
    assert!((before.x + 10.0 * before.zoom - (after.x + 10.0 * after.zoom)).abs() < 0.51);
    assert!((after.zoom - before.zoom * 2.0).abs() < 1e-4);
    assert!(board.adjust_opacity(id, -5.0));
    assert_eq!(board.pin(id).unwrap().opacity, 0.2);
    assert_eq!(
        board.pin(id).unwrap().size_chip_text().contains("opaque"),
        true
    );
    let json = board.to_json();
    assert_eq!(PinBoard::from_json(&json), board);
    let items = build_pin_board_scene(
        &board,
        "DP-1",
        &ThemePalette::default(),
        &LookConfig::default(),
    );
    assert!(items
        .iter()
        .any(|item| matches!(item, ShotDrawItem::Image { .. })));
    let (chip, chip_items) = build_pin_size_chip(
        board.pin(id).unwrap(),
        &ThemePalette::default(),
        &LookConfig::default(),
    );
    assert!(chip.w > 0.0 && !chip_items.is_empty());
}

#[test]
fn recording_state_hud_args_and_drop_cleanup() {
    let options = RecordingOptions {
        output: Some("DP-1".into()),
        region: Some(Rect {
            x: 10.0,
            y: 20.0,
            w: 101.0,
            h: 51.0,
        }),
        mic: false,
        system: true,
        countdown: 3,
        fps: 30,
        encoder: RecordingEncoder::Software,
    };
    let args = recording_args(
        Path::new("/tmp/out.mp4"),
        &options,
        (1920.0, 0.0),
        Some("/dev/dri/renderD128"),
    );
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "wf-recorder",
            "-y",
            "-f",
            "/tmp/out.mp4",
            "-o",
            "DP-1",
            "-g",
            "1930,20 100x50",
            "-c",
            "libx264",
            "-x",
            "yuv420p",
            "-p",
            "preset=veryfast",
            "-p",
            "crf=21",
            "-r",
            "30"
        ]
    );
    let hardware = RecordingOptions {
        encoder: RecordingEncoder::Hardware,
        fps: 0,
        ..options.clone()
    };
    let args: Vec<String> = recording_args(
        Path::new("/tmp/out.mp4"),
        &hardware,
        (0.0, 0.0),
        Some("/dev/dri/renderD128"),
    )
    .into_iter()
    .map(|arg| arg.to_string_lossy().into_owned())
    .collect();
    assert!(args.windows(2).any(|pair| pair == ["-c", "h264_vaapi"]));
    assert!(!args.iter().any(|arg| arg == "-r"));
    assert_eq!(recording_clock(65), "1:05");
    assert_eq!(recording_clock(3661), "1:01:01");
    assert_eq!(
        recording_file_name(0, 1),
        "recording_1970-01-01_00-00-00.mp4"
    );
    assert_eq!(
        recording_file_name(0, 2),
        "recording_1970-01-01_00-00-00-2.mp4"
    );

    let mut controller = RecordingController::new();
    assert!(controller.arm(options.clone()));
    assert_eq!(controller.state, RecorderState::Countdown);
    assert!(!controller.tick_countdown());
    assert_eq!(controller.countdown, 2);
    controller.cancel();
    assert_eq!(controller.state, RecorderState::Idle);
    assert!(controller.arm(RecordingOptions {
        countdown: 0,
        ..options.clone()
    }));
    assert!(controller.tick_countdown());
    assert!(controller.stop());
    assert_eq!(controller.state, RecorderState::Idle);

    let theme = ThemePalette::default();
    let look = LookConfig::default();
    controller.state = RecorderState::Countdown;
    controller.countdown = 3;
    let hud = compute_recording_hud_layout(&controller, 1920.0, 1080.0, &look, 80.0);
    assert!(hud.countdown.is_some());
    assert!(
        hud.hit(
            hud.countdown.unwrap().center().x,
            hud.countdown.unwrap().center().y
        ) == Some(RecordingAction::CancelCountdown)
    );
    controller.state = RecorderState::Recording;
    controller.options = options;
    controller.seconds = 65;
    let hud_scene = build_recording_hud_scene(&controller, 1920.0, 1080.0, &theme, &look, 80.0);
    assert!(hud_scene.layout.pill.w > 0.0);
    assert!(hud_scene
        .layout
        .buttons
        .iter()
        .any(|b| b.action == RecordingAction::Stop));
    let stop = hud_scene
        .layout
        .buttons
        .iter()
        .find(|b| b.action == RecordingAction::Stop)
        .unwrap();
    assert_eq!(
        hud_scene
            .layout
            .hit(stop.rect.center().x, stop.rect.center().y),
        Some(RecordingAction::Stop)
    );
    assert!(!hud_scene.items.is_empty());
    assert_eq!(
        recording_indicator_label(&controller).as_deref(),
        Some("1:05")
    );
    assert!(!build_recording_indicator_scene(&controller, &theme, &look).is_empty());
    assert!(recording_indicator_width(&controller, &look) > 0.0);

    let mut child_controller = RecordingController::new();
    let child = Command::new("sleep").arg("30").spawn().unwrap();
    let pid = child.id();
    child_controller.child_pid = Some(pid);
    child_controller.child = Some(child);
    drop(child_controller);
    let alive = Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    assert!(!alive);
}

fn drag(state: &mut OverlayState) -> Option<ToolbarAction> {
    let look = LookConfig::default();
    state.stage_press_with_modifiers(20.0, 20.0, OverlayModifiers::NONE, &look);
    state.stage_release_with_modifiers(120.0, 90.0, OverlayModifiers::NONE)
}

#[test]
fn choosing_an_area_takes_the_screenshot() {
    let new = || OverlayState::new("/tmp/f.png", 400, 300, 400.0, 300.0);
    let look = LookConfig::default();
    let click = |state: &mut OverlayState| {
        state.stage_press_with_modifiers(50.0, 50.0, OverlayModifiers::NONE, &look);
        state.stage_release_with_modifiers(50.0, 50.0, OverlayModifiers::NONE)
    };

    let mut state = new();
    assert_eq!(drag(&mut state), Some(ToolbarAction::Save));
    assert!(state.has_selection());

    // A click on nothing chooses nothing; a click on a window takes the window.
    let mut state = new();
    assert_eq!(click(&mut state), None);
    state.set_windows(vec![CaptureWindow {
        id: 1,
        x: 10.0,
        y: 10.0,
        width: 200.0,
        height: 150.0,
        ..CaptureWindow::default()
    }]);
    assert_eq!(click(&mut state), Some(ToolbarAction::Save));

    // A release without its press, as when the overlay opens mid-click.
    assert_eq!(
        new().stage_release_with_modifiers(50.0, 50.0, OverlayModifiers::NONE),
        None
    );
}

#[test]
fn choosing_an_area_waits_for_the_timer_markup_and_other_modes() {
    let new = || OverlayState::new("/tmp/f.png", 400, 300, 400.0, 300.0);

    let mut state = new();
    state.set_timer_secs(3);
    assert_eq!(drag(&mut state), None);
    assert_eq!(state.countdown_remaining, Some(3));

    let mut state = new();
    state.enter_markup();
    assert_eq!(drag(&mut state), None);
    assert!(state.is_marking());

    for mode in [OverlayMode::Record, OverlayMode::Text] {
        let mut state = new();
        state.set_mode(mode);
        assert_eq!(drag(&mut state), None, "{mode:?}");
        assert!(state.has_selection());
    }
}

#[test]
fn capture_settings_schema_and_state_application() {
    let mut settings = CaptureSettings::from_prefs_json(
        br#"{
            "shotPreview":"notify",
            "shotPreviewSeconds":99,
            "shotSaveFile":false,
            "shotAutoCopy":false,
            "shotFolder":"~/Shots",
            "shotRoundWindows":false,
            "shotLoupe":false,
            "shotOcrLang":"eng+deu",
            "recordFolder":"/tmp/rec",
            "recordCountdown":5,
            "recordFps":60,
            "recordEncoder":"hardware",
            "mic":true,
            "system":false
        }"#,
    );
    assert_eq!(settings.shot_preview, CapturePreview::Notification);
    assert_eq!(settings.shot_preview_seconds, 20);
    assert!(!settings.shot_save_file);
    assert!(!settings.shot_auto_copy);
    assert!(CaptureSettings::from_prefs_json(b"{}").shot_auto_copy);
    assert!(!settings.shot_loupe);
    assert_eq!(settings.record_countdown, 5);
    assert_eq!(settings.record_fps, 60);
    assert_eq!(settings.record_encoder, RecordingEncoder::Hardware);
    assert!(settings.mic && !settings.system);
    assert_eq!(
        settings.ocr_languages(),
        vec!["eng".to_owned(), "deu".to_owned()]
    );
    let home = Path::new("/home/miles");
    assert_eq!(
        settings.shot_folder_for(home),
        PathBuf::from("/home/miles/Shots")
    );
    assert_eq!(settings.record_folder_for(home), PathBuf::from("/tmp/rec"));
    settings.shot_folder.clear();
    settings.record_folder.clear();
    assert_eq!(
        settings.shot_folder_for(home),
        PathBuf::from("/home/miles/Pictures/Screenshots")
    );
    assert_eq!(
        settings.record_folder_for(home),
        PathBuf::from("/home/miles/Videos")
    );
    settings.validate();
    let json = settings.to_json();
    assert_eq!(CaptureSettings::from_json(&json), settings);

    let mut state = OverlayState::new("/tmp/f.png", 100, 100, 100.0, 100.0);
    state.apply_settings(&settings);
    assert!(!state.loupe_enabled);
    assert_eq!(state.record_countdown, 5);
    assert_eq!(state.record_fps, 60);
    assert_eq!(state.record_encoder, RecordingEncoder::Hardware);
    assert!(state.mic && !state.system);
    let options = state.recording_options(Some("DP-1".into()), None);
    assert_eq!(options.encoder, RecordingEncoder::Hardware);
    assert_eq!(options.fps, 60);
    assert!(options.mic && !options.system);

    let schema = capture_settings_schema();
    for key in CAPTURE_SETTINGS_KEYS {
        assert!(
            schema.iter().any(|entry| entry.key == *key),
            "missing {key}"
        );
    }
    assert!(schema
        .iter()
        .any(|entry| entry.kind == CaptureSettingKind::Chips));
    assert_eq!(CapturePreview::Card.key(), "preview");
}

#[test]
fn capture_settings_read_float_and_string_numbers() {

    let settings = CaptureSettings::from_prefs_json(
        br#"{
            "shotPreviewSeconds": 12.0,
            "recordCountdown": 5.0,
            "recordFps": 60.0,
            "recordEncoder": "software"
        }"#,
    );
    assert_eq!(settings.shot_preview_seconds, 12);
    assert_eq!(settings.record_countdown, 5);
    assert_eq!(settings.record_fps, 60);
    assert_eq!(settings.record_encoder, RecordingEncoder::Software);

    let settings =
        CaptureSettings::from_prefs_json(br#"{"shotPreviewSeconds": "8", "recordFps": "30"}"#);
    assert_eq!(settings.shot_preview_seconds, 8);
    assert_eq!(settings.record_fps, 30);

    let settings = CaptureSettings::from_prefs_json(br#"{"recordFps": 36}"#);
    assert_eq!(settings.record_fps, 30);
    let settings = CaptureSettings::from_prefs_json(br#"{"recordFps": 120}"#);
    assert_eq!(settings.record_fps, 60);
}

#[test]
fn capture_settings_fall_back_to_legacy_keys_without_shadowing_canonical() {
    let settings = CaptureSettings::from_prefs_json(
        br#"{
            "captureSave": false,
            "captureToastSeconds": 9.0,
            "captureMagnifier": false,
            "captureEncoder": "vaapi"
        }"#,
    );
    assert!(!settings.shot_save_file);
    assert_eq!(settings.shot_preview_seconds, 9);
    assert!(!settings.shot_loupe);
    assert_eq!(settings.record_encoder, RecordingEncoder::Hardware);

    let settings = CaptureSettings::from_prefs_json(
        br#"{
            "shotSaveFile": true,
            "captureSave": false,
            "shotLoupe": true,
            "captureMagnifier": false,
            "recordEncoder": "software",
            "captureEncoder": "vaapi"
        }"#,
    );
    assert!(settings.shot_save_file);
    assert!(settings.shot_loupe);
    assert_eq!(settings.record_encoder, RecordingEncoder::Software);
}

#[test]
fn active_toolbar_icons_morph_fill_axis_with_reduced_snap() {
    let theme = ThemePalette::default();
    let look = LookConfig::default();
    let icon_fill = |state: &OverlayState, glyph: &str| -> f32 {
        let scene = build_overlay_scene(state, &theme, &look);
        scene
            .items
            .iter()
            .find_map(|item| match item {
                ShotDrawItem::Icon { name, fill, .. } if name == glyph => Some(*fill),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{glyph} icon missing"))
    };

    let mut state = OverlayState::new("/tmp/f.png", 1600, 900, 1280.0, 720.0);
    assert_eq!(icon_fill(&state, "colorize"), 0.0);
    state.set_mode(OverlayMode::Colour);
    state.advance_icon_fills(0.0, &look, false);
    assert_eq!(icon_fill(&state, "colorize"), 0.0);
    state.advance_icon_fills(0.05, &look, false);
    let mid = icon_fill(&state, "colorize");
    assert!(mid > 0.0 && mid < 1.0, "mid mode fill {mid}");
    state.advance_icon_fills(0.6, &look, false);
    assert_eq!(icon_fill(&state, "colorize"), 1.0);
    assert_eq!(icon_fill(&state, "screenshot_region"), 0.0);

    state.set_mode(OverlayMode::Screenshot);
    state.advance_icon_fills(0.0, &look, true);
    assert_eq!(icon_fill(&state, "screenshot_region"), 1.0);
    assert_eq!(icon_fill(&state, "colorize"), 0.0);

    let mut edit = OverlayState::new("/tmp/f.png", 1600, 900, 1280.0, 720.0);
    edit.pointer_down(20.0, 20.0);
    edit.pointer_up(220.0, 140.0);
    edit.toggle_markup();
    assert!(edit.is_marking());
    edit.snap_icon_fills();
    assert_eq!(icon_fill(&edit, "draw"), 1.0);
    assert_eq!(icon_fill(&edit, "arrow_outward"), 0.0);
    edit.select_tool(AnnotationTool::Arrow);
    edit.advance_icon_fills(0.0, &look, false);
    assert_eq!(icon_fill(&edit, "draw"), 1.0);
    assert_eq!(icon_fill(&edit, "arrow_outward"), 0.0);
    edit.advance_icon_fills(0.05, &look, false);
    let draw = icon_fill(&edit, "draw");
    let arrow = icon_fill(&edit, "arrow_outward");
    assert!(draw > 0.0 && draw < 1.0, "old tool fill {draw}");
    assert!(arrow > 0.0 && arrow < 1.0, "new tool fill {arrow}");
    edit.advance_icon_fills(0.6, &look, false);
    assert_eq!(icon_fill(&edit, "draw"), 0.0);
    assert_eq!(icon_fill(&edit, "arrow_outward"), 1.0);

    edit.select_tool(AnnotationTool::Rect);
    edit.advance_icon_fills(0.0, &look, true);
    assert_eq!(icon_fill(&edit, "arrow_outward"), 0.0);
    assert_eq!(icon_fill(&edit, "rectangle"), 1.0);
}

#[test]
fn preview_scene_has_extra_controls_hints_editor_and_toasts() {
    let theme = ThemePalette::default();
    let look = LookConfig::default();

    let mut state = OverlayState::new("/tmp/f.png", 1600, 900, 1280.0, 720.0);
    state.pointer_move(100.0, 100.0);
    let layout = compute_layout(&state, &look);
    assert!(!layout.mode_buttons.is_empty());
    let colour = layout
        .mode_buttons
        .iter()
        .find(|button| button.action == OverlayAction::Mode(OverlayMode::Colour))
        .unwrap();
    assert_eq!(
        layout.hit_action(colour.rect.center().x, colour.rect.center().y),
        Some(OverlayAction::Mode(OverlayMode::Colour))
    );
    assert_eq!(
        layout.hit_full(colour.rect.center().x, colour.rect.center().y),
        Some(OverlayHit::Action(OverlayAction::Mode(OverlayMode::Colour)))
    );
    assert!(layout.hint_text.contains("Drag to select"));
    assert_eq!(
        state.handle_action(OverlayAction::Mode(OverlayMode::Colour), &look),
        None
    );
    assert_eq!(state.mode, OverlayMode::Colour);
    state.set_mode(OverlayMode::Screenshot);

    state.pointer_down(20.0, 20.0);
    state.pointer_up(220.0, 140.0);
    state.toggle_markup();
    state.select_tool(AnnotationTool::Pen);
    let layout = compute_layout(&state, &look);
    assert!(layout.mode_buttons.is_empty());
    assert!(!layout.editor_buttons.is_empty());
    assert!(layout
        .editor_buttons
        .iter()
        .any(|button| button.action == OverlayAction::Tool(AnnotationTool::Pen) && button.active));
    assert_eq!(
        state.handle_action(OverlayAction::ToggleStyles, &look),
        None
    );
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.style_buttons.len(), 10);
    assert!(
        layout.hit_action(
            layout.style_buttons[0].rect.center().x,
            layout.style_buttons[0].rect.center().y
        ) == Some(OverlayAction::SelectInk(0))
    );

    let fab = layout.fab_button.as_ref().unwrap();
    assert_eq!(
        layout.hit_action(fab.rect.center().x, fab.rect.center().y),
        Some(OverlayAction::Confirm)
    );
    assert_eq!(
        state.handle_action(OverlayAction::Confirm, &look),
        Some(ToolbarAction::Save)
    );
    state.set_toast("Saved screenshot", "check_circle", false);
    let scene = build_overlay_scene(&state, &theme, &look);
    assert!(scene.layout.hint_is_toast);
    assert_eq!(scene.layout.hint_text, "Saved screenshot");
    assert!(scene.layout.style_buttons.len() == 10);

    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Icon { name, .. } if name == "draw"
    )));
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Text { text, .. } if text == "Saved screenshot"
    )));

    state.timer_secs = 3;
    state.start_countdown();
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.countdown_text.as_deref(), Some("3"));
    assert!(layout.countdown_badge.is_some());
}

#[test]
fn preview_markup_maps_annotations_onto_full_image_without_cropping() {
    let base = FrozenImage::from_rgba(400, 200, vec![0x20, 0x20, 0x20, 0xff].repeat(400 * 200))
        .unwrap();
    let mut state = OverlayState::new("/tmp/preview.png", 400, 200, 1000.0, 600.0);
    state.preview = true;
    state.enter_markup();
    state.phase = OverlayPhase::Selected;
    // Centered 800x400 display box inside 1000x600 viewport => 2x logical-to-image scale.
    state.selection = Selection {
        x: 100.0,
        y: 100.0,
        w: 800.0,
        h: 400.0,
    };
    assert_eq!(
        state.capture_pixels(),
        PixelRect {
            x: 0,
            y: 0,
            w: 400,
            h: 200,
        }
    );
    // Point at center of the preview box (500, 300) must land at image center (200, 100).
    let mut stroke = Annotation::stroke(AnnotationTool::Pen, [0xff, 0x00, 0x00], 6.0, Point { x: 500.0, y: 300.0 });
    stroke.points.push(Point { x: 540.0, y: 300.0 });
    state.add_annotation(stroke);
    let out = compose_annotations(&base, &state).unwrap();
    assert_eq!((out.width, out.height), (400, 200));
    let px = out.rgb_at(205, 100).unwrap();
    assert!(px[0] > 200 && px[1] < 40 && px[2] < 40, "expected red stroke at image center, got {px:?}");
    let untouched = out.rgb_at(25, 25).unwrap();
    assert_eq!(untouched, [0x20, 0x20, 0x20]);
}
