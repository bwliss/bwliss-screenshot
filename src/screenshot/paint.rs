// SPDX-License-Identifier: BSD-3-Clause
//! Annotation compositing onto frozen capture images.

use super::*;

// ---------------------------------------------------------------------------
// Annotation compositing, OCR, pins, recording and capture settings
// ---------------------------------------------------------------------------

pub fn blend_coverage(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let alpha = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if alpha <= 0.0 {
        return;
    }
    let index = ((y as u32 * width + x as u32) * 4) as usize;
    if index + 3 >= pixels.len() {
        return;
    }
    for channel in 0..3 {
        let dst = f32::from(pixels[index + channel]);
        let src = f32::from(rgb[channel]);
        pixels[index + channel] = (dst + (src - dst) * alpha).round().clamp(0.0, 255.0) as u8;
    }
}

pub fn distance_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-6 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0);
    let qx = ax + dx * t;
    let qy = ay + dy * t;
    (px - qx).hypot(py - qy)
}

pub fn draw_segment_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    a: Point,
    b: Point,
    stroke_width: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let radius = (stroke_width * 0.5).max(0.5);
    let min_x = (a.x.min(b.x) - radius - 1.0).floor().max(0.0) as i32;
    let max_x = (a.x.max(b.x) + radius + 1.0).ceil().min(width as f32 - 1.0) as i32;
    let min_y = (a.y.min(b.y) - radius - 1.0).floor().max(0.0) as i32;
    let max_y = (a.y.max(b.y) + radius + 1.0)
        .ceil()
        .min(height as f32 - 1.0) as i32;
    if max_x < min_x || max_y < min_y {
        return;
    }
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dist = distance_to_segment(x as f32 + 0.5, y as f32 + 0.5, a.x, a.y, b.x, b.y);
            let coverage = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_coverage(pixels, width, height, x, y, rgb, alpha * coverage);
            }
        }
    }
}

pub fn draw_path_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    points: &[Point],
    stroke_width: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        draw_segment_on_crop(
            pixels,
            width,
            height,
            points[0],
            points[0],
            stroke_width,
            rgb,
            alpha,
        );
        return;
    }
    for pair in points.windows(2) {
        draw_segment_on_crop(
            pixels,
            width,
            height,
            pair[0],
            pair[1],
            stroke_width,
            rgb,
            alpha,
        );
    }
}

pub fn point_in_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    let sign = |p1: Point, p2: Point, p3: Point| -> f32 {
        (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y)
    };
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

pub fn draw_triangle_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    a: Point,
    b: Point,
    c: Point,
    rgb: [u8; 3],
    alpha: f32,
) {
    let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as i32;
    let max_x = a.x.max(b.x).max(c.x).ceil().min(width as f32 - 1.0) as i32;
    let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as i32;
    let max_y = a.y.max(b.y).max(c.y).ceil().min(height as f32 - 1.0) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let mut hits = 0;
            for sy in [0.25f32, 0.75] {
                for sx in [0.25f32, 0.75] {
                    let point = Point {
                        x: x as f32 + sx,
                        y: y as f32 + sy,
                    };
                    if point_in_triangle(point, a, b, c) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                blend_coverage(
                    pixels,
                    width,
                    height,
                    x,
                    y,
                    rgb,
                    alpha * (hits as f32 / 4.0),
                );
            }
        }
    }
}

pub fn draw_rounded_rect_stroke_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radius: f32,
    stroke_width: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let half_w = rect.w * 0.5;
    let half_h = rect.h * 0.5;
    let center = rect.center();
    let radius = radius.clamp(0.0, half_w.min(half_h));
    let reach = stroke_width * 0.5 + 1.0;
    let min_x = (rect.x - reach).floor().max(0.0) as i32;
    let max_x = (rect.x + rect.w + reach).ceil().min(width as f32 - 1.0) as i32;
    let min_y = (rect.y - reach).floor().max(0.0) as i32;
    let max_y = (rect.y + rect.h + reach).ceil().min(height as f32 - 1.0) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5 - center.x;
            let py = y as f32 + 0.5 - center.y;
            let qx = px.abs() - (half_w - radius);
            let qy = py.abs() - (half_h - radius);
            let outside = qx.max(0.0).hypot(qy.max(0.0));
            let inside = qx.max(qy).min(0.0);
            let sdf = outside + inside - radius;
            let coverage = (stroke_width * 0.5 + 0.5 - sdf.abs()).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_coverage(pixels, width, height, x, y, rgb, alpha * coverage);
            }
        }
    }
}

pub fn draw_filled_rounded_rect_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radius: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let half_w = rect.w * 0.5;
    let half_h = rect.h * 0.5;
    let center = rect.center();
    let radius = radius.clamp(0.0, half_w.min(half_h));
    let min_x = rect.x.floor().max(0.0) as i32;
    let max_x = (rect.x + rect.w).ceil().min(width as f32 - 1.0) as i32;
    let min_y = rect.y.floor().max(0.0) as i32;
    let max_y = (rect.y + rect.h).ceil().min(height as f32 - 1.0) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5 - center.x;
            let py = y as f32 + 0.5 - center.y;
            let qx = px.abs() - (half_w - radius);
            let qy = py.abs() - (half_h - radius);
            let sdf = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let coverage = (0.5 - sdf).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_coverage(pixels, width, height, x, y, rgb, alpha * coverage);
            }
        }
    }
}

pub fn draw_ellipse_stroke_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    stroke_width: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let rx = rect.w * 0.5;
    let ry = rect.h * 0.5;
    if rx < 0.5 || ry < 0.5 {
        return;
    }
    let center = rect.center();
    let reach = stroke_width * 0.5 + 1.0;
    let min_x = (rect.x - reach).floor().max(0.0) as i32;
    let max_x = (rect.x + rect.w + reach).ceil().min(width as f32 - 1.0) as i32;
    let min_y = (rect.y - reach).floor().max(0.0) as i32;
    let max_y = (rect.y + rect.h + reach).ceil().min(height as f32 - 1.0) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 + 0.5 - center.x;
            let dy = y as f32 + 0.5 - center.y;
            let nx = dx / rx;
            let ny = dy / ry;
            let f = nx * nx + ny * ny - 1.0;
            let gx = 2.0 * dx / (rx * rx);
            let gy = 2.0 * dy / (ry * ry);
            let gradient = gx.hypot(gy).max(1e-4);
            let dist = f.abs() / gradient;
            let coverage = (stroke_width * 0.5 + 0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_coverage(pixels, width, height, x, y, rgb, alpha * coverage);
            }
        }
    }
}

pub fn pixelate_region_on_crop(pixels: &mut [u8], width: u32, height: u32, rect: Rect, block: u32) {
    let x0 = rect.x.floor().max(0.0) as u32;
    let y0 = rect.y.floor().max(0.0) as u32;
    let x1 = (rect.x + rect.w).ceil().clamp(0.0, width as f32) as u32;
    let y1 = (rect.y + rect.h).ceil().clamp(0.0, height as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let block = block.max(4);
    let mut by = y0;
    while by < y1 {
        let block_y1 = (by + block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let block_x1 = (bx + block).min(x1);
            let mut sum = [0u64; 3];
            let mut count = 0u64;
            for y in by..block_y1 {
                for x in bx..block_x1 {
                    let index = ((y * width + x) * 4) as usize;
                    sum[0] += u64::from(pixels[index]);
                    sum[1] += u64::from(pixels[index + 1]);
                    sum[2] += u64::from(pixels[index + 2]);
                    count += 1;
                }
            }
            if count > 0 {
                let avg = [
                    (sum[0] / count) as u8,
                    (sum[1] / count) as u8,
                    (sum[2] / count) as u8,
                ];
                for y in by..block_y1 {
                    for x in bx..block_x1 {
                        let index = ((y * width + x) * 4) as usize;
                        pixels[index] = avg[0];
                        pixels[index + 1] = avg[1];
                        pixels[index + 2] = avg[2];
                        pixels[index + 3] = 255;
                    }
                }
            }
            bx = block_x1;
        }
        by = block_y1;
    }
}

pub struct RasterGlyphMask {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    mask: Vec<u8>,
}

pub fn rasterize_text_masks(
    text: &str,
    size: f32,
    weight: u16,
    base_x: f32,
    base_y: f32,
) -> Vec<RasterGlyphMask> {
    if text.is_empty() || size <= 0.0 || text.len() > 4096 {
        return Vec::new();
    }
    let size = size.max(1.0);
    let sources = vec![
        fontdb::Source::Binary(Arc::new(BUNDLED_SANS_FONT.to_vec())),
        fontdb::Source::Binary(Arc::new(BUNDLED_UI_FONT.to_vec())),
    ];
    let mut font_system = FontSystem::new_with_fonts(sources);
    let metrics = Metrics::new(size, size * LINE_HEIGHT_FACTOR);
    let mut buffer = Buffer::new(&mut font_system, metrics);
    buffer.set_wrap(&mut font_system, Wrap::None);
    buffer.set_size(&mut font_system, None, None);
    let attrs = Attrs::new()
        .family(Family::Name("Google Sans Flex"))
        .weight(Weight(weight))
        .color(CosmicColor::rgba(255, 255, 255, 255));
    buffer.set_text(&mut font_system, text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut font_system, true);
    let mut swash = SwashCache::new();
    let mut masks = Vec::new();
    for run in buffer.layout_runs() {
        let line_y = base_y + run.line_y;
        for glyph in run.glyphs.iter() {
            if glyph.glyph_id == 0 {
                continue;
            }
            let physical = glyph.physical((base_x, line_y), 1.0);
            let key = physical.cache_key;
            let (placement, width, height, content, data) = {
                let Some(image) = swash.get_image(&mut font_system, key) else {
                    continue;
                };
                (
                    image.placement,
                    image.placement.width,
                    image.placement.height,
                    image.content,
                    image.data.clone(),
                )
            };
            if width == 0 || height == 0 {
                continue;
            }
            let mask = match content {
                SwashContent::Mask => data,
                SwashContent::Color => data
                    .chunks_exact(4)
                    .map(|pixel| pixel[3])
                    .collect::<Vec<u8>>(),
                SwashContent::SubpixelMask => continue,
            };
            if mask.len() < (width * height) as usize {
                continue;
            }
            masks.push(RasterGlyphMask {
                x: physical.x + placement.left,
                y: physical.y - placement.top,
                width,
                height,
                mask,
            });
        }
    }
    masks
}

pub fn draw_masks_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    masks: &[RasterGlyphMask],
    offset: (i32, i32),
    rgb: [u8; 3],
    alpha: f32,
) {
    for glyph in masks {
        for row in 0..glyph.height {
            for col in 0..glyph.width {
                let coverage = f32::from(glyph.mask[(row * glyph.width + col) as usize]) / 255.0;
                if coverage <= 0.0 {
                    continue;
                }
                blend_coverage(
                    pixels,
                    width,
                    height,
                    glyph.x + offset.0 + col as i32,
                    glyph.y + offset.1 + row as i32,
                    rgb,
                    alpha * coverage,
                );
            }
        }
    }
}

pub fn draw_text_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    rgb: [u8; 3],
    weight: u16,
    centered: Option<Point>,
) {
    if let Some(center) = centered {
        draw_centered_text_on_crop(pixels, width, height, text, center, size, rgb, weight);
        return;
    }
    let masks = rasterize_text_masks(text, size, weight, x, y);
    stroke_text_masks(pixels, width, height, &masks, rgb);
}

pub fn stroke_text_masks(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    masks: &[RasterGlyphMask],
    rgb: [u8; 3],
) {
    if masks.is_empty() {
        return;
    }
    let light_ink = luma_rgb(rgb) > 0.6;
    let outline = if light_ink {
        [0u8, 0, 0]
    } else {
        [255u8, 255, 255]
    };
    let outline_alpha = if light_ink { 0.6 } else { 0.75 };
    for (dx, dy) in [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
        (1, 1),
    ] {
        draw_masks_on_crop(
            pixels,
            width,
            height,
            masks,
            (dx, dy),
            outline,
            outline_alpha,
        );
    }
    draw_masks_on_crop(pixels, width, height, masks, (0, 0), rgb, 1.0);
}

pub fn draw_centered_text_on_crop(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    text: &str,
    center: Point,
    size: f32,
    rgb: [u8; 3],
    weight: u16,
) {
    let masks = rasterize_text_masks(text, size, weight, 0.0, 0.0);
    if masks.is_empty() {
        return;
    }
    let min_x = masks.iter().map(|g| g.x).min().unwrap_or(0);
    let max_x = masks
        .iter()
        .map(|g| g.x + g.width as i32)
        .max()
        .unwrap_or(0);
    let min_y = masks.iter().map(|g| g.y).min().unwrap_or(0);
    let max_y = masks
        .iter()
        .map(|g| g.y + g.height as i32)
        .max()
        .unwrap_or(0);
    let dx = center.x.round() as i32 - (min_x + max_x) / 2;
    let dy = center.y.round() as i32 - (min_y + max_y) / 2;
    let shifted: Vec<RasterGlyphMask> = masks
        .into_iter()
        .map(|mut glyph| {
            glyph.x += dx;
            glyph.y += dy;
            glyph
        })
        .collect();
    stroke_text_masks(pixels, width, height, &shifted, rgb);
}

pub fn draw_annotation_on_crop(
    cropped: &mut FrozenImage,
    annotation: &Annotation,
    state: &OverlayState,
) {
    let capture = state.capture_pixels();
    let sx = state.image_width as f32 / state.viewport_width.max(1.0);
    let sy = state.image_height as f32 / state.viewport_height.max(1.0);
    let scale = ((sx + sy) * 0.5).max(0.01);
    let map = |point: Point| Point {
        x: point.x * sx - capture.x as f32,
        y: point.y * sy - capture.y as f32,
    };
    let width = cropped.width;
    let height = cropped.height;
    let pixels = &mut cropped.pixels;
    let color = annotation.color;
    let size = (annotation.size * scale).max(1.0);
    match annotation.tool {
        AnnotationTool::Move => {}
        AnnotationTool::Pen | AnnotationTool::Highlighter => {
            let alpha = if annotation.tool == AnnotationTool::Highlighter {
                0.42
            } else {
                1.0
            };
            let points: Vec<Point> = if annotation.points.is_empty() {
                vec![annotation.start]
            } else {
                annotation.points.iter().map(|p| map(*p)).collect()
            };
            draw_path_on_crop(pixels, width, height, &points, size, color, alpha);
        }
        AnnotationTool::Arrow => {
            let start = map(annotation.start);
            let end = map(annotation.end);
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            let length = dx.hypot(dy);
            if length < 1.0 {
                return;
            }
            let ux = dx / length;
            let uy = dy / length;
            let nx = -uy;
            let ny = ux;
            let head = (length * 0.6).min((14.0 * scale).max(size * 3.4));
            let wide = head * 0.92;
            let base_x = end.x - ux * head;
            let base_y = end.y - uy * head;
            let neck = Point {
                x: end.x - ux * head * 0.7,
                y: end.y - uy * head * 0.7,
            };
            draw_segment_on_crop(pixels, width, height, start, neck, size, color, 1.0);
            draw_triangle_on_crop(
                pixels,
                width,
                height,
                end,
                Point {
                    x: base_x + nx * wide * 0.5,
                    y: base_y + ny * wide * 0.5,
                },
                Point {
                    x: base_x - nx * wide * 0.5,
                    y: base_y - ny * wide * 0.5,
                },
                color,
                1.0,
            );
        }
        AnnotationTool::Rect => {
            let box_rect = annotation.box_rect();
            let mapped = Rect {
                x: box_rect.x * sx - capture.x as f32,
                y: box_rect.y * sy - capture.y as f32,
                w: box_rect.w * sx,
                h: box_rect.h * sy,
            };
            let radius = (6.0 * scale + size).min(mapped.w.min(mapped.h) * 0.5);
            draw_rounded_rect_stroke_on_crop(
                pixels, width, height, mapped, radius, size, color, 1.0,
            );
        }
        AnnotationTool::Oval => {
            let box_rect = annotation.box_rect();
            let mapped = Rect {
                x: box_rect.x * sx - capture.x as f32,
                y: box_rect.y * sy - capture.y as f32,
                w: box_rect.w * sx,
                h: box_rect.h * sy,
            };
            draw_ellipse_stroke_on_crop(pixels, width, height, mapped, size, color, 1.0);
        }
        AnnotationTool::Text => {
            if annotation.text.is_empty() {
                return;
            }
            let point = map(annotation.start);
            draw_text_on_crop(
                pixels,
                width,
                height,
                &annotation.text,
                point.x + 2.0 * scale,
                point.y + 2.0 * scale,
                (annotation.size * scale).max(8.0),
                color,
                700,
                None,
            );
        }
        AnnotationTool::Step => {
            let center = map(annotation.start);
            let radius = size * 0.5;
            let rect = Rect {
                x: center.x - radius,
                y: center.y - radius,
                w: size,
                h: size,
            };
            draw_filled_rounded_rect_on_crop(pixels, width, height, rect, radius, color, 1.0);
            let light_ink = luma_rgb(color) > 0.6;
            let (ring, ring_alpha) = if light_ink {
                ([0u8, 0, 0], 0.35)
            } else {
                ([255u8, 255, 255], 0.85)
            };
            draw_ellipse_stroke_on_crop(
                pixels,
                width,
                height,
                rect,
                (size * 0.07).max(1.5),
                ring,
                ring_alpha,
            );
            let number_rgb = if light_ink {
                [0x1b, 0x1b, 0x1f]
            } else {
                [255, 255, 255]
            };
            draw_centered_text_on_crop(
                pixels,
                width,
                height,
                &annotation.number.to_string(),
                center,
                (size * 0.5).max(8.0),
                number_rgb,
                700,
            );
        }
        AnnotationTool::Redact => {
            let box_rect = annotation.box_rect();
            let mapped = Rect {
                x: box_rect.x * sx - capture.x as f32,
                y: box_rect.y * sy - capture.y as f32,
                w: box_rect.w * sx,
                h: box_rect.h * sy,
            };
            let block = (annotation.size.max(4.0) * scale).max(4.0).round() as u32;
            pixelate_region_on_crop(pixels, width, height, mapped, block);
        }
    }
}

/// Crops the selection and composes all annotation marks (when any) into the
/// resulting image.
pub fn compose_annotations(
    image: &FrozenImage,
    state: &OverlayState,
) -> Result<FrozenImage, ScreenshotError> {
    let rect = state.capture_pixels();
    let mut cropped = image.crop(rect.x, rect.y, rect.w, rect.h)?;
    if state.annotations.is_empty() {
        return Ok(cropped);
    }
    for annotation in &state.annotations {
        draw_annotation_on_crop(&mut cropped, annotation, state);
    }
    Ok(cropped)
}
