// SPDX-License-Identifier: BSD-3-Clause
//! Standalone Bwliss Screenshot CLI: freeze a Wayland output with.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bwliss_screenshot::{
    freeze_screen, save_png, screenshots_dir_from_env, FrozenImage, ScreenshotError,
    SystemCommandRunner,
};

const HELP: &str = "\
bwliss-screenshot — Bwliss Screenshot capture core

usage:
  bwliss-screenshot capture --out <file.png> [--output <wl-output>]
  bwliss-screenshot capture --save [--output <wl-output>] [--dir <folder>]
  bwliss-screenshot crop <in.png> <out.png> <x> <y> <w> <h>
  bwliss-screenshot info <in.png>
  bwliss-screenshot --version";

fn capture(
    output: Option<&str>,
    dest: Option<&Path>,
    save_dir: Option<&Path>,
) -> Result<(), String> {
    let temp = std::env::temp_dir().join(format!(
        "bwliss-screenshot-freeze-{}.png",
        std::process::id()
    ));
    let image = freeze_screen(&SystemCommandRunner, output, &temp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&temp);
    if let Some(dir) = save_dir {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let path = save_png(dir, stamp, &image).map_err(|e| e.to_string())?;
        println!("{}", path.display());
    } else if let Some(dest) = dest {
        image.write_png(dest).map_err(|e| e.to_string())?;
        println!("{}", dest.display());
    } else {
        return Err("capture needs --out FILE or --save".into());
    }
    Ok(())
}

fn crop(input: &Path, output: &Path, values: &[String]) -> Result<(), ScreenshotError> {
    if values.len() != 4 {
        return Err(ScreenshotError::new("crop needs x y w h"));
    }
    let parse = |value: &str| {
        value
            .parse::<u32>()
            .map_err(|_| ScreenshotError::new(format!("invalid number `{value}`")))
    };
    let x = parse(&values[0])?;
    let y = parse(&values[1])?;
    let w = parse(&values[2])?;
    let h = parse(&values[3])?;
    let image = FrozenImage::load_png(input)?;
    let cropped = image.crop(x, y, w, h)?;
    cropped.write_png(output)?;
    println!(
        "{} ({}x{})",
        output.display(),
        cropped.width,
        cropped.height
    );
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") | None => {
            println!("{HELP}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("bwliss-screenshot {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("info") => {
            let path = args.get(1).ok_or("info needs a PNG path")?;
            let image = FrozenImage::load_png(Path::new(path)).map_err(|e| e.to_string())?;
            let pixel = image.rgb_for_logical(
                image.width as f32 / 2.0,
                image.height as f32 / 2.0,
                1.0,
                1.0,
            );
            println!("{}x{} rgba (center {:?})", image.width, image.height, pixel);
            Ok(())
        }
        Some("crop") => {
            if args.len() != 8 {
                return Err(
                    "usage: bwliss-screenshot crop <in.png> <out.png> <x> <y> <w> <h>".into(),
                );
            }
            crop(Path::new(&args[1]), Path::new(&args[2]), &args[3..7]).map_err(|e| e.to_string())
        }
        Some("capture") => {
            let mut out: Option<PathBuf> = None;
            let mut dir: Option<PathBuf> = None;
            let mut output: Option<String> = None;
            let mut save = false;
            let mut iter = args.iter().skip(1);
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--out" => out = Some(PathBuf::from(iter.next().ok_or("--out needs a path")?)),
                    "--dir" => dir = Some(PathBuf::from(iter.next().ok_or("--dir needs a path")?)),
                    "--output" => {
                        output = Some(iter.next().ok_or("--output needs a name")?.to_string())
                    }
                    "--save" => save = true,
                    other => return Err(format!("unknown capture argument `{other}`")),
                }
            }
            let save_dir = if save {
                Some(dir.unwrap_or_else(|| {
                    screenshots_dir_from_env().unwrap_or_else(|_| PathBuf::from("."))
                }))
            } else {
                None
            };
            capture(output.as_deref(), out.as_deref(), save_dir.as_deref())
        }
        Some(other) => Err(format!("unknown argument `{other}` (try --help)")),
    }
}

fn main() -> ExitCode {
    glint::motion::set_active_style(glint::motion::read_prefs_animation_style());
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            atomical::log_error!("bwliss-screenshot: {err}");
            ExitCode::FAILURE
        }
    }
}
