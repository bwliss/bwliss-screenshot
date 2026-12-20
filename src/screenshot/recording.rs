// SPDX-License-Identifier: LicenseRef-Unknown
//! Screen recording controller, HUD and recording indicator.

use super::*;

// Screen recording controller, HUD and recording pill indicator
// ---------------------------------------------------------------------------

pub const RECORDING_PREFIX: &str = "recording_";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingEncoder {
    #[default]
    Auto,
    Hardware,
    Software,
}

impl RecordingEncoder {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Hardware, Self::Software];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Hardware => "Hardware",
            Self::Software => "Software",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecorderState {
    #[default]
    Idle,
    Countdown,
    Recording,
    Paused,
    Saving,
}

impl RecorderState {
    pub const fn active(self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub const fn live(self) -> bool {
        matches!(self, Self::Recording | Self::Paused)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Countdown => "countdown",
            Self::Recording => "recording",
            Self::Paused => "paused",
            Self::Saving => "saving",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordingOptions {
    pub output: Option<String>,
    pub region: Option<Rect>,
    pub mic: bool,
    pub system: bool,
    pub countdown: u32,
    pub fps: u32,
    pub encoder: RecordingEncoder,
}

impl Default for RecordingOptions {
    fn default() -> Self {
        Self {
            output: None,
            region: None,
            mic: false,
            system: true,
            countdown: 3,
            fps: 0,
            encoder: RecordingEncoder::Auto,
        }
    }
}

/// Formats recording duration as `m:ss` or `h:mm:ss`.
pub fn recording_clock(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let tail = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{tail:02}")
    } else {
        format!("{minutes}:{tail:02}")
    }
}

pub fn recording_file_name(unix_secs: i64, attempt: u32) -> String {
    let base = format!("{RECORDING_PREFIX}{}", format_timestamp(unix_secs));
    if attempt <= 1 {
        format!("{base}.mp4")
    } else {
        format!("{base}-{attempt}.mp4")
    }
}

pub fn recording_geometry_arg(monitor_origin: (f32, f32), region: Rect) -> String {
    let w = ((region.w / 2.0).floor() * 2.0).max(2.0) as i32;
    let h = ((region.h / 2.0).floor() * 2.0).max(2.0) as i32;
    let x = (monitor_origin.0 + region.x).round() as i32;
    let y = (monitor_origin.1 + region.y).round() as i32;
    format!("{x},{y} {w}x{h}")
}

/// Builds `wf-recorder` argv directly (no shell), matching `Capture.qml`.
pub fn recording_args(
    target: &Path,
    options: &RecordingOptions,
    monitor_origin: (f32, f32),
    device: Option<&str>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let push = |args: &mut Vec<OsString>, value: &str| args.push(OsString::from(value));
    push(&mut args, "wf-recorder");
    push(&mut args, "-y");
    push(&mut args, "-f");
    args.push(target.as_os_str().to_owned());
    if let Some(output) = options.output.as_deref().filter(|name| !name.is_empty()) {
        push(&mut args, "-o");
        push(&mut args, output);
    }
    if let Some(region) = options.region.filter(|region| region.w >= 2.0 && region.h >= 2.0) {
        push(&mut args, "-g");
        args.push(OsString::from(recording_geometry_arg(monitor_origin, region)));
    }
    let effective_vaapi = match options.encoder {
        RecordingEncoder::Software => false,
        RecordingEncoder::Hardware => device.is_some(),
        RecordingEncoder::Auto => device.is_some(),
    };
    if effective_vaapi {
        push(&mut args, "-c");
        push(&mut args, "h264_vaapi");
        push(&mut args, "-d");
        push(&mut args, device.unwrap_or(""));
    } else {
        push(&mut args, "-c");
        push(&mut args, "libx264");
        push(&mut args, "-x");
        push(&mut args, "yuv420p");
        push(&mut args, "-p");
        push(&mut args, "preset=veryfast");
        push(&mut args, "-p");
        push(&mut args, "crf=21");
    }
    if options.fps > 0 {
        push(&mut args, "-r");
        args.push(OsString::from(options.fps.to_string()));
    }
    args
}

pub fn send_sigint(pid: u32) -> bool {
    Command::new("kill")
        .arg("-INT")
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

pub fn recording_part_path(target: &Path, part: u32) -> PathBuf {
    if part == 0 {
        return target.to_path_buf();
    }
    let parent = target.parent().unwrap_or(Path::new("."));
    let stem = target
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("recording");
    parent.join(format!(".{stem}.part{part}.mp4"))
}


impl Default for RecordingController {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingController {
    pub fn new() -> Self {
        Self {
            state: RecorderState::Idle,
            options: RecordingOptions::default(),
            seconds: 0,
            countdown: 0,
            file: None,
            last_error: None,
            hidden: false,
            child: None,
            child_pid: None,
            started_at: None,
            banked: Duration::ZERO,
            pending: None,
            segments: Vec::new(),
            part: 0,
            monitor_origin: (0.0, 0.0),
            device: None,
        }
    }

    pub fn child_pid(&self) -> Option<u32> {
        self.child_pid
    }

    pub fn arm(&mut self, mut options: RecordingOptions) -> bool {
        if self.state != RecorderState::Idle {
            return false;
        }
        options.region = options
            .region
            .filter(|region| region.w >= 2.0 && region.h >= 2.0 && region.w.is_finite() && region.h.is_finite());
        self.options = options;
        self.countdown = self.options.countdown;
        self.state = RecorderState::Countdown;
        self.seconds = 0;
        self.banked = Duration::ZERO;
        self.file = None;
        self.last_error = None;
        self.hidden = false;
        self.segments.clear();
        self.part = 0;
        self.pending = None;
        true
    }

    pub fn cancel(&mut self) {
        if self.state == RecorderState::Countdown {
            self.state = RecorderState::Idle;
            self.countdown = 0;
        }
    }

    /// Decrements the countdown; returns true when it reaches zero.
    pub fn tick_countdown(&mut self) -> bool {
        if self.state != RecorderState::Countdown {
            return false;
        }
        if self.countdown > 0 {
            self.countdown -= 1;
        }
        self.countdown == 0
    }

    pub fn set_mic(&mut self, enabled: bool) {
        self.options.mic = enabled;
    }

    pub fn set_system(&mut self, enabled: bool) {
        self.options.system = enabled;
    }

    fn choose_recording_path(folder: &Path, unix_secs: i64) -> Result<PathBuf, ScreenshotError> {
        if folder.as_os_str().is_empty() {
            return Err(ScreenshotError::new("recording folder is empty"));
        }
        fs::create_dir_all(folder).map_err(|err| io_error("create recordings folder", err))?;
        for attempt in 1..=MAX_UNIQUE_NAMES {
            let path = folder.join(recording_file_name(unix_secs, attempt));
            if !path.exists() {
                return Ok(path);
            }
        }
        Err(ScreenshotError::new(
            "too many recordings with the same timestamp",
        ))
    }

    fn spawn_target(&mut self, target: PathBuf) -> Result<(), ScreenshotError> {
        let device = if matches!(self.options.encoder, RecordingEncoder::Software) {
            None
        } else {
            self.device.as_deref()
        };
        let args = recording_args(&target, &self.options, self.monitor_origin, device);
        let Some(program) = args.first() else {
            return Err(ScreenshotError::new("empty wf-recorder argv"));
        };
        let child = Command::new(program)
            .args(&args[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| ScreenshotError::new(format!("could not run wf-recorder: {err}")))?;
        self.child_pid = Some(child.id());
        self.child = Some(child);
        Ok(())
    }

    /// Starts recording into `folder`, spawning `wf-recorder`. Only call this
    /// when the user explicitly chose to record.
    pub fn start(
        &mut self,
        folder: &Path,
        unix_secs: i64,
        monitor_origin: (f32, f32),
        device: Option<&str>,
    ) -> Result<PathBuf, ScreenshotError> {
        if self.state != RecorderState::Countdown {
            return Err(ScreenshotError::new("recorder is not armed"));
        }
        if self.child.is_some() {
            return Err(ScreenshotError::new("recorder is already running"));
        }
        let target = match Self::choose_recording_path(folder, unix_secs) {
            Ok(path) => path,
            Err(err) => {
                self.last_error = Some(err.to_string());
                return Err(err);
            }
        };
        self.monitor_origin = monitor_origin;
        self.device = device.map(str::to_owned);
        self.part = 0;
        self.segments = vec![target.clone()];
        self.file = Some(target.clone());
        match self.spawn_target(target.clone()) {
            Ok(()) => {
                self.state = RecorderState::Recording;
                self.started_at = Some(Instant::now());
                self.banked = Duration::ZERO;
                self.seconds = 0;
                self.countdown = 0;
                self.last_error = None;
                self.hidden = false;
                self.pending = None;
                Ok(target)
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                self.state = RecorderState::Idle;
                self.file = None;
                self.segments.clear();
                Err(err)
            }
        }
    }

    /// Arms and starts a recording in one explicit call (skipping the
    /// countdown). Nothing runs until this or [`Self::start`] is called.
    pub fn start_now(
        &mut self,
        mut options: RecordingOptions,
        folder: &Path,
        unix_secs: i64,
        monitor_origin: (f32, f32),
        device: Option<&str>,
    ) -> Result<PathBuf, ScreenshotError> {
        if self.state != RecorderState::Idle {
            return Err(ScreenshotError::new("recorder is busy"));
        }
        options.countdown = 0;
        if !self.arm(options) {
            return Err(ScreenshotError::new("recorder could not be armed"));
        }
        self.countdown = 0;
        self.start(folder, unix_secs, monitor_origin, device)
    }

    pub fn update_clock(&mut self, now: Instant) {
        if self.state == RecorderState::Recording {
            if let Some(started) = self.started_at {
                let run = now.saturating_duration_since(started);
                self.seconds = (self.banked + run).as_secs();
            }
        } else {
            self.seconds = self.banked.as_secs();
        }
    }

    fn interrupt_child(&mut self) -> bool {
        let Some(pid) = self.child_pid else {
            return false;
        };
        if send_sigint(pid) {
            return true;
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
        }
        false
    }

    pub fn pause(&mut self) -> bool {
        if self.state != RecorderState::Recording || self.pending.is_some() || self.child.is_none() {
            return false;
        }
        self.pending = Some(RecorderPending::Pause);
        self.interrupt_child();
        true
    }

    pub fn resume(&mut self) -> Result<(), ScreenshotError> {
        if self.state != RecorderState::Paused {
            return Err(ScreenshotError::new("recorder is not paused"));
        }
        let Some(base) = self.file.clone() else {
            return Err(ScreenshotError::new("recorder has no output path"));
        };
        self.part = self.part.saturating_add(1);
        let target = recording_part_path(&base, self.part);
        match self.spawn_target(target.clone()) {
            Ok(()) => {
                self.segments.push(target);
                self.state = RecorderState::Recording;
                self.started_at = Some(Instant::now());
                self.pending = None;
                self.last_error = None;
                Ok(())
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                Err(err)
            }
        }
    }

    pub fn toggle_pause(&mut self) -> bool {
        match self.state {
            RecorderState::Recording => self.pause(),
            RecorderState::Paused => self.resume().is_ok(),
            _ => false,
        }
    }

    pub fn stop(&mut self) -> bool {
        match self.state {
            RecorderState::Countdown => {
                self.cancel();
                true
            }
            RecorderState::Recording => {
                self.pending = Some(RecorderPending::Stop);
                self.state = RecorderState::Saving;
                self.interrupt_child();
                true
            }
            RecorderState::Paused => {
                self.state = RecorderState::Saving;
                self.finalize();
                true
            }
            RecorderState::Idle | RecorderState::Saving => false,
        }
    }

    /// Polls the child process; finishes pause/stop transitions and joins
    /// multi-part recordings. Returns true when state changed.
    pub fn poll(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(Some(_status)) => {
                self.child = None;
                self.child_pid = None;
                let now = Instant::now();
                let elapsed = self
                    .started_at
                    .take()
                    .map(|started| now.saturating_duration_since(started))
                    .unwrap_or(Duration::ZERO);
                self.banked += elapsed;
                self.seconds = self.banked.as_secs();
                match self.pending.take() {
                    Some(RecorderPending::Pause) => {
                        self.state = RecorderState::Paused;
                    }
                    Some(RecorderPending::Stop) => {
                        self.state = RecorderState::Saving;
                        self.finalize();
                    }
                    None => {
                        let short = elapsed < Duration::from_secs_f32(2.5);
                        self.last_error = Some(
                            if short {
                                "The recorder stopped straight away"
                            } else {
                                "The recorder stopped on its own"
                            }
                            .to_owned(),
                        );
                        self.state = RecorderState::Saving;
                        self.finalize();
                    }
                }
                true
            }
            Ok(None) => false,
            Err(err) => {
                self.last_error = Some(format!("could not poll wf-recorder: {err}"));
                false
            }
        }
    }

    fn finalize(&mut self) {
        let target = self.file.clone();
        if let Some(target) = target.as_ref() {
            if self.segments.len() > 1 {
                let mut joined = false;
                let list_path = target.with_extension(format!(
                    "bwliss-rec-{}-{:x}.txt",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|duration| duration.as_micros() as u64)
                        .unwrap_or(0)
                ));
                let mut list = String::new();
                for segment in &self.segments {
                    if segment.exists() {
                        let escaped = segment.to_string_lossy().replace('\'', "'\\''");
                        list.push_str(&format!("file '{escaped}'\n"));
                    }
                }
                if !list.is_empty() {
                    if fs::write(&list_path, list).is_ok() {
                        let join_path = target.with_extension(format!(
                            "bwliss-join-{}-{:x}.mp4",
                            std::process::id(),
                            SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|duration| duration.as_micros() as u64)
                                .unwrap_or(0)
                        ));
                        let output = Command::new("ffmpeg")
                            .arg("-v")
                            .arg("error")
                            .arg("-y")
                            .arg("-f")
                            .arg("concat")
                            .arg("-safe")
                            .arg("0")
                            .arg("-i")
                            .arg(&list_path)
                            .arg("-c")
                            .arg("copy")
                            .arg("-movflags")
                            .arg("+faststart")
                            .arg(&join_path)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status();
                        let succeeded = matches!(output, Ok(status) if status.success());
                        if succeeded && fs::rename(&join_path, target).is_ok() {
                            joined = true;
                        } else {
                            let _ = fs::remove_file(&join_path);
                        }
                    }
                    let _ = fs::remove_file(&list_path);
                }
                if joined {
                    for segment in self.segments.iter().skip(1) {
                        let _ = fs::remove_file(segment);
                    }
                } else if self.last_error.is_none() {
                    self.last_error =
                        Some("The recording could not be put together".to_owned());
                }
            } else if let Some(only) = self.segments.first().cloned() {
                if only != *target && only.exists() {
                    let _ = fs::rename(only, target);
                }
            }
        }
        self.segments.clear();
        self.pending = None;
        self.started_at = None;
        self.banked = Duration::ZERO;
        self.countdown = 0;
        self.hidden = false;
        self.state = RecorderState::Idle;
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    /// JSON status matching `recorder status` in `Capture.qml`, for IPC/bar
    /// consumers.
    pub fn status_json(&self) -> String {
        serde_json::json!({
            "state": self.state.label(),
            "seconds": self.seconds,
            "file": self.file.as_ref().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
            "output": self.options.output.clone().unwrap_or_default(),
            "region": self.options.region.map(|region| serde_json::json!({
                "x": region.x,
                "y": region.y,
                "w": region.w,
                "h": region.h,
            })),
            "encoder": self.options.encoder.label().to_ascii_lowercase(),
            "mic": self.options.mic,
            "system": self.options.system,
            "parts": self.segments.len(),
        })
        .to_string()
    }
}

impl Drop for RecordingController {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let pid = self.child_pid.take().unwrap_or_else(|| child.id());
            let _ = send_sigint(pid);
            let mut exited = false;
            for _ in 0..30 {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        for segment in self.segments.drain(..) {
            let _ = fs::remove_file(segment);
        }
    }
}

/// Pure options derived from an overlay state, matching `Stage.record`.
pub fn recording_options_from_state(
    state: &OverlayState,
    output: Option<String>,
    settings: Option<&CaptureSettings>,
) -> RecordingOptions {
    let whole = state.has_selection()
        && state.selection.w >= state.viewport_width - 1.0
        && state.selection.h >= state.viewport_height - 1.0;
    let region = if state.has_selection() && !whole {
        Some(Rect {
            x: state.selection.x,
            y: state.selection.y,
            w: state.selection.w,
            h: state.selection.h,
        })
    } else {
        None
    };
    RecordingOptions {
        output,
        region,
        mic: state.mic,
        system: state.system,
        countdown: state.record_countdown,
        fps: settings.map(|s| s.record_fps).unwrap_or(state.record_fps),
        encoder: settings
            .map(|s| s.record_encoder)
            .unwrap_or(state.record_encoder),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingAction {
    CancelCountdown,
    TogglePause,
    ToggleMic,
    ToggleSystem,
    Stop,
    Hide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordingButton {
    pub action: RecordingAction,
    pub rect: Rect,
    pub icon: &'static str,
    pub label: &'static str,
    pub active: bool,
    pub danger: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordingHudLayout {
    pub outline: Option<Rect>,
    pub countdown: Option<Rect>,
    pub countdown_caption: Rect,
    pub pill: Rect,
    pub clock_chip: Rect,
    pub clock_text: String,
    pub buttons: Vec<RecordingButton>,
    pub saving: bool,
    pub tip_above: bool,
}

impl RecordingHudLayout {
    pub fn hit(&self, x: f32, y: f32) -> Option<RecordingAction> {
        if self.countdown.is_some_and(|rect| rect.contains(x, y))
            || (self.countdown.is_some() && self.countdown_caption.contains(x, y))
        {
            return Some(RecordingAction::CancelCountdown);
        }
        self.buttons
            .iter()
            .rev()
            .find(|button| button.rect.contains(x, y))
            .map(|button| button.action)
    }
}

pub fn compute_recording_hud_layout(
    controller: &RecordingController,
    viewport_width: f32,
    viewport_height: f32,
    look: &LookConfig,
    dock_band: f32,
) -> RecordingHudLayout {
    let region = controller
        .options
        .region
        .filter(|region| region.w >= 2.0 && region.h >= 2.0);
    let outline = region.map(|region| Rect {
        x: region.x - 4.0,
        y: region.y - 4.0,
        w: region.w + 8.0,
        h: region.h + 8.0,
    });
    let counting = controller.state == RecorderState::Countdown && controller.countdown > 0;
    let running = matches!(
        controller.state,
        RecorderState::Recording | RecorderState::Paused | RecorderState::Saving
    );
    let (countdown, countdown_caption) = if counting {
        let badge = look
            .dp(176.0)
            .min(viewport_width.max(96.0))
            .min(viewport_height.max(96.0))
            .max(96.0);
        let center = region
            .map(|region| {
                (
                    region.x + region.w * 0.5,
                    region.y + region.h * 0.5,
                )
            })
            .unwrap_or((viewport_width * 0.5, viewport_height * 0.5));
        let bx = (center.0 - badge * 0.5)
            .clamp(0.0, (viewport_width - badge).max(0.0))
            .round();
        let by = (center.1 - badge * 0.5 - look.dp(88.0))
            .clamp(0.0, (viewport_height - badge).max(0.0))
            .round();
        let caption_text = "Recording starts  ·  click to cancel";
        let caption_size = look.fs(13.0).max(9.0);
        let caption_w = text_width(caption_text, caption_size) + look.dp(28.0);
        let caption_h = look.dp(34.0).max(22.0);
        let caption = Rect {
            x: (center.0 - caption_w * 0.5)
                .clamp(0.0, (viewport_width - caption_w).max(0.0))
                .round(),
            y: (by + badge + look.dp(14.0))
                .clamp(0.0, (viewport_height - caption_h).max(0.0))
                .round(),
            w: caption_w.round(),
            h: caption_h.round(),
        };
        (
            Some(Rect {
                x: bx,
                y: by,
                w: badge.round(),
                h: badge.round(),
            }),
            caption,
        )
    } else {
        (None, Rect::default())
    };

    let saving = controller.state == RecorderState::Saving;
    let paused = controller.state == RecorderState::Paused;
    let clock_text = if saving {
        "Saving the recording…".to_owned()
    } else if paused {
        format!("Paused  {}", recording_clock(controller.seconds))
    } else {
        recording_clock(controller.seconds)
    };
    let clock_size = look.fs(13.0).max(9.0);
    let gap = look.dp(4.0).max(2.0);
    let pad = look.dp(8.0).max(4.0);
    let item = look.dp(40.0).max(28.0);
    let stop_w = (look.dp(24.0) + look.dp(18.0) + look.dp(6.0)
        + text_width("Stop", clock_size))
    .max(look.dp(64.0));
    let clock_w = if saving {
        look.dp(32.0).max(20.0) + look.dp(10.0) + text_width(&clock_text, clock_size)
    } else {
        look.dp(10.0)
            + look.dp(8.0)
            + text_width(&clock_text, clock_size)
            + look.dp(20.0)
    };
    let pill_h = look.dp(56.0).max(40.0);
    let pill_w = if saving {
        pad * 2.0 + clock_w
    } else {
        pad * 2.0 + clock_w + gap * 5.0 + item * 4.0 + stop_w
    };
    let rest_x = if let Some(region) = region {
        (region.x + region.w * 0.5 - pill_w * 0.5)
            .clamp(look.dp(14.0), (viewport_width - pill_w - look.dp(14.0)).max(look.dp(14.0)))
            .round()
    } else {
        ((viewport_width - pill_w) * 0.5)
            .max(look.dp(14.0))
            .round()
    };
    let rest_y = if let Some(region) = region {
        let below = region.y + region.h + look.dp(14.0);
        if below + pill_h <= viewport_height - look.dp(14.0) {
            below
        } else {
            let above = region.y - look.dp(14.0) - pill_h;
            if above >= look.dp(14.0) {
                above
            } else {
                region.y + region.h - pill_h - look.dp(14.0)
            }
        }
        .clamp(0.0, (viewport_height - pill_h).max(0.0))
        .round()
    } else {
        (viewport_height - dock_band - look.dp(40.0) - pill_h)
            .clamp(0.0, (viewport_height - pill_h).max(0.0))
            .round()
    };
    let pill = Rect {
        x: rest_x,
        y: rest_y,
        w: pill_w.round(),
        h: pill_h.round(),
    };
    let item_y = (pill.y + (pill.h - item) * 0.5).round();
    let mut buttons = Vec::new();
    let mut clock_chip = Rect::default();
    if !saving {
        clock_chip = Rect {
            x: (pill.x + pad).round(),
            y: item_y,
            w: (clock_w - look.dp(10.0) - look.dp(8.0) + look.dp(20.0)).round(),
            h: item.round(),
        };
        let mut cursor = clock_chip.x + clock_chip.w + gap;
        let mut push_button = |action: RecordingAction,
                               width: f32,
                               icon: &'static str,
                               label: &'static str,
                               active: bool,
                               danger: bool| {
            buttons.push(RecordingButton {
                action,
                rect: Rect {
                    x: cursor.round(),
                    y: item_y,
                    w: width.round(),
                    h: item.round(),
                },
                icon,
                label,
                active,
                danger,
            });
            cursor += width.round() + gap;
        };
        push_button(
            RecordingAction::TogglePause,
            item,
            if paused { "play_arrow" } else { "pause" },
            if paused { "Carry on" } else { "Pause" },
            false,
            false,
        );
        push_button(
            RecordingAction::ToggleMic,
            item,
            if controller.options.mic { "mic" } else { "mic_off" },
            if controller.options.mic {
                "The microphone is in it"
            } else {
                "The microphone is left out"
            },
            controller.options.mic,
            false,
        );
        push_button(
            RecordingAction::ToggleSystem,
            item,
            if controller.options.system {
                "volume_up"
            } else {
                "volume_off"
            },
            if controller.options.system {
                "What is playing is in it"
            } else {
                "What is playing is left out"
            },
            controller.options.system,
            false,
        );
        push_button(
            RecordingAction::Stop,
            stop_w,
            "stop",
            "Stop",
            false,
            true,
        );
        push_button(
            RecordingAction::Hide,
            item,
            "expand_more",
            "Tuck it into the bar",
            false,
            false,
        );
    }
    let tip_above = pill.y > viewport_height * 0.5;
    let _ = running;
    RecordingHudLayout {
        outline,
        countdown,
        countdown_caption,
        pill,
        clock_chip,
        clock_text,
        buttons,
        saving,
        tip_above,
    }
}

/// Scene of the recording HUD (countdown, region outline and control pill).
pub struct RecordingHudScene {
    pub items: Vec<ShotDrawItem>,
    pub layout: RecordingHudLayout,
}

pub fn build_recording_hud_scene(
    controller: &RecordingController,
    viewport_width: f32,
    viewport_height: f32,
    theme: &ThemePalette,
    look: &LookConfig,
    dock_band: f32,
) -> RecordingHudScene {
    let layout =
        compute_recording_hud_layout(controller, viewport_width, viewport_height, look, dock_band);
    let mut items = Vec::new();
    let counting = layout.countdown.is_some();
    if let Some(outline) = layout.outline {
        items.push(ShotDrawItem::Rect {
            x: outline.x,
            y: outline.y,
            w: outline.w,
            h: outline.h,
            radii: [3.0; 4],
            fill: [0.0, 0.0, 0.0, 0.0],
            border: Some((
                look.dp(2.0).max(1.5),
                with_alpha(rgba(theme.error, 1.0), if counting { 0.6 } else { 0.9 }),
            )),
        });
    }
    if let Some(badge) = layout.countdown {
        let radius = badge.w * 0.5;
        push_rect(
            &mut items,
            badge.x,
            badge.y + look.dp(6.0),
            badge.w,
            badge.h,
            radius,
            [0.0, 0.0, 0.0, 0.35],
        );
        push_rect(
            &mut items,
            badge.x,
            badge.y,
            badge.w,
            badge.h,
            radius,
            rgba(theme.primary, 1.0),
        );
        let number_size = look.fs(72.0).max(28.0).min(badge.h * 0.52);
        items.push(ShotDrawItem::Text {
            x: badge.x + badge.w * 0.5,
            y: text_vcenter(badge.y + badge.h * 0.5, number_size),
            text: controller.countdown.max(0).to_string(),
            size: number_size,
            weight: 640,
            color: rgba(theme.on_primary, 1.0),
            family: ShotTextFamily::Mono,
            anchor: ShotTextAnchor::Center,
        });
        let caption = layout.countdown_caption;
        items.push(ShotDrawItem::Rect {
            x: caption.x,
            y: caption.y,
            w: caption.w,
            h: caption.h,
            radii: [caption.h * 0.5; 4],
            fill: rgba(theme.surface_container, 1.0),
            border: Some((1.0, with_alpha(rgba(theme.on_surface, 1.0), 0.1))),
        });
        let caption_size = look.fs(13.0).max(9.0);
        items.push(ShotDrawItem::Text {
            x: caption.x + caption.w * 0.5,
            y: text_vcenter(caption.y + caption.h * 0.5, caption_size),
            text: "Recording starts  ·  click to cancel".to_owned(),
            size: caption_size,
            weight: 500,
            color: rgba(theme.on_surface, 1.0),
            family: ShotTextFamily::Sans,
            anchor: ShotTextAnchor::Center,
        });
    }
    let running = matches!(
        controller.state,
        RecorderState::Recording | RecorderState::Paused | RecorderState::Saving
    );
    if running && !controller.hidden {
        let pill = layout.pill;
        let is_light = luma_rgb(theme.surface) > 0.5;
        push_rect(
            &mut items,
            pill.x,
            pill.y + look.dp(4.0),
            pill.w,
            pill.h,
            pill.h * 0.5,
            [0.0, 0.0, 0.0, if is_light { 0.18 } else { 0.4 }],
        );
        items.push(ShotDrawItem::Rect {
            x: pill.x,
            y: pill.y,
            w: pill.w,
            h: pill.h,
            radii: [pill.h * 0.5; 4],
            fill: rgba(theme.surface_container, 1.0),
            border: Some((1.0, with_alpha(rgba(theme.on_surface, 1.0), 0.06))),
        });
        let clock_size = look.fs(13.0).max(9.0);
        if layout.saving {
            let spinner = look.dp(32.0).max(20.0);
            let sx = pill.x + look.dp(8.0);
            let sy = pill.y + (pill.h - spinner) * 0.5;
            items.push(ShotDrawItem::Rect {
                x: sx,
                y: sy,
                w: spinner,
                h: spinner,
                radii: [spinner * 0.5; 4],
                fill: [0.0, 0.0, 0.0, 0.0],
                border: Some((look.dp(3.0).max(2.0), rgba(theme.primary, 1.0))),
            });
            items.push(ShotDrawItem::Text {
                x: sx + spinner + look.dp(10.0),
                y: text_vcenter(pill.y + pill.h * 0.5, clock_size),
                text: layout.clock_text.clone(),
                size: clock_size,
                weight: 500,
                color: rgba(theme.on_surface, 1.0),
                family: ShotTextFamily::Sans,
                anchor: ShotTextAnchor::Start,
            });
        } else {
            let clock = layout.clock_chip;
            push_rect(
                &mut items,
                clock.x,
                clock.y,
                clock.w,
                clock.h,
                clock.h * 0.5,
                rgba(theme.error_container, 1.0),
            );
            let paused = controller.state == RecorderState::Paused;
            let dot = look.dp(10.0).max(6.0);
            let dot_x = clock.x + look.dp(10.0);
            let dot_y = clock.y + (clock.h - dot) * 0.5;
            items.push(ShotDrawItem::Rect {
                x: dot_x,
                y: dot_y,
                w: dot,
                h: dot,
                radii: [dot * 0.5; 4],
                fill: if paused {
                    rgba(theme.on_error_container, 1.0)
                } else {
                    rgba(theme.error, 1.0)
                },
                border: None,
            });
            items.push(ShotDrawItem::Text {
                x: dot_x + dot + look.dp(8.0),
                y: text_vcenter(clock.y + clock.h * 0.5, clock_size),
                text: layout.clock_text.clone(),
                size: clock_size,
                weight: 500,
                color: rgba(theme.on_error_container, 1.0),
                family: ShotTextFamily::Mono,
                anchor: ShotTextAnchor::Start,
            });
        }
        for button in &layout.buttons {
            let rect = button.rect;
            if button.danger {
                push_rect(
                    &mut items,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    rect.h * 0.5,
                    rgba(theme.error, 1.0),
                );
                let icon_size = look.dp(18.0).max(12.0);
                let gap = look.dp(6.0);
                let label_w = text_width(button.label, clock_size);
                let content_w = icon_size + gap + label_w;
                let content_x = rect.x + (rect.w - content_w) * 0.5;
                let center_y = rect.y + rect.h * 0.5;
                items.push(ShotDrawItem::Icon {
                    name: button.icon.to_owned(),
                    x: content_x,
                    y: center_y - icon_size * 0.5,
                    size: icon_size,
                    color: rgba(theme.on_error, 1.0),
                    alpha: 1.0,
                });
                items.push(ShotDrawItem::Text {
                    x: content_x + icon_size + gap,
                    y: text_vcenter(center_y, clock_size),
                    text: button.label.to_owned(),
                    size: clock_size,
                    weight: 600,
                    color: rgba(theme.on_error, 1.0),
                    family: ShotTextFamily::Sans,
                    anchor: ShotTextAnchor::Start,
                });
            } else {
                if button.active {
                    push_rect(
                        &mut items,
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        look.rad(16.0).max(8.0),
                        rgba(theme.secondary_container, 1.0),
                    );
                }
                let icon_size = look.dp(22.0).max(14.0);
                items.push(ShotDrawItem::Icon {
                    name: button.icon.to_owned(),
                    x: rect.x + (rect.w - icon_size) * 0.5,
                    y: rect.y + (rect.h - icon_size) * 0.5,
                    size: icon_size,
                    color: if button.active {
                        rgba(theme.on_secondary_container, 1.0)
                    } else {
                        rgba(theme.on_surface_variant, 1.0)
                    },
                    alpha: 1.0,
                });
            }
        }
    }
    RecordingHudScene { items, layout }
}

pub fn recording_indicator_label(controller: &RecordingController) -> Option<String> {
    match controller.state {
        RecorderState::Recording => Some(recording_clock(controller.seconds)),
        RecorderState::Paused => Some(format!("Paused {}", recording_clock(controller.seconds))),
        RecorderState::Saving => Some("Saving…".to_owned()),
        RecorderState::Idle | RecorderState::Countdown => None,
    }
}

/// Width of the compact recording pill indicator used by the bar/status area.
pub fn recording_indicator_width(controller: &RecordingController, look: &LookConfig) -> f32 {
    let Some(label) = recording_indicator_label(controller) else {
        return 0.0;
    };
    let text_size = look.fs(12.0).max(9.0);
    let dot = look.dp(10.0).max(6.0);
    let pad = look.dp(12.0);
    let h = look.dp(32.0).max(20.0);
    (pad * 2.0 + dot + look.dp(8.0) + text_width(&label, text_size)).max(h)
}

/// Applies a HUD control click to the recorder controller.
pub fn apply_recording_action(
    controller: &mut RecordingController,
    action: RecordingAction,
) -> bool {
    match action {
        RecordingAction::CancelCountdown => {
            let was = controller.state == RecorderState::Countdown;
            controller.cancel();
            was
        }
        RecordingAction::TogglePause => controller.toggle_pause(),
        RecordingAction::ToggleMic => {
            controller.set_mic(!controller.options.mic);
            true
        }
        RecordingAction::ToggleSystem => {
            controller.set_system(!controller.options.system);
            true
        }
        RecordingAction::Stop => controller.stop(),
        RecordingAction::Hide => {
            if controller.state.live() {
                controller.hidden = true;
                true
            } else {
                false
            }
        }
    }
}

/// Compact recording pill (dot + elapsed clock) for the bar/privacy pill.
pub fn build_recording_indicator_scene(
    controller: &RecordingController,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Vec<ShotDrawItem> {
    let Some(label) = recording_indicator_label(controller) else {
        return Vec::new();
    };
    let width = recording_indicator_width(controller, look);
    let height = look.dp(32.0).max(20.0);
    let text_size = look.fs(12.0).max(9.0);
    let dot = look.dp(10.0).max(6.0);
    let pad = look.dp(12.0);
    let paused = controller.state == RecorderState::Paused;
    let mut items = Vec::new();
    items.push(ShotDrawItem::Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
        radii: [height * 0.5; 4],
        fill: rgba(theme.error_container, 1.0),
        border: None,
    });
    items.push(ShotDrawItem::Rect {
        x: pad,
        y: (height - dot) * 0.5,
        w: dot,
        h: dot,
        radii: [dot * 0.5; 4],
        fill: if paused {
            rgba(theme.on_error_container, 1.0)
        } else {
            rgba(theme.error, 1.0)
        },
        border: None,
    });
    items.push(ShotDrawItem::Text {
        x: pad + dot + look.dp(8.0),
        y: text_vcenter(height * 0.5, text_size),
        text: label,
        size: text_size,
        weight: 600,
        color: rgba(theme.on_error_container, 1.0),
        family: ShotTextFamily::Mono,
        anchor: ShotTextAnchor::Start,
    });
    items
}
