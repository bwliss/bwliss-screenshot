# Bwliss Screenshot

Bwliss Screenshot is the native freeze-frame screenshot engine and standalone
CLI behind Bwliss's capture overlay (Lucidshot parity):

- `FrozenImage`: bounded PNG decode/encode, crop, logical-to-physical sampling.
- Window/monitor targeting from Kit IPC (`CaptureMonitor`, `CaptureWindow`).
- Interactive `OverlayState`: selection, move/resize handles, loupe, colour
  picker, annotations (pen, arrow, rectangle, ellipse, text, blur/pixelate),
  undo/redo, OCR text extraction, pins, delayed capture, screen recording
  controller and HUD, plus Material 3 overlay draw lists.
- CLI: `capture` via `grim`, collision-safe `--save`, `crop` and `info`.

## Build and run

Requires sibling `libglint`, `configure-system` and `bwliss-core` checkouts.

```sh
cargo test --offline
cargo build --release
./target/release/bwliss-screenshot --help
./target/release/bwliss-screenshot capture --out shot.png
./target/release/bwliss-screenshot crop shot.png region.png 10 10 320 180
```

The interactive Wayland overlay surface is currently hosted by the Bwliss
shell (`src/screenshot_view.rs`, `src/wayland/capture.rs`); this crate owns
the reusable core and CLI. Moving the overlay surface into this binary is the
remaining extraction step.
