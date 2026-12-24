// SPDX-License-Identifier: BSD-3-Clause
//! OCR text extraction, clipboard helpers and pinned captures.

use super::*;

// ---------------------------------------------------------------------------
// OCR text extraction (tesseract), clipboard text and capture pins
// ---------------------------------------------------------------------------

/// Result status of an OCR pass, mirroring `ShotEngine`/`ocr.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OcrStatus {
    Ok,
    Empty,
    NoTool,
    Fail,
}

impl OcrStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Empty => "empty",
            Self::NoTool => "notool",
            Self::Fail => "fail",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrResult {
    pub status: OcrStatus,
    pub text: String,
    pub codes: Vec<String>,
}

impl OcrResult {
    pub fn is_ok(&self) -> bool {
        self.status == OcrStatus::Ok
    }

    pub fn clipboard_value(&self) -> Option<&str> {
        if self.status != OcrStatus::Ok {
            return None;
        }
        if !self.text.is_empty() {
            Some(self.text.as_str())
        } else {
            self.codes.first().map(String::as_str)
        }
    }

    pub fn message(&self) -> &'static str {
        match self.status {
            OcrStatus::Ok => "Text copied",
            OcrStatus::Empty => "No text found there",
            OcrStatus::NoTool => "Install tesseract to copy text",
            OcrStatus::Fail => "The text could not be read",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OcrWord {
    pub block: u32,
    pub par: u32,
    pub line: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub conf: f32,
    pub text: String,
}

/// Parses tesseract's TSV output into word boxes.
pub fn parse_tesseract_tsv(tsv: &str) -> Vec<OcrWord> {
    let mut words = Vec::new();
    for row in tsv.lines().skip(1) {
        let parts: Vec<&str> = row.split('\t').collect();
        if parts.len() < 12 {
            continue;
        }
        let text = parts[11].trim();
        if text.is_empty() {
            continue;
        }
        let parse_u32 = |value: &str| value.trim().parse::<u32>().unwrap_or(0);
        let conf = parts[10].trim().parse::<f32>().unwrap_or(-1.0);
        words.push(OcrWord {
            block: parse_u32(parts[2]),
            par: parse_u32(parts[3]),
            line: parse_u32(parts[4]),
            x: parse_u32(parts[6]),
            y: parse_u32(parts[7]),
            w: parse_u32(parts[8]),
            h: parse_u32(parts[9]),
            conf,
            text: text.to_owned(),
        });
    }
    words
}

pub fn ocr_median(values: &[f32], default: f32) -> f32 {
    if values.is_empty() {
        return default;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    sorted[sorted.len() / 2]
}

pub fn ocr_is_list_marker(text: &str) -> bool {
    let trimmed = text.trim_start();
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    if "-‐‑–—•∙●○◦▪▫■□‣⁃*+>»«©°→✓✔✗✘☐☑".contains(first)
    {
        return true;
    }
    let rest = trimmed.trim_start_matches('(');
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let after = &rest[digits.len()..];
        if after.starts_with('.') || after.starts_with(')') || after.starts_with(':') {
            return true;
        }
    }
    false
}

pub fn ocr_joined_text(text: &str, more: &str) -> String {
    const DASHES: &str = "-‐‑–—";
    let mut chars = text.chars();
    if let (Some(last), Some(second_last)) = (chars.next_back(), chars.next_back()) {
        let mut next = more.chars();
        if DASHES.contains(last)
            && (second_last.is_alphanumeric())
            && next.next().is_some_and(|c| c.is_alphanumeric())
        {
            return format!("{text}{more}");
        }
    }
    format!("{text} {more}")
}

/// Joins tesseract's per-line words back into paragraphs, undoing screen line
/// wraps while keeping intentional breaks and list items (the pure core of
/// `ocr.py`'s `reflow`).
pub fn reflow_ocr_words(words: &[OcrWord]) -> String {
    if words.is_empty() {
        return String::new();
    }
    struct Line {
        items: Vec<OcrWord>,
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        text: String,
    }
    let mut order: Vec<(u32, u32, u32)> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    for word in words {
        let key = (word.block, word.par, word.line);
        let index = order.iter().position(|item| *item == key);
        let line_index = match index {
            Some(index) => index,
            None => {
                order.push(key);
                lines.push(Line {
                    items: Vec::new(),
                    left: f32::MAX,
                    right: f32::MIN,
                    top: f32::MAX,
                    bottom: f32::MIN,
                    text: String::new(),
                });
                lines.len() - 1
            }
        };
        let line = &mut lines[line_index];
        line.left = line.left.min(word.x as f32);
        line.right = line.right.max((word.x + word.w) as f32);
        line.top = line.top.min(word.y as f32);
        line.bottom = line.bottom.max((word.y + word.h) as f32);
        line.items.push(word.clone());
    }
    for line in &mut lines {
        line.items.sort_by_key(|item| item.x);
        line.text = line
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
    }
    let heights: Vec<f32> = lines.iter().map(|line| line.bottom - line.top).collect();
    let lh = ocr_median(&heights, 1.0).max(1.0);
    let advances: Vec<f32> = lines
        .iter()
        .flat_map(|line| line.items.iter())
        .filter(|item| item.text.chars().count() >= 3)
        .map(|item| item.w as f32 / item.text.chars().count().max(1) as f32)
        .collect();
    let cw = ocr_median(&advances, lh * 0.45).max(1.0);
    let space = (cw * 0.5).max(lh * 0.2);
    let top_deltas: Vec<f32> = lines
        .windows(2)
        .filter(|pair| {
            let delta = pair[1].top - pair[0].top;
            delta > 0.0 && (pair[1].left - pair[0].left).abs() <= 4.0 * cw
        })
        .map(|pair| pair[1].top - pair[0].top)
        .collect();
    let usual = ocr_median(&top_deltas, lh * 1.6).max(1.0);
    // Monospace detection: code/terminal lines should not be rewrapped.
    let alnum_advances: Vec<f32> = lines
        .iter()
        .flat_map(|line| line.items.iter())
        .filter(|item| {
            item.text.chars().count() >= 3 && item.text.chars().any(|c| c.is_alphanumeric())
        })
        .map(|item| item.w as f32 / item.text.chars().count().max(1) as f32)
        .collect();
    let mono = if alnum_advances.len() >= 4 {
        let mean = alnum_advances.iter().sum::<f32>() / alnum_advances.len() as f32;
        if mean > 0.0 {
            let variance = alnum_advances
                .iter()
                .map(|value| (value - mean).powi(2))
                .sum::<f32>()
                / alnum_advances.len() as f32;
            variance.sqrt() / mean < 0.06
        } else {
            false
        }
    } else {
        false
    };
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut current = vec![0usize];
    for pair in 1..lines.len() {
        let previous = &lines[pair - 1];
        let next = &lines[pair];
        let delta = next.top - previous.top;
        if delta > 0.0
            && delta <= 1.45 * usual
            && next.left < previous.right
            && next.right > previous.left
        {
            current.push(pair);
        } else {
            runs.push(current);
            current = vec![pair];
        }
    }
    runs.push(current);

    let starts = |line: &Line| -> f32 {
        if ocr_is_list_marker(&line.text) && line.items.len() > 1 {
            line.items[1].x as f32
        } else {
            line.left
        }
    };
    let first_word_width = |line: &Line| -> f32 {
        line.items
            .first()
            .map(|item| item.w as f32)
            .unwrap_or(line.right - line.left)
    };
    let mut pieces: Vec<(usize, String)> = Vec::new();
    for run in &runs {
        let right = run
            .iter()
            .map(|index| lines[*index].right)
            .fold(f32::MIN, f32::max);
        let wraps = if mono || run.len() < 2 {
            false
        } else {
            let reach = run
                .iter()
                .take(run.len().saturating_sub(1))
                .filter(|index| right - lines[**index].right <= 6.0 * cw)
                .count();
            reach >= 2
                || run
                    .iter()
                    .map(|index| lines[*index].text.chars().count())
                    .max()
                    .unwrap_or(0)
                    >= 45
        };
        let mut text = lines[run[0]].text.clone();
        for pair in run.windows(2) {
            let a = &lines[pair[0]];
            let b = &lines[pair[1]];
            let wrapped = wraps
                && !ocr_is_list_marker(&b.text)
                && (b.left - starts(a)).abs() <= 1.5 * cw
                && right - a.right <= first_word_width(b) + space + 1.5 * cw;
            if wrapped {
                text = ocr_joined_text(&text, &b.text);
            } else {
                text.push('\n');
                text.push_str(&b.text);
            }
        }
        pieces.push((run[0], text));
    }
    let mut result = String::new();
    for (index, (run_start, text)) in pieces.iter().enumerate() {
        if index > 0 {
            let previous_start = pieces[index - 1].0;
            let previous_last = runs
                .iter()
                .find(|run| run.first() == Some(&previous_start))
                .and_then(|run| run.last())
                .copied()
                .unwrap_or(previous_start);
            let a = &lines[previous_last];
            let b = &lines[*run_start];
            let delta = b.top - a.top;
            result.push_str(if delta > 0.0 && delta <= 1.45 * usual {
                "\n"
            } else {
                "\n\n"
            });
        }
        result.push_str(text);
    }
    result
}

pub static OCR_TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

pub struct TempOcrDir {
    path: PathBuf,
}

impl Drop for TempOcrDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn runtime_temp_base() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && !path.as_os_str().is_empty())
        .unwrap_or_else(env::temp_dir)
}

pub fn ocr_upscale_gray(image: &FrozenImage, invert: bool) -> Result<FrozenImage, ScreenshotError> {
    let mut gray = Vec::with_capacity((image.width * image.height) as usize);
    for chunk in image.pixels.chunks_exact(4) {
        let luma = (0.299 * f32::from(chunk[0])
            + 0.587 * f32::from(chunk[1])
            + 0.114 * f32::from(chunk[2]))
        .round()
        .clamp(0.0, 255.0) as u8;
        gray.push(if invert { 255 - luma } else { luma });
    }
    let mut scale: u32 = 1;
    if image.width < 1200 {
        scale = ((1200 + image.width - 1) / image.width.max(1)).clamp(1, 4);
    }
    let max_dim_scale = MAX_FROZEN_DIMENSION / image.width.max(1);
    let max_dim_scale_y = MAX_FROZEN_DIMENSION / image.height.max(1);
    scale = scale.min(max_dim_scale.min(max_dim_scale_y)).max(1);
    let pixels_per_scale = u64::from(image.width) * u64::from(image.height);
    if pixels_per_scale > 0 {
        while scale > 1
            && pixels_per_scale.saturating_mul(u64::from(scale) * u64::from(scale))
                > MAX_FROZEN_PIXELS
        {
            scale -= 1;
        }
    }
    let out_w = image.width.saturating_mul(scale);
    let out_h = image.height.saturating_mul(scale);
    let mut pixels = Vec::with_capacity((out_w * out_h * 4) as usize);
    for y in 0..out_h {
        let sy = (y / scale) as usize * image.width as usize;
        for x in 0..out_w {
            let value = gray[sy + (x / scale) as usize];
            pixels.extend_from_slice(&[value, value, value, 255]);
        }
    }
    FrozenImage::from_rgba(out_w, out_h, pixels)
}

pub fn tesseract_words(path: &Path, lang: &str) -> Result<Vec<OcrWord>, (OcrStatus, String)> {
    let output = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .arg("-l")
        .arg(lang)
        .arg("--dpi")
        .arg("300")
        .arg("tsv")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err((OcrStatus::NoTool, "tesseract is not installed".to_owned()));
        }
        Err(err) => return Err((OcrStatus::Fail, format!("could not run tesseract: {err}"))),
    };
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err((
            OcrStatus::Fail,
            if detail.is_empty() {
                format!("tesseract exited with {}", output.status)
            } else {
                detail
            },
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(parse_tesseract_tsv(&text))
}

pub fn ocr_words_score(words: &[OcrWord]) -> f32 {
    words
        .iter()
        .map(|word| word.text.chars().count() as f32 * word.conf.max(0.0))
        .sum()
}

pub fn ocr_barcodes(shot_path: &Path) -> Vec<String> {
    let Ok(output) = Command::new("zbarimg")
        .arg("-q")
        .arg("--raw")
        .arg(shot_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Reads text from a frozen image (or crop) through `tesseract`, using a
/// grayscale/normalised copy and its negative so light-on-dark text reads as
/// well as dark-on-light text. Missing `tesseract` returns `NoTool` instead
/// of failing the capture flow.
pub fn extract_text(image: &FrozenImage, lang: &str) -> OcrResult {
    let lang = if lang.trim().is_empty() {
        "eng"
    } else {
        lang.trim()
    };
    let serial = OCR_TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = runtime_temp_base().join(format!(
        "bwliss-ocr-{}-{:x}-{serial}",
        std::process::id(),
        stamp as u64
    ));
    if let Err(err) = fs::create_dir_all(&dir) {
        let _ = err;
        return OcrResult {
            status: OcrStatus::Fail,
            text: String::new(),
            codes: Vec::new(),
        };
    }
    let guard = TempOcrDir { path: dir.clone() };
    let shot_path = guard.path.join("shot.png");
    if let Err(err) = image.write_png(&shot_path) {
        let _ = err;
        return OcrResult {
            status: OcrStatus::Fail,
            text: String::new(),
            codes: Vec::new(),
        };
    }
    let grey = match ocr_upscale_gray(image, false) {
        Ok(image) => image,
        Err(err) => {
            let _ = err;
            return OcrResult {
                status: OcrStatus::Fail,
                text: String::new(),
                codes: Vec::new(),
            };
        }
    };
    let inverted = match ocr_upscale_gray(image, true) {
        Ok(image) => image,
        Err(err) => {
            let _ = err;
            return OcrResult {
                status: OcrStatus::Fail,
                text: String::new(),
                codes: Vec::new(),
            };
        }
    };
    let grey_path = guard.path.join("up.png");
    let inverted_path = guard.path.join("inv.png");
    if let Err(err) = grey
        .write_png(&grey_path)
        .and_then(|_| inverted.write_png(&inverted_path))
    {
        let _ = err;
        return OcrResult {
            status: OcrStatus::Fail,
            text: String::new(),
            codes: Vec::new(),
        };
    }
    let mut best: Option<Vec<OcrWord>> = None;
    let mut best_score = f32::NEG_INFINITY;
    let mut errors: Vec<String> = Vec::new();
    for result in [
        tesseract_words(&grey_path, lang),
        tesseract_words(&inverted_path, lang),
    ] {
        match result {
            Ok(words) => {
                let score = ocr_words_score(&words);
                if best.is_none() || score > best_score {
                    best_score = score;
                    best = Some(words);
                }
            }
            Err((OcrStatus::NoTool, message)) => {
                let _ = message;
                return OcrResult {
                    status: OcrStatus::NoTool,
                    text: String::new(),
                    codes: Vec::new(),
                };
            }
            Err((_, message)) => errors.push(message),
        }
    }
    let codes = ocr_barcodes(&shot_path);
    if let Some(words) = best {
        let text = reflow_ocr_words(&words);
        if text.is_empty() && codes.is_empty() {
            return OcrResult {
                status: OcrStatus::Empty,
                text: String::new(),
                codes,
            };
        }
        return OcrResult {
            status: OcrStatus::Ok,
            text,
            codes,
        };
    }
    let _ = errors;
    OcrResult {
        status: OcrStatus::Fail,
        text: String::new(),
        codes,
    }
}

/// Crops the current selection (or whole frame), reads its text and copies it
/// (or the first barcode code) to the clipboard when the read succeeds.
pub fn read_selection_text_and_copy(
    image: &FrozenImage,
    state: &OverlayState,
    lang: &str,
) -> OcrResult {
    let result = read_selection_text(image, state, lang);
    if result.is_ok() {
        let _ = copy_ocr_result(&result);
    }
    result
}

/// Crops the current selection (or whole frame) and reads its text. Marks are
/// deliberately left out, matching `Stage.readSelection`.
pub fn read_selection_text(image: &FrozenImage, state: &OverlayState, lang: &str) -> OcrResult {
    let rect = state.capture_pixels();
    match image.crop(rect.x, rect.y, rect.w, rect.h) {
        Ok(crop) => extract_text(&crop, lang),
        Err(_) => OcrResult {
            status: OcrStatus::Fail,
            text: String::new(),
            codes: Vec::new(),
        },
    }
}

/// Installed tesseract language codes, or an empty vector when tesseract is
/// unavailable.
pub fn ocr_languages() -> Vec<String> {
    let Ok(output) = Command::new("tesseract")
        .arg("--list-langs")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "osd" && *line != "equ")
        .map(str::to_owned)
        .collect()
}

pub fn ocr_language_name(code: &str) -> &'static str {
    match code {
        "eng" => "English",
        "deu" => "German",
        "fra" => "French",
        "spa" => "Spanish",
        "ita" => "Italian",
        "por" => "Portuguese",
        "nld" => "Dutch",
        "rus" => "Russian",
        "ukr" => "Ukrainian",
        "pol" => "Polish",
        "ces" => "Czech",
        "swe" => "Swedish",
        "nor" => "Norwegian",
        "dan" => "Danish",
        "fin" => "Finnish",
        "tur" => "Turkish",
        "ell" => "Greek",
        "heb" => "Hebrew",
        "ara" => "Arabic",
        "hin" => "Hindi",
        "jpn" => "Japanese",
        "kor" => "Korean",
        "chi_sim" => "Chinese (Simplified)",
        "chi_tra" => "Chinese (Traditional)",
        "vie" => "Vietnamese",
        "tha" => "Thai",
        "ind" => "Indonesian",
        _ => "Other",
    }
}

/// Copies plain text to the Wayland clipboard with `wl-copy -- text`.
pub fn copy_text_to_clipboard(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let mut child = match Command::new("wl-copy")
        .arg("--")
        .arg(text)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

pub fn copy_ocr_result(result: &OcrResult) -> bool {
    result.clipboard_value().is_some_and(copy_text_to_clipboard)
}

// ---------------------------------------------------------------------------
// Pinned captures (PinBoard / PinItem parity)
// ---------------------------------------------------------------------------

pub const MAX_PINS: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub id: u64,
    pub file: PathBuf,
    #[serde(default)]
    pub screen: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default = "default_pin_zoom")]
    pub zoom: f32,
    #[serde(default = "default_pin_opacity")]
    pub opacity: f32,
}

pub fn default_pin_zoom() -> f32 {
    1.0
}

pub fn default_pin_opacity() -> f32 {
    1.0
}

impl Pin {
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: (self.width * self.zoom).max(1.0),
            h: (self.height * self.zoom).max(1.0),
        }
    }

    pub fn base_rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.width.max(1.0),
            h: self.height.max(1.0),
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.rect().contains(x, y)
    }

    pub fn size_chip_text(&self) -> String {
        let zoom = (self.zoom * 100.0).round() as i32;
        if self.opacity < 0.999 {
            format!(
                "{zoom}%  ·  {}% opaque",
                (self.opacity * 100.0).round() as i32
            )
        } else {
            format!("{zoom}%")
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinBoard {
    pub serial: u64,
    pub rev: u64,
    pub pins: Vec<Pin>,
}

impl Default for PinBoard {
    fn default() -> Self {
        Self {
            serial: 0,
            rev: 0,
            pins: Vec::new(),
        }
    }
}

impl PinBoard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.pins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }

    pub fn pins_on_screen(&self, screen: &str) -> Vec<&Pin> {
        self.pins
            .iter()
            .filter(|pin| pin.screen == screen)
            .collect()
    }

    /// Adds a pin in display-local logical pixels. More than eight pins drops
    /// the oldest, matching `PinBoard.qml`.
    pub fn add(
        &mut self,
        file: impl Into<PathBuf>,
        screen: impl Into<String>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Option<u64> {
        let file = file.into();
        if file.as_os_str().is_empty() || !(w >= 1.0) || !(h >= 1.0) {
            return None;
        }
        while self.pins.len() >= MAX_PINS {
            self.pins.remove(0);
        }
        self.serial = self.serial.saturating_add(1);
        let id = self.serial;
        self.pins.push(Pin {
            id,
            file,
            screen: screen.into(),
            x: if x.is_finite() { x } else { 0.0 },
            y: if y.is_finite() { y } else { 0.0 },
            width: w,
            height: h,
            zoom: 1.0,
            opacity: 1.0,
        });
        self.rev = self.rev.saturating_add(1);
        Some(id)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.pins.len();
        self.pins.retain(|pin| pin.id != id);
        let removed = self.pins.len() != before;
        if removed {
            self.rev = self.rev.saturating_add(1);
        }
        removed
    }

    pub fn clear(&mut self) {
        if !self.pins.is_empty() {
            self.pins.clear();
            self.rev = self.rev.saturating_add(1);
        }
    }

    pub fn pin(&self, id: u64) -> Option<&Pin> {
        self.pins.iter().find(|pin| pin.id == id)
    }

    pub fn pin_mut(&mut self, id: u64) -> Option<&mut Pin> {
        self.pins.iter_mut().find(|pin| pin.id == id)
    }

    /// Topmost pin (last in the list) at a screen-local point.
    pub fn pin_at(&self, screen: &str, x: f32, y: f32) -> Option<u64> {
        self.pins
            .iter()
            .rev()
            .find(|pin| pin.screen == screen && pin.contains(x, y))
            .map(|pin| pin.id)
    }

    pub fn move_by(&mut self, id: u64, dx: f32, dy: f32) -> bool {
        let Some(pin) = self.pin_mut(id) else {
            return false;
        };
        pin.x = if (pin.x + dx).is_finite() {
            pin.x + dx
        } else {
            pin.x
        };
        pin.y = if (pin.y + dy).is_finite() {
            pin.y + dy
        } else {
            pin.y
        };
        self.rev = self.rev.saturating_add(1);
        true
    }

    pub fn move_to(&mut self, id: u64, x: f32, y: f32) -> bool {
        let Some(pin) = self.pin_mut(id) else {
            return false;
        };
        pin.x = if x.is_finite() { x } else { pin.x };
        pin.y = if y.is_finite() { y } else { pin.y };
        self.rev = self.rev.saturating_add(1);
        true
    }

    /// Zooms a pin about a local anchor point, keeping the point under the
    /// pointer fixed, matching `PinItem.zoomAt`.
    pub fn zoom_at(&mut self, id: u64, factor: f32, cx: f32, cy: f32) -> bool {
        if !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        let Some(pin) = self.pin_mut(id) else {
            return false;
        };
        let old = pin.zoom.max(0.15);
        let next = (old * factor).clamp(0.15, 4.0);
        let real = next / old;
        pin.x = (pin.x + cx * (1.0 - real)).round();
        pin.y = (pin.y + cy * (1.0 - real)).round();
        pin.zoom = next;
        self.rev = self.rev.saturating_add(1);
        true
    }

    /// Ctrl+wheel opacity step, clamped to `0.2..=1.0`.
    pub fn adjust_opacity(&mut self, id: u64, delta: f32) -> bool {
        let Some(pin) = self.pin_mut(id) else {
            return false;
        };
        pin.opacity = (pin.opacity + delta).clamp(0.2, 1.0);
        self.rev = self.rev.saturating_add(1);
        true
    }

    pub fn copy(&self, id: u64) -> bool {
        let Some(pin) = self.pin(id) else {
            return false;
        };
        SystemCommandRunner.copy_png(&pin.file).is_ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn from_json(json: &str) -> Self {
        let mut board: Self = serde_json::from_str(json).unwrap_or_default();
        for pin in &mut board.pins {
            if !(pin.zoom.is_finite() && pin.zoom > 0.0) {
                pin.zoom = 1.0;
            }
            pin.zoom = pin.zoom.clamp(0.15, 4.0);
            if !pin.opacity.is_finite() {
                pin.opacity = 1.0;
            }
            pin.opacity = pin.opacity.clamp(0.2, 1.0);
            if !pin.width.is_finite() || pin.width < 1.0 {
                pin.width = 1.0;
            }
            if !pin.height.is_finite() || pin.height < 1.0 {
                pin.height = 1.0;
            }
        }
        while board.pins.len() > MAX_PINS {
            board.pins.remove(0);
        }
        board.serial = board
            .serial
            .max(board.pins.iter().map(|pin| pin.id).max().unwrap_or(0));
        board
    }

    pub fn load(path: &Path) -> Self {
        let Ok(metadata) = fs::metadata(path) else {
            return Self::default();
        };
        if metadata.len() > 1024 * 1024 {
            return Self::default();
        }
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_json(&text)
    }

    pub fn save(&self, path: &Path) -> Result<(), ScreenshotError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| io_error("create pin state folder", err))?;
        }
        fs::write(path, self.to_json()).map_err(|err| io_error("write pin state", err))
    }
}

/// Pure scene helper for a pin board overlay: draws the iron-sheet-equivalent
/// rects (shadow, picture, border) for each pin on `screen`. The actual bitmap
/// is carried as a `ShotDrawItem::Image` for callers/backdrops to paint.
pub fn build_pin_board_scene(
    board: &PinBoard,
    screen: &str,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Vec<ShotDrawItem> {
    let mut items = Vec::new();
    let is_light = luma_rgb(theme.surface) > 0.5;
    let shadow_alpha = if is_light { 0.22 } else { 0.42 };
    for pin in board.pins_on_screen(screen) {
        let rect = pin.rect();
        let radius = look.rad(12.0).max(4.0);
        push_rect(
            &mut items,
            rect.x,
            rect.y + look.dp(5.0),
            rect.w,
            rect.h,
            radius,
            [0.0, 0.0, 0.0, shadow_alpha * pin.opacity],
        );
        items.push(ShotDrawItem::Image {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            source: pin.file.to_string_lossy().into_owned(),
            alpha: pin.opacity,
            radius: 0.0,
        });
        items.push(ShotDrawItem::Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radii: [radius; 4],
            fill: [0.0, 0.0, 0.0, 0.0],
            border: Some((
                1.0,
                with_alpha(rgba(theme.on_surface, 1.0), 0.18 * pin.opacity),
            )),
        });
    }
    items
}

pub fn build_pin_size_chip(
    pin: &Pin,
    theme: &ThemePalette,
    look: &LookConfig,
) -> (Rect, Vec<ShotDrawItem>) {
    let text = pin.size_chip_text();
    let size = look.fs(12.0).max(9.0);
    let w = (text_width(&text, size) + look.dp(24.0)).max(look.dp(48.0));
    let h = look.dp(28.0).max(20.0);
    let rect = pin.rect();
    let chip = Rect {
        x: (rect.x + (rect.w - w) * 0.5).round(),
        y: (rect.y + rect.h - h - look.dp(10.0)).round(),
        w: w.round(),
        h,
    };
    let mut items = Vec::new();
    items.push(ShotDrawItem::Rect {
        x: chip.x,
        y: chip.y,
        w: chip.w,
        h: chip.h,
        radii: [chip.h * 0.5; 4],
        fill: rgba(theme.surface_container, 1.0),
        border: Some((1.0, with_alpha(rgba(theme.on_surface, 1.0), 0.1))),
    });
    items.push(ShotDrawItem::Text {
        x: chip.x + chip.w * 0.5,
        y: text_vcenter(chip.y + chip.h * 0.5, size),
        text,
        size,
        weight: 500,
        color: rgba(theme.on_surface, 1.0),
        family: ShotTextFamily::Sans,
        anchor: ShotTextAnchor::Center,
    });
    (chip, items)
}
