use super::*;
use configure_system::look::LookConfig;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static TEST_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let seq = TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "bwliss-screenshot-test-{}-{}",
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn solid_image(width: u32, height: u32, color: [u8; 4]) -> FrozenImage {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&color);
    }
    FrozenImage::from_rgba(width, height, pixels).unwrap()
}

fn striped_image(width: u32, height: u32) -> FrozenImage {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[x as u8, y as u8, 7, 255]);
        }
    }
    FrozenImage::from_rgba(width, height, pixels).unwrap()
}

struct FakeCommands {
    output: Mutex<Option<CommandFailure>>,
    copy: Mutex<Option<CommandFailure>>,
    captures: Mutex<Vec<(Option<String>, PathBuf)>>,
    copies: Mutex<Vec<PathBuf>>,
    fixture: FrozenImage,
}

impl FakeCommands {
    fn new(fixture: FrozenImage) -> Self {
        Self {
            output: Mutex::new(None),
            copy: Mutex::new(None),
            captures: Mutex::new(Vec::new()),
            copies: Mutex::new(Vec::new()),
            fixture,
        }
    }
}

impl CommandRunner for FakeCommands {
    fn capture_full_output(
        &self,
        output_name: Option<&str>,
        output_path: &Path,
    ) -> Result<(), CommandFailure> {
        write_png_file(output_path, &self.fixture);
        self.captures
            .lock()
            .unwrap()
            .push((output_name.map(str::to_owned), output_path.to_path_buf()));
        match self.output.lock().unwrap().clone() {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    fn copy_png(&self, png_path: &Path) -> Result<(), CommandFailure> {
        self.copies.lock().unwrap().push(png_path.to_path_buf());
        match self.copy.lock().unwrap().clone() {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

fn write_png_file(path: &Path, image: &FrozenImage) {
    image.write_png(path).unwrap();
}

fn disk_image(width: u32, height: u32) -> FrozenImage {
    let path = env::temp_dir().join(format!(
        "bwliss-screenshot-diskfixture-{}-{}.png",
        std::process::id(),
        TEST_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    solid_image(width, height, [12, 34, 56, 255])
        .write_png(&path)
        .unwrap();
    let loaded = FrozenImage::load_png(&path).unwrap();
    let _ = fs::remove_file(&path);
    loaded
}

#[test]
fn timestamp_names_are_deterministic_and_collision_suffixed() {
    assert_eq!(format_timestamp(0), "1970-01-01_00-00-00");
    assert_eq!(
        screenshot_file_name(1_800_000_000, 1),
        "screenshot_2027-01-15_08-00-00.png"
    );
    assert_eq!(
        screenshot_file_name(1_800_000_000, 2),
        "screenshot_2027-01-15_08-00-00-2.png"
    );
}

#[test]
fn frozen_image_roundtrips_and_crops_pixels() {
    let dir = TempDir::new();
    let path = dir.path.join("freeze.png");
    let image = striped_image(4, 3);
    write_png_file(&path, &image);
    let loaded = FrozenImage::load_png(&path).unwrap();
    assert_eq!(loaded, image);

    let crop = loaded.crop(1, 1, 2, 2).unwrap();
    assert_eq!((crop.width, crop.height), (2, 2));
    assert_eq!(&crop.pixels[0..4], &[1, 1, 7, 255]);
    assert_eq!(&crop.pixels[4..8], &[2, 1, 7, 255]);
    assert_eq!(&crop.pixels[8..12], &[1, 2, 7, 255]);

    assert!(loaded.crop(3, 2, 2, 1).is_err());
    assert!(loaded.crop(0, 0, 0, 1).is_err());
    fs::write(dir.path.join("bad.png"), b"not a png").unwrap();
    assert!(FrozenImage::load_png(&dir.path.join("bad.png")).is_err());
    assert!(FrozenImage::from_rgba(1, 1, vec![0; 3]).is_err());
}

#[test]
fn save_creates_folder_and_never_overwrites_same_second() {
    let dir = TempDir::new();
    let shots = dir.path.join("Pictures/Screenshots");
    let image = solid_image(3, 2, [9, 8, 7, 255]);

    let first = save_png(&shots, 1_800_000_000, &image).unwrap();
    let second = save_png(&shots, 1_800_000_000, &image).unwrap();
    assert_eq!(
        first.file_name().unwrap(),
        "screenshot_2027-01-15_08-00-00.png"
    );
    assert_eq!(
        second.file_name().unwrap(),
        "screenshot_2027-01-15_08-00-00-2.png"
    );
    assert!(shots.is_dir());
    assert_eq!(FrozenImage::load_png(&second).unwrap(), image);
    assert_eq!(
        save_png(&shots, 1_800_000_001, &image)
            .unwrap()
            .file_name()
            .unwrap(),
        "screenshot_2027-01-15_08-00-01.png"
    );
}

#[test]
fn screenshot_dir_rejects_files_relative_paths_and_symlinks() {
    let dir = TempDir::new();
    let file = dir.path.join("not-a-dir");
    fs::write(&file, b"x").unwrap();
    assert!(ensure_screenshot_dir(&file).is_err());
    assert!(ensure_screenshot_dir(Path::new("relative/path")).is_err());
    assert!(screenshots_dir_under(Path::new("relative")).is_err());
    assert_eq!(
        screenshots_dir_under(Path::new("/home/miles")).unwrap(),
        PathBuf::from("/home/miles/Pictures/Screenshots")
    );
    #[cfg(unix)]
    {
        let link = dir.path.join("shots-link");
        std::os::unix::fs::symlink(dir.path.join("target"), &link).unwrap();
        assert!(ensure_screenshot_dir(&link).is_err());
        assert!(!dir.path.join("target").exists());
        assert!(save_png(&link, 0, &solid_image(1, 1, [0; 4])).is_err());
    }
}

#[test]
fn grim_args_are_direct_argv_without_a_shell() {
    let args = grim_args(Some("DP-1"), Path::new("/tmp/freeze.png"));
    let expected: Vec<OsString> = ["-o", "DP-1", "-l", "0", "/tmp/freeze.png"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(args, expected);
    let args = grim_args(None, Path::new("/tmp/freeze.png"));
    let expected: Vec<OsString> = ["-l", "0", "/tmp/freeze.png"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(args, expected);
    let empty = grim_args(Some(""), Path::new("/tmp/freeze.png"));
    assert!(!empty.iter().any(|arg| arg == "-o"));
    assert_eq!(
        freeze_path_in(Path::new("/run/user/1/lucid-shot"), 42),
        PathBuf::from("/run/user/1/lucid-shot/freeze-42.png")
    );
}

#[test]
fn fake_command_runner_drives_freeze_and_clipboard_without_spawning() {
    let dir = TempDir::new();
    let fixture = disk_image(5, 4);
    let fake = FakeCommands::new(fixture.clone());
    let freeze = dir.path.join("freeze.png");
    let loaded = freeze_screen(&fake, Some("HDMI-A-1"), &freeze).unwrap();
    assert_eq!(loaded, fixture);
    let captures = fake.captures.lock().unwrap();
    assert_eq!(captures.len(), 1);
    assert_eq!(captures[0].0.as_deref(), Some("HDMI-A-1"));
    assert_eq!(captures[0].1, freeze);
    drop(captures);

    let state = OverlayState::new(&freeze, 5, 4, 5.0, 4.0);
    let scratch = dir.path.join("copy.png");
    assert!(copy_selection(&loaded, &state, &fake, &scratch).unwrap());
    assert_eq!(FrozenImage::load_png(&scratch).unwrap(), fixture);
    assert_eq!(fake.copies.lock().unwrap().as_slice(), &[scratch.clone()]);

    *fake.copy.lock().unwrap() = Some(CommandFailure("wl-copy missing".into()));
    assert!(!copy_selection(&loaded, &state, &fake, &scratch).unwrap());

    // A grim failure never touches the host display and surfaces the reason.
    let failing = FakeCommands::new(fixture);
    *failing.output.lock().unwrap() = Some(CommandFailure("no output".into()));
    let err = freeze_screen(&failing, None, &dir.path.join("never.png")).unwrap_err();
    assert!(err.to_string().contains("no output"));
}

#[test]
fn drag_selection_clamps_normalizes_and_maps_to_physical_pixels() {
    let mut state = OverlayState::new("/tmp/f.png", 1920, 1080, 960.0, 540.0);
    assert_eq!(state.phase, OverlayPhase::Select);
    assert_eq!(state.ratio(), 2.0);
    assert_eq!(
        state.capture_pixels(),
        PixelRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080
        }
    );

    state.pointer_down(300.0, 150.0);
    assert_eq!(state.phase, OverlayPhase::Drag);
    state.pointer_move(100.0, 50.0);
    assert_eq!(
        state.selection,
        Selection {
            x: 100.0,
            y: 50.0,
            w: 200.0,
            h: 100.0
        }
    );
    state.pointer_up(100.0, 50.0);
    assert_eq!(state.phase, OverlayPhase::Selected);
    assert_eq!(
        state.capture_pixels(),
        PixelRect {
            x: 200,
            y: 100,
            w: 400,
            h: 200
        }
    );
    assert_eq!(
        compute_layout(&state, &LookConfig::default()).size_text,
        "400 × 200"
    );

    // Out-of-bounds drags clamp to the viewport.
    state.pointer_down(-50.0, -40.0);
    state.pointer_move(5000.0, 5000.0);
    assert_eq!(
        state.selection,
        Selection {
            x: 0.0,
            y: 0.0,
            w: 960.0,
            h: 540.0
        }
    );
    state.pointer_up(5000.0, 5000.0);
    assert_eq!(
        state.capture_pixels(),
        PixelRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080
        }
    );

    // A click / tiny drag clears the selection instead of committing it.
    state.pointer_down(10.0, 10.0);
    state.pointer_up(11.0, 11.0);
    assert_eq!(state.phase, OverlayPhase::Select);
    assert!(!state.has_selection());
    assert_eq!(state.selection_pixels(), None);
}

#[test]
fn stage_moves_and_resizes_the_saved_crop() {
    let look = LookConfig::default();
    let mut state = OverlayState::new("test.png", 1600, 1200, 800., 600.);
    state.stage_press(100., 100., &look);
    state.pointer_up(300., 250.);
    state.stage_press(200., 150., &look);
    state.pointer_up(750., 590.);
    assert_eq!(
        state.capture_pixels(),
        PixelRect {
            x: 1200,
            y: 900,
            w: 400,
            h: 300
        }
    );
    state.stage_press(600., 450., &look);
    state.pointer_up(550., 440.);
    assert_eq!(
        state.capture_pixels(),
        PixelRect {
            x: 1100,
            y: 880,
            w: 500,
            h: 320
        }
    );
    state.stage_press(675., 440., &look);
    state.pointer_move(300., 200.);
    assert_eq!(
        state.selection,
        Selection {
            x: 550.,
            y: 200.,
            w: 250.,
            h: 400.
        }
    );
    state.pointer_cancel();
    assert_eq!(state.selection.y, 440.);
}

#[test]
fn save_and_crop_use_selection_or_whole_frame() {
    let dir = TempDir::new();
    let image = striped_image(8, 6);
    let mut state = OverlayState::new("/tmp/f.png", 8, 6, 8.0, 6.0);
    let whole_path = save_selection(&image, &state, &dir.path, 0).unwrap();
    assert_eq!(FrozenImage::load_png(&whole_path).unwrap(), image);

    state.pointer_down(2.0, 1.0);
    state.pointer_up(7.0, 5.0);
    let crop = crop_selection(&image, &state).unwrap();
    assert_eq!((crop.width, crop.height), (5, 4));
    assert_eq!(&crop.pixels[0..4], &[2, 1, 7, 255]);
    let crop_path = save_selection(&image, &state, &dir.path, 0).unwrap();
    assert_eq!(FrozenImage::load_png(&crop_path).unwrap(), crop);
}

#[test]
fn toolbar_hits_keys_and_high_placement_follow_state() {
    let look = LookConfig::default();
    let mut state = OverlayState::new("/tmp/f.png", 1600, 900, 800.0, 450.0);
    assert_eq!(
        state.handle_key(OverlayKey::Escape),
        Some(ToolbarAction::Cancel)
    );
    assert_eq!(
        state.handle_key(OverlayKey::Enter),
        Some(ToolbarAction::Save)
    );
    state.pointer_down(10.0, 10.0);
    assert_eq!(state.handle_key(OverlayKey::Enter), None);
    state.pointer_up(210.0, 110.0);
    assert_eq!(
        state.handle_key(OverlayKey::Enter),
        Some(ToolbarAction::Save)
    );

    let layout = compute_layout(&state, &look);
    assert_eq!(layout.buttons.len(), 3);
    assert_eq!(layout.size_text, "400 × 200");
    let toolbar = layout.toolbar;
    assert!(toolbar.x >= 0.0 && toolbar.x + toolbar.w <= 800.0);
    assert!(toolbar.y >= 0.0 && toolbar.y + toolbar.h <= 450.0);
    for (button, expected) in layout.buttons.iter().zip(ToolbarAction::ALL) {
        assert_eq!(button.action, expected);
        assert_eq!(button.icon, expected.icon());
        assert_eq!(button.label, expected.label());
        let c = button.rect.center();
        assert_eq!(layout.hit(c.x, c.y), Some(expected));
    }
    assert_eq!(layout.hit(toolbar.x - 5.0, toolbar.y - 310.0), None);
    assert_eq!(layout.hit(0.0, 0.0), None);
    // Secondary controls must land inside their painted bar, not at the
    // origin: every mode button sits within mode_bar and hits there.
    assert!(layout.mode_bar.w > 0.0);
    assert!(!layout.mode_buttons.is_empty());
    for button in &layout.mode_buttons {
        assert!(
            button.rect.x >= layout.mode_bar.x
                && button.rect.x + button.rect.w <= layout.mode_bar.x + layout.mode_bar.w
        );
        assert!(
            button.rect.y >= layout.mode_bar.y
                && button.rect.y + button.rect.h <= layout.mode_bar.y + layout.mode_bar.h
        );
        let c = button.rect.center();
        assert_eq!(layout.hit_action(c.x, c.y), Some(button.action));
    }

    // A selection low on the display lifts the toolbar to the top when
    // there is room for it above the selection.
    state.pointer_down(40.0, 330.292);
    state.pointer_up(240.0, 420.0);
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.toolbar.y, look.dp(24.0).round());

    // Narrow viewports fall back to icon-only buttons.
    let narrow = OverlayState::new("/tmp/f.png", 320, 240, 320.0, 240.0);
    let layout = compute_layout(&narrow, &look);
    assert!(layout.buttons.iter().all(|button| !button.show_label));
    assert!(layout.toolbar.x + layout.toolbar.w <= 320.0 + 1.0);
}

#[test]
fn shot_card_sits_bottom_right_with_working_hits_and_preview_stage_dims() {
    let look = LookConfig::default();
    let theme = ThemePalette::default();
    let entry = ShotCardEntry {
        path: PathBuf::from("/tmp/shot.png"),
        saved: true,
        width: 800,
        height: 400,
        bytes: 2048,
    };
    let ui = build_shot_card_ui(&entry, &theme, &look, 1280.0, 800.0, 0.5, false, None, None);
    let card = ui.layout.card;
    assert!((card.right() - (1280.0 - 16.0)).abs() < 1.0);
    assert!((card.bottom() - (800.0 - 16.0)).abs() < 1.0);
    let markup = ui.layout.markup_button;
    assert_eq!(
        ui.hit_test(markup.cx(), markup.cy()),
        Some(ShotCardHit::Markup)
    );
    assert_eq!(
        ui.hit_test(ui.layout.close.cx(), ui.layout.close.cy()),
        Some(ShotCardHit::Close)
    );
    assert_eq!(
        ui.hit_test(ui.layout.thumb.cx(), ui.layout.thumb.cy()),
        Some(ShotCardHit::Open)
    );
    assert!(ui.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Image { source, .. } if source == "/tmp/shot.png"
    )));

    // Preview stage: dim strips surround the centred image without covering it.
    let mut state = OverlayState::new("/tmp/shot.png", 800, 400, 1280.0, 800.0);
    state.preview = true;
    state.markup = true;
    state.phase = OverlayPhase::Selected;
    state.selection = Selection {
        x: 240.0,
        y: 120.0,
        w: 800.0,
        h: 400.0,
    };
    let scene = build_overlay_scene(&state, &theme, &look);
    assert!(matches!(
        &scene.items[0],
        ShotDrawItem::Rect { x, y, w, h, fill, .. }
            if *x == 0.0 && *y == 0.0 && *w == 1280.0 && *h == 120.0 && fill[3] > 0.4
    ));
    let image_covers_interior = scene.items.iter().any(|item| match item {
        ShotDrawItem::Rect {
            x, y, w, h, fill, ..
        } if fill[3] > 0.0 => {
            let ix0 = x.max(240.0);
            let iy0 = y.max(120.0);
            let ix1 = (x + w).min(1040.0);
            let iy1 = (y + h).min(520.0);
            ix1 > ix0 + 1.0 && iy1 > iy0 + 1.0
        }
        _ => false,
    });
    assert!(
        !image_covers_interior,
        "preview scrim must not cover the captured image"
    );
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Image { x, y, w, h, .. } if *x == 240.0 && *y == 120.0 && *w == 800.0 && *h == 400.0
    )));
}

#[test]
fn scene_has_frozen_image_crosshair_frame_and_toolbar_controls() {
    let look = LookConfig::default();
    let theme = ThemePalette::default();
    // A realistic desktop width: the single pill keeps its labels here
    // (at 800px it shrinks to icon-only, covered by the geometry tests).
    let mut state = OverlayState::new("/run/lucid/freeze.png", 1600, 900, 1280.0, 720.0);

    // Select phase: pointer draws primary crosshair guides.
    state.pointer_move(123.4, 56.7);
    let scene = build_overlay_scene(&state, &theme, &look);
    assert_eq!(scene.clear[3], 1.0);
    match &scene.items[0] {
        ShotDrawItem::Image {
            x,
            y,
            w,
            h,
            source,
            alpha,
            ..
        } => {
            assert_eq!((*x, *y, *w, *h, *alpha), (0.0, 0.0, 1280.0, 720.0, 1.0));
            assert_eq!(source, "/run/lucid/freeze.png");
        }
        other => panic!("first item should be frozen frame, got {other:?}"),
    }
    let guide_color = with_alpha(rgba(theme.primary, 1.0), 0.55);
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { x, y, w, h, fill, .. }
            if *x == 123.4f32.round() && *y == 0.0 && *w == 1.0 && *h == 720.0 && *fill == guide_color
    )));
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { x, y, w, h, fill, .. }
            if *x == 0.0 && *y == 56.7f32.round() && *w == 1280.0 && *h == 1.0 && *fill == guide_color
    )));

    // Selected phase: crosshair is gone, frame + brackets + controls appear.
    state.pointer_down(100.0, 80.0);
    state.pointer_up(300.0, 200.0);
    let scene = build_overlay_scene(&state, &theme, &look);
    assert!(!scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { fill, .. } if *fill == guide_color
    )));
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { border: Some((2.0, color)), .. } if *color == rgba(theme.primary, 1.0)
    )));
    let layout = &scene.layout;
    assert_eq!(layout.size_text, "250 × 150");
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Text { text, .. } if text == "250 × 150"
    )));
    for label in ["Save", "Copy", "Cancel"] {
        assert!(scene.items.iter().any(|item| matches!(
            item,
            ShotDrawItem::Text { text, .. } if text == label
        )));
    }
    for icon in ["save", "content_copy", "close"] {
        assert!(scene.items.iter().any(|item| matches!(
            item,
            ShotDrawItem::Icon { name, .. } if name == icon
        )));
    }
    for expected in ToolbarAction::ALL {
        let button = layout
            .buttons
            .iter()
            .find(|button| button.action == expected)
            .unwrap();
        let center = button.rect.center();
        assert_eq!(scene.hit(center.x, center.y), Some(expected));
    }
}

fn assert_pill_contains_its_controls(state: &OverlayState, look: &LookConfig) {
    let layout = compute_layout(state, look);
    let pill = layout.toolbar;
    assert!(
        pill.x >= 0.0 && pill.y >= 0.0,
        "pill escapes top-left: {pill:?}"
    );
    assert!(
        pill.x + pill.w <= state.viewport_width + 1.0
            && pill.y + pill.h <= state.viewport_height + 1.0,
        "pill escapes bottom-right: {pill:?} in {}x{}",
        state.viewport_width,
        state.viewport_height
    );
    let mut rects: Vec<Rect> = Vec::new();
    rects.extend(layout.buttons.iter().map(|b| b.rect));
    rects.extend(layout.mode_buttons.iter().map(|b| b.rect));
    rects.extend(layout.editor_buttons.iter().map(|b| b.rect));
    if layout.size_chip.w > 0.0 {
        rects.push(layout.size_chip);
    }
    for rect in &rects {
        assert!(
            rect.x >= pill.x - 0.01
                && rect.y >= pill.y - 0.01
                && rect.x + rect.w <= pill.x + pill.w + 0.01
                && rect.y + rect.h <= pill.y + pill.h + 0.01,
            "control {rect:?} outside pill {pill:?}"
        );
    }
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            let (a, b) = (rects[i], rects[j]);
            let overlap_x = (a.x + a.w - b.x).min(b.x + b.w - a.x);
            let overlap_y = (a.y + a.h - b.y).min(b.y + b.h - a.y);
            assert!(
                overlap_x <= 0.01 || overlap_y <= 0.01,
                "controls overlap inside pill: {a:?} vs {b:?}"
            );
        }
    }
    if layout.fab.w > 0.0 {
        let gap = layout.fab.x - (pill.x + pill.w);
        assert!(
            (gap - look.dp(8.0)).abs() < 1.5,
            "FAB not attached to pill: gap {gap} pill {pill:?} fab {:?}",
            layout.fab
        );
        assert!(
            (layout.fab.center().y - pill.center().y).abs() < 1.0,
            "FAB not vertically centred on pill"
        );
        assert!(layout.fab.x + layout.fab.w <= state.viewport_width + 1.0);
    }
}

#[test]
fn unified_pill_never_overlaps_its_rows_at_any_scale() {
    let look = LookConfig::default();
    // Wide select, selected and marking-up stages share one pill.
    let mut wide = OverlayState::new("/tmp/f.png", 1920, 1080, 1920.0, 1080.0);
    assert_pill_contains_its_controls(&wide, &look);
    wide.pointer_down(200.0, 200.0);
    wide.pointer_up(900.0, 700.0);
    assert_pill_contains_its_controls(&wide, &look);
    wide.toggle_markup();
    assert!(wide.is_marking());
    assert_pill_contains_its_controls(&wide, &look);
    // Small laptop width: labels drop, geometry still holds.
    let mut small = OverlayState::new("/tmp/f.png", 1600, 900, 800.0, 450.0);
    small.pointer_down(100.0, 80.0);
    small.pointer_up(400.0, 300.0);
    assert_pill_contains_its_controls(&small, &look);
    small.toggle_markup();
    assert_pill_contains_its_controls(&small, &look);
    // Tiny width: everything shrinks/drops to fit the viewport.
    let tiny = OverlayState::new("/tmp/f.png", 320, 240, 320.0, 240.0);
    assert_pill_contains_its_controls(&tiny, &look);

    // Low pill rests above the dock band: bottom = vh - dockBand - 40dp.
    let band = look.dp(look.dock.icon_size) + look.dp(20.0) + look.dock_bottom_margin_px();
    let layout = compute_layout(
        &OverlayState::new("/tmp/f.png", 1920, 1080, 1920.0, 1080.0),
        &look,
    );
    let expected_bottom = 1080.0 - band - look.dp(40.0);
    assert!(
        (layout.toolbar.bottom() - expected_bottom).abs() < 1.5,
        "low pill bottom {} != expected {expected_bottom}",
        layout.toolbar.bottom()
    );
}

#[test]
fn hint_sits_opposite_the_pill_and_clear_of_the_selection() {
    let look = LookConfig::default();
    // Toast over a selection whose top the top-edge hint would cover:
    // it must move below the selection instead of sitting on it.
    let mut state = OverlayState::new("/tmp/f.png", 1920, 1080, 1920.0, 1080.0);
    state.pointer_down(600.0, 20.0);
    state.pointer_up(1000.0, 320.0);
    state.set_toast("Saved", "check_circle", false);
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.hint_text, "Saved");
    let hint = layout.hint_chip;
    assert_eq!(
        hint.h,
        look.dp(32.0).round(),
        "hint chip keeps its roomier height"
    );
    let sel = state.selection;
    let overlaps_sel = hint.x < sel.x + sel.w
        && hint.x + hint.w > sel.x
        && hint.y < sel.y + sel.h
        && hint.y + hint.h > sel.y;
    assert!(!overlaps_sel, "hint {hint:?} covers selection {sel:?}");
    assert!(hint.y >= sel.y + sel.h - 0.01);

    // Pill lifted high: the hint mirrors to the bottom dock clearance.
    let mut state = OverlayState::new("/tmp/f.png", 1920, 1080, 1920.0, 1080.0);
    state.pointer_down(200.0, 700.0);
    state.pointer_up(900.0, 1000.0);
    state.set_toast("Saved", "check_circle", false);
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.toolbar.y, look.dp(24.0).round());
    let band = look.dp(look.dock.icon_size) + look.dp(20.0) + look.dock_bottom_margin_px();
    let expected_bottom = 1080.0 - band - look.dp(40.0);
    assert!(
        (layout.hint_chip.bottom() - expected_bottom).abs() < 1.5,
        "high-pill hint bottom {} != {expected_bottom}",
        layout.hint_chip.bottom()
    );

    // No hint while marking up (Lucid), toast still shows there.
    state.toggle_markup();
    assert!(state.is_marking());
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.hint_text, "Saved");
    state.clear_toast();
    state.hint_fresh = true;
    let layout = compute_layout(&state, &look);
    assert_eq!(layout.hint_text, "", "marking-up hint must be empty");
    assert_eq!(layout.hint_chip.w, 0.0);
}

#[test]
fn hover_and_press_tint_toolbar_controls() {
    let look = LookConfig::default();
    let theme = ThemePalette::default();
    let mut state = OverlayState::new("/tmp/f.png", 1600, 900, 1280.0, 720.0);
    state.pointer_down(100.0, 80.0);
    state.pointer_up(400.0, 300.0);
    let image = solid_image(16, 16, [10, 20, 30, 255]);
    let layout = compute_layout(&state, &look);
    let save = layout
        .buttons
        .iter()
        .find(|b| b.action == ToolbarAction::Save)
        .unwrap()
        .rect;
    let colour = layout
        .mode_buttons
        .iter()
        .find(|b| b.action == OverlayAction::Mode(OverlayMode::Colour))
        .unwrap()
        .rect;
    let scene = build_overlay_scene_with_image_and_hover(
        &state,
        &image,
        &theme,
        &look,
        Some(OverlayHit::Primary(ToolbarAction::Save)),
        Some(OverlayHit::Action(OverlayAction::Mode(OverlayMode::Colour))),
    );
    let tint_at = |rect: Rect, alpha: f32| {
        scene.items.iter().any(|item| match item {
            ShotDrawItem::Rect {
                x, y, w, h, fill, ..
            } => {
                *x == rect.x
                    && *y == rect.y
                    && *w == rect.w
                    && *h == rect.h
                    && (fill[3] - alpha).abs() < 1e-4
            }
            _ => false,
        })
    };
    assert!(tint_at(save, 0.08), "hover tint on Save missing");
    assert!(tint_at(colour, 0.14), "press tint on Colour missing");
}

#[test]
fn markup_entry_defaults_to_red_pen() {
    let look = LookConfig::default();
    // Persisted/fresh defaults are the pen in red.
    let settings = CaptureSettings::default();
    assert_eq!(settings.tool, AnnotationToolSetting::Pen);
    assert_eq!(settings.ink, DEFAULT_MARKUP_INK_INDEX);
    assert_eq!(ANNOTATION_INK_TAIL[0], [0xff, 0x54, 0x49]);

    // Toggle entry (pick flow), starting from a different tool/ink choice:
    // entering markup re-defaults to pen/red.
    let mut state = OverlayState::new("/tmp/f.png", 800, 400, 800.0, 400.0);
    state.tool = AnnotationTool::Rect;
    state.ink_index = 4;
    state.select_whole();
    state.toggle_markup();
    assert!(state.is_marking());
    assert_eq!(state.tool, AnnotationTool::Pen);
    assert_eq!(state.ink_index, DEFAULT_MARKUP_INK_INDEX);
    assert_eq!(state.current_ink_rgb(), [0xff, 0x54, 0x49]);

    // The first stroke drawn is a red pen stroke.
    state.stage_press(100.0, 100.0, &look);
    state.pointer_move(150.0, 120.0);
    state.pointer_up(150.0, 120.0);
    assert_eq!(state.annotations.len(), 1);
    assert_eq!(state.annotations[0].tool, AnnotationTool::Pen);
    assert_eq!(state.annotations[0].color, [0xff, 0x54, 0x49]);

    // Switching tool/ink after entry still works and sticks for new strokes.
    state.select_tool(AnnotationTool::Arrow);
    state.select_ink(3);
    assert_eq!(state.tool, AnnotationTool::Arrow);
    assert_eq!(state.current_ink_rgb(), state.ink_palette()[3]);

    // Drag entry with markup preset (settings flow): committing the
    // selection starts marking up on pen/red again.
    state.leave_markup();
    state.markup = true;
    state.tool = AnnotationTool::Oval;
    state.ink_index = 5;
    state.pointer_down(50.0, 50.0);
    state.pointer_up(300.0, 200.0);
    assert!(state.is_marking());
    assert_eq!(state.tool, AnnotationTool::Pen);
    assert_eq!(state.current_ink_rgb(), [0xff, 0x54, 0x49]);

    // Whole-screen entry with markup preset.
    let mut whole = OverlayState::new("/tmp/f.png", 800, 400, 800.0, 400.0);
    whole.markup = true;
    whole.tool = AnnotationTool::Rect;
    whole.ink_index = 0;
    whole.select_whole();
    assert!(whole.is_marking());
    assert_eq!(whole.tool, AnnotationTool::Pen);
    assert_eq!(whole.ink_index, DEFAULT_MARKUP_INK_INDEX);

    // Preview-style entry (the shell's markup preview stage).
    let mut preview = OverlayState::new("/tmp/f.png", 800, 400, 800.0, 400.0);
    preview.tool = AnnotationTool::Text;
    preview.ink_index = 2;
    preview.enter_markup();
    preview.phase = OverlayPhase::Selected;
    preview.selection = Selection {
        x: 100.0,
        y: 80.0,
        w: 400.0,
        h: 200.0,
    };
    assert!(preview.is_marking());
    assert_eq!(preview.tool, AnnotationTool::Pen);
    assert_eq!(preview.current_ink_rgb(), [0xff, 0x54, 0x49]);
}
