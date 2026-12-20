// SPDX-License-Identifier: LicenseRef-Unknown
//! Bwliss Screenshot core: frozen frames, selection/window targeting,
//! annotations, OCR/pins, recording state and Material 3 overlay draw lists.
//! The shell hosts the Wayland overlay surface; this crate owns the reusable
//! capture and interaction logic plus a standalone CLI.

pub mod screenshot;
pub use screenshot::*;
