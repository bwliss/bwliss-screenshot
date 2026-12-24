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

    // Preview stage: dim first, then the centred image at the selection.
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
        ShotDrawItem::Rect { fill, .. } if (fill[3] - 0.45).abs() < 1e-3
    ));
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Image { x, y, w, h, .. } if *x == 240.0 && *y == 120.0 && *w == 800.0 && *h == 400.0
    )));
}

#[test]
fn scene_has_frozen_image_crosshair_frame_and_toolbar_controls() {
    let look = LookConfig::default();
    let theme = ThemePalette::default();
    let mut state = OverlayState::new("/run/lucid/freeze.png", 1600, 900, 800.0, 450.0);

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
            assert_eq!((*x, *y, *w, *h, *alpha), (0.0, 0.0, 800.0, 450.0, 1.0));
            assert_eq!(source, "/run/lucid/freeze.png");
        }
        other => panic!("first item should be frozen frame, got {other:?}"),
    }
    let guide_color = with_alpha(rgba(theme.primary, 1.0), 0.55);
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { x, y, w, h, fill, .. }
            if *x == 123.4f32.round() && *y == 0.0 && *w == 1.0 && *h == 450.0 && *fill == guide_color
    )));
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Rect { x, y, w, h, fill, .. }
            if *x == 0.0 && *y == 56.7f32.round() && *w == 800.0 && *h == 1.0 && *fill == guide_color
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
    assert_eq!(layout.size_text, "400 × 240");
    assert!(scene.items.iter().any(|item| matches!(
        item,
        ShotDrawItem::Text { text, .. } if text == "400 × 240"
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
