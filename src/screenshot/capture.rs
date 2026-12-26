// SPDX-License-Identifier: BSD-3-Clause
//! Capture primitives: frozen frames, command runners and PNG saving.

use super::*;

// ---------------------------------------------------------------------------
// Frozen frame
// ---------------------------------------------------------------------------

/// An RGB8/RGBA8 frozen output held in memory so saving and clipboard copies
/// are in-process crops rather than another screen grab or ImageMagick pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenImage {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha RGBA8, row-major, exactly `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl FrozenImage {
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, ScreenshotError> {
        if width == 0 || height == 0 {
            return Err(ScreenshotError::new("image dimensions must be non-zero"));
        }
        if width > MAX_FROZEN_DIMENSION || height > MAX_FROZEN_DIMENSION {
            return Err(ScreenshotError::new(format!(
                "image dimensions {width}x{height} exceed {MAX_FROZEN_DIMENSION}"
            )));
        }
        let count = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| ScreenshotError::new("image dimensions overflow"))?;
        if count > MAX_FROZEN_PIXELS {
            return Err(ScreenshotError::new(format!(
                "image pixel count {count} exceeds {MAX_FROZEN_PIXELS}"
            )));
        }
        let expected = count
            .checked_mul(4)
            .ok_or_else(|| ScreenshotError::new("image byte length overflow"))?;
        if pixels.len() as u64 != expected {
            return Err(ScreenshotError::new(format!(
                "RGBA buffer has {} bytes, expected {expected}",
                pixels.len()
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Decodes a PNG from disk, converting it to RGBA8 with bounded limits.
    pub fn load_png(path: &Path) -> Result<Self, ScreenshotError> {
        let file = File::open(path).map_err(|err| io_error("open frozen PNG", err))?;
        let mut reader = image::ImageReader::new(BufReader::new(file));
        reader.set_format(image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_FROZEN_DIMENSION);
        limits.max_image_height = Some(MAX_FROZEN_DIMENSION);
        limits.max_alloc = Some(
            MAX_FROZEN_PIXELS
                .saturating_mul(4)
                .saturating_add(16 * 1024 * 1024),
        );
        reader.limits(limits);
        let decoded = reader
            .decode()
            .map_err(|err| ScreenshotError::new(format!("decode frozen PNG: {err}")))?;
        let rgba = decoded.into_rgba8();
        let (width, height) = (rgba.width(), rgba.height());
        Self::from_rgba(width, height, rgba.into_raw())
    }

    /// Encodes this frame as an RGBA8 PNG.
    pub fn encode_png(&self) -> Result<Vec<u8>, ScreenshotError> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|err| ScreenshotError::new(format!("PNG header: {err}")))?;
            writer
                .write_image_data(&self.pixels)
                .map_err(|err| ScreenshotError::new(format!("PNG encode: {err}")))?;
            writer
                .finish()
                .map_err(|err| ScreenshotError::new(format!("PNG finish: {err}")))?;
        }
        Ok(out)
    }

    /// Writes an encoded PNG to an explicit path (used for clipboard scratch
    /// files; ordinary captures use [`save_png`]).
    pub fn write_png(&self, path: &Path) -> Result<(), ScreenshotError> {
        let bytes = self.encode_png()?;
        fs::write(path, bytes).map_err(|err| io_error("write PNG", err))
    }

    /// Crops a pixel rectangle; the rectangle must be non-empty and in bounds.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Result<Self, ScreenshotError> {
        if w == 0 || h == 0 {
            return Err(ScreenshotError::new("crop rectangle must be non-empty"));
        }
        let right = x
            .checked_add(w)
            .ok_or_else(|| ScreenshotError::new("crop rectangle overflow"))?;
        let bottom = y
            .checked_add(h)
            .ok_or_else(|| ScreenshotError::new("crop rectangle overflow"))?;
        if right > self.width || bottom > self.height {
            return Err(ScreenshotError::new(format!(
                "crop {w}x{h}+{x}+{y} is outside {}x{}",
                self.width, self.height
            )));
        }
        let stride = self.width as usize * 4;
        let row_bytes = w as usize * 4;
        let mut pixels = Vec::with_capacity(row_bytes * h as usize);
        for row in y..bottom {
            let start = row as usize * stride + x as usize * 4;
            pixels.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        Self::from_rgba(w, h, pixels)
    }

    /// Reads one straight-alpha RGBA pixel, or `None` when out of bounds.
    pub fn pixel_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels
            .get(index..index + 4)
            .map(|slice| [slice[0], slice[1], slice[2], slice[3]])
    }

    /// Reads one pixel's RGB, treating out-of-bounds coordinates as `None`.
    pub fn rgb_at(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        self.pixel_at(x, y).map(|px| [px[0], px[1], px[2]])
    }

    /// Maps a logical overlay point to the frozen frame's physical pixel
    /// coordinate, clamped to the image bounds.
    pub fn pixel_for_logical(
        &self,
        x: f32,
        y: f32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> (u32, u32) {
        let sx = self.width as f32 / viewport_width.max(1.0);
        let sy = self.height as f32 / viewport_height.max(1.0);
        let px = (x.max(0.0) * sx).floor();
        let py = (y.max(0.0) * sy).floor();
        (
            (px.max(0.0) as u32).min(self.width.saturating_sub(1)),
            (py.max(0.0) as u32).min(self.height.saturating_sub(1)),
        )
    }

    /// Samples the frozen frame at a logical overlay point.
    pub fn rgb_for_logical(
        &self,
        x: f32,
        y: f32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Option<[u8; 3]> {
        let (px, py) = self.pixel_for_logical(x, y, viewport_width, viewport_height);
        self.rgb_at(px, py)
    }

    /// Returns the average colour of a physical pixel rectangle clipped to the
    /// image bounds.
    pub fn average_rgb(&self, x: u32, y: u32, w: u32, h: u32) -> Option<[u8; 3]> {
        let x0 = x.min(self.width);
        let y0 = y.min(self.height);
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let mut sum = [0u64; 3];
        let mut count = 0u64;
        for row in y0..y1 {
            for col in x0..x1 {
                if let Some(px) = self.pixel_at(col, row) {
                    sum[0] += u64::from(px[0]);
                    sum[1] += u64::from(px[1]);
                    sum[2] += u64::from(px[2]);
                    count += 1;
                }
            }
        }
        (count > 0).then(|| {
            [
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
            ]
        })
    }
}

// ---------------------------------------------------------------------------
// Command abstraction
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandFailure(pub String);

impl fmt::Display for CommandFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CommandFailure {}

/// External helpers used by capture. The shell provides the real
/// implementation; unit tests use a recording fake so no process is spawned.
pub trait CommandRunner: Send + Sync {
    /// Runs `grim` for the given output (or the focused output when `None`)
    /// into `output_path`.
    fn capture_full_output(
        &self,
        output_name: Option<&str>,
        output_path: &Path,
    ) -> Result<(), CommandFailure>;

    /// Hands a PNG file to `wl-copy --type image/png`. Clipboard support is
    /// optional: callers treat an error as "copied = false".
    fn copy_png(&self, png_path: &Path) -> Result<(), CommandFailure>;
}

/// Direct argv for a harmless full-output grim grab. No shell is involved;
/// `-l 0` matches Lucidshot's fast ephemeral freeze capture.
pub fn grim_args(output_name: Option<&str>, output_path: &Path) -> Vec<OsString> {
    let mut args = Vec::new();
    if let Some(name) = output_name.filter(|name| !name.is_empty()) {
        args.push(OsString::from("-o"));
        args.push(OsString::from(name));
    }
    args.push(OsString::from("-l"));
    args.push(OsString::from("0"));
    args.push(output_path.as_os_str().to_owned());
    args
}

/// Real process runner. `grim` is waited on synchronously; `wl-copy` is
/// spawned with the PNG as stdin and reaped on a detached thread because it
/// may stay alive serving the clipboard selection.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn capture_full_output(
        &self,
        output_name: Option<&str>,
        output_path: &Path,
    ) -> Result<(), CommandFailure> {
        let output = Command::new("grim")
            .args(grim_args(output_name, output_path))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|err| CommandFailure(format!("could not run grim: {err}")))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        Err(CommandFailure(if detail.is_empty() {
            format!("grim exited with {}", output.status)
        } else {
            format!("grim exited with {}: {detail}", output.status)
        }))
    }

    fn copy_png(&self, png_path: &Path) -> Result<(), CommandFailure> {
        let stdin = File::open(png_path)
            .map_err(|err| CommandFailure(format!("could not open PNG for wl-copy: {err}")))?;
        let mut child = Command::new("wl-copy")
            .arg("--type")
            .arg("image/png")
            .stdin(Stdio::from(stdin))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| CommandFailure(format!("could not run wl-copy: {err}")))?;
        atomical::io_pool().submit(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

/// Captures a frozen frame through the command abstraction and decodes it.
pub fn freeze_screen<C: CommandRunner + ?Sized>(
    commands: &C,
    output_name: Option<&str>,
    freeze_path: &Path,
) -> Result<FrozenImage, ScreenshotError> {
    commands
        .capture_full_output(output_name, freeze_path)
        .map_err(|err| ScreenshotError::new(format!("screen capture failed: {err}")))?;
    FrozenImage::load_png(freeze_path)
}

/// Runtime path Lucidshot uses for one frozen frame.
pub fn freeze_path_in(run_dir: &Path, timestamp_nanos: u128) -> PathBuf {
    run_dir.join(format!("freeze-{timestamp_nanos}.png"))
}

// ---------------------------------------------------------------------------
// Saving PNGs
// ---------------------------------------------------------------------------

/// `$HOME` joined with `Pictures/Screenshots`; relative homes are rejected.
pub fn screenshots_dir_under(home: &Path) -> Result<PathBuf, ScreenshotError> {
    if !home.is_absolute() {
        return Err(ScreenshotError::new("HOME must be an absolute path"));
    }
    Ok(home.join(SCREENSHOTS_DIR_NAME))
}

/// Reads `$HOME` and returns the default screenshots folder.
pub fn screenshots_dir_from_env() -> Result<PathBuf, ScreenshotError> {
    let home = env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ScreenshotError::new("HOME is not set"))?;
    screenshots_dir_under(Path::new(&home))
}

/// Creates the screenshots folder safely: the path must be absolute, the
/// final component must not be a symlink, and an existing non-directory is
/// rejected rather than overwritten.
pub fn ensure_screenshot_dir(dir: &Path) -> Result<(), ScreenshotError> {
    if !dir.is_absolute() {
        return Err(ScreenshotError::new(
            "screenshot directory must be an absolute path",
        ));
    }
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ScreenshotError::new(
                    "screenshot directory must not be a symlink",
                ));
            }
            if !meta.is_dir() {
                return Err(ScreenshotError::new(
                    "screenshot directory path is not a directory",
                ));
            }
            return Ok(());
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(io_error("inspect screenshot directory", err)),
    }
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o755);
    match builder.create(dir) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(io_error("create screenshot directory", err)),
    }
    let meta =
        fs::symlink_metadata(dir).map_err(|err| io_error("inspect screenshot directory", err))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(ScreenshotError::new(
            "screenshot directory path is not a safe directory",
        ));
    }
    Ok(())
}

/// UTC timestamp used in saved screenshot names (`yyyy-MM-dd_HH-mm-ss`).
pub fn format_timestamp(unix_secs: i64) -> String {
    let stamp = DateTime::from_unix(unix_secs, 0);
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        stamp.year, stamp.month, stamp.day, stamp.hour, stamp.minute, stamp.second
    )
}

/// Base file name for a capture (no suffix). `attempt` starts at 1; later
/// attempts add `-2`, `-3`, ... before `.png`.
pub fn screenshot_file_name(unix_secs: i64, attempt: u32) -> String {
    let base = format!("{SCREENSHOT_PREFIX}{}", format_timestamp(unix_secs));
    if attempt <= 1 {
        format!("{base}.png")
    } else {
        format!("{base}-{attempt}.png")
    }
}

/// Writes `image` into `dir` without ever clobbering an existing file.
///
/// The folder is created safely, the PNG is encoded once, and each candidate
/// name is opened with `create_new` (`O_CREAT | O_EXCL`) so collisions in the
/// same second become `-2`, `-3`, ... and symlink targets are never followed.
pub fn save_png(
    dir: &Path,
    unix_secs: i64,
    image: &FrozenImage,
) -> Result<PathBuf, ScreenshotError> {
    ensure_screenshot_dir(dir)?;
    let encoded = image.encode_png()?;
    for attempt in 1..=MAX_UNIQUE_NAMES {
        let path = dir.join(screenshot_file_name(unix_secs, attempt));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o644);
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(&encoded) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(io_error("write screenshot", err));
                }
                return Ok(path);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(io_error("create screenshot file", err)),
        }
    }
    Err(ScreenshotError::new(
        "too many screenshots with the same timestamp",
    ))
}
