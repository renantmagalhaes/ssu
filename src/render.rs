//! All edits are rasterized in source pixels for both preview and export.
use crate::document::{Mark, Scene, Tool};
use ab_glyph::{Font, FontRef, ScaleFont, point};
use eframe::egui::{Color32, Pos2, Vec2, vec2};
use image::{RgbaImage, imageops};
use tiny_skia::{
    FillRule, IntSize, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

pub fn flatten(source: &RgbaImage, scene: &Scene) -> RgbaImage {
    let area = scene.crop;
    let (w, h) = (area.width() as u32, area.height() as u32);
    let mut image =
        imageops::crop_imm(source, area.left() as u32, area.top() as u32, w, h).to_image();
    if scene.marks.is_empty() {
        return image;
    }
    for mark in &scene.marks {
        draw(&mut image, mark, area.min);
    }
    image
}

fn privacy(image: &mut RgbaImage, mark: &Mark, origin: Pos2) {
    let area = mark.bounds().translate(-origin.to_vec2());
    let x = area.left().floor() as u32;
    let y = area.top().floor() as u32;
    let w = (area.right().ceil() as u32)
        .min(image.width())
        .saturating_sub(x);
    let h = (area.bottom().ceil() as u32)
        .min(image.height())
        .saturating_sub(y);
    if w == 0 || h == 0 {
        return;
    }
    let part = imageops::crop_imm(image, x, y, w, h).to_image();
    let result = if mark.tool == Tool::Blur {
        imageops::fast_blur(&part, mark.width)
    } else {
        let block = mark.width.max(2.) as u32;
        let small = imageops::resize(
            &part,
            (w / block).max(1),
            (h / block).max(1),
            imageops::FilterType::Triangle,
        );
        imageops::resize(&small, w, h, imageops::FilterType::Nearest)
    };
    imageops::replace(image, &result, x.into(), y.into());
}

pub fn draw(image: &mut RgbaImage, mark: &Mark, origin: Pos2) {
    use Tool::*;
    if matches!(mark.tool, Blur | Pixelate) {
        return privacy(image, mark, origin);
    }
    if mark.tool == Text {
        text(
            image,
            &mark.text,
            mark.points[0] - origin.to_vec2(),
            mark.width,
            mark.color,
        );
        return;
    }
    // Only convert the affected pixels to premultiplied RGBA. For a small
    // annotation this also keeps replay cheap on multi-monitor screenshots.
    if mark.tool != Spotlight {
        let pad = if mark.tool == Arrow {
            mark.width * 2. + 5.
        } else {
            mark.width * 0.5 + 2.
        };
        let r = mark.bounds().translate(-origin.to_vec2()).expand(pad);
        let x = r.left().floor() as u32;
        let y = r.top().floor() as u32;
        let w = (r.right().ceil() as u32)
            .min(image.width())
            .saturating_sub(x);
        let h = (r.bottom().ceil() as u32)
            .min(image.height())
            .saturating_sub(y);
        if w == 0 || h == 0 {
            return;
        }
        if w != image.width() || h != image.height() {
            let mut patch = imageops::crop_imm(image, x, y, w, h).to_image();
            draw_shape(&mut patch, mark, origin + vec2(x as f32, y as f32));
            imageops::replace(image, &patch, x.into(), y.into());
            return;
        }
    }
    draw_shape(image, mark, origin);
}

fn draw_shape(image: &mut RgbaImage, mark: &Mark, origin: Pos2) {
    use Tool::*;
    let area = mark.bounds().translate(-origin.to_vec2());
    let center = if mark.tool == Number {
        mark.number_center()
    } else {
        mark.points[0]
    };
    let a = center - origin.to_vec2();
    let b = mark.points[1] - origin.to_vec2();

    let size = IntSize::from_wh(image.width(), image.height()).unwrap();
    // tiny-skia operates on premultiplied RGBA.
    let mut bytes = std::mem::take(image).into_raw();
    for p in bytes.as_chunks_mut::<4>().0 {
        let alpha = p[3] as u16;
        if alpha != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u16 * alpha + 127) / 255) as u8;
            }
        }
    }
    let mut pix = Pixmap::from_vec(bytes, size).unwrap();
    let mut paint = Paint::default();
    let c = mark.color;
    let alpha = if mark.tool == Highlight { 100 } else { 255 };
    paint.set_color_rgba8(c.r(), c.g(), c.b(), alpha);
    let stroke = Stroke {
        width: mark.width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    let rect = Rect::from_ltrb(area.left(), area.top(), area.right(), area.bottom());
    let mut fill = mark.filled;
    let mut rule = FillRule::Winding;
    let path = match mark.tool {
        Arrow | Line => {
            fill = false;
            let mut path = PathBuilder::new();
            path.move_to(a.x, a.y);
            let mut end = b;
            if mark.tool == Arrow {
                let (axis, side) = mark.arrow_head();
                let l = b - axis + side;
                let r = b - axis - side;
                let mut head = PathBuilder::new();
                head.move_to(b.x, b.y);
                head.line_to(l.x, l.y);
                head.line_to(r.x, r.y);
                head.close();
                if let Some(head) = head.finish() {
                    pix.fill_path(&head, &paint, rule, Transform::identity(), None);
                }
                end = b - axis * 0.85;
            }
            path.line_to(end.x, end.y);
            path.finish()
        }
        Rectangle => rect.map(PathBuilder::from_rect),
        Ellipse => rect.and_then(PathBuilder::from_oval),
        Pen | Highlight => {
            fill = false;
            let mut path = PathBuilder::new();
            path.move_to(a.x, a.y);
            for p in &mark.points[1..] {
                path.line_to(p.x - origin.x, p.y - origin.y);
            }
            path.finish()
        }
        Number => {
            fill = true;
            if let Some(pointer) = mark.number_tail() {
                let local = |p: Pos2| p - origin.to_vec2();
                let [left, lc, le] = pointer.side(-1.).map(local);
                let [right, rc, re] = pointer.side(1.).map(local);
                let mut tail = PathBuilder::new();
                tail.move_to(left.x, left.y);
                tail.quad_to(lc.x, lc.y, le.x, le.y);
                tail.line_to(b.x, b.y);
                tail.line_to(re.x, re.y);
                tail.quad_to(rc.x, rc.y, right.x, right.y);
                tail.close();
                if let Some(tail) = tail.finish() {
                    pix.fill_path(&tail, &paint, rule, Transform::identity(), None);
                }
            }
            PathBuilder::from_circle(a.x, a.y, mark.width)
        }
        Redact => {
            fill = true;
            paint.anti_alias = false;
            paint.set_color_rgba8(0, 0, 0, 255);
            Rect::from_ltrb(
                area.left().floor(),
                area.top().floor(),
                area.right().ceil(),
                area.bottom().ceil(),
            )
            .map(PathBuilder::from_rect)
        }
        Spotlight => {
            fill = true;
            rule = FillRule::EvenOdd;
            paint.set_color_rgba8(0, 0, 0, 160);
            let mut p = PathBuilder::new();
            p.push_rect(size.to_int_rect(0, 0).to_rect());
            if let Some(r) = rect {
                p.push_oval(r);
            }
            p.finish()
        }
        _ => None,
    };
    if let Some(path) = path {
        if fill {
            pix.fill_path(&path, &paint, rule, Transform::identity(), None);
        } else {
            pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
    *image = RgbaImage::from_raw(size.width(), size.height(), pix.take_demultiplied()).unwrap();
    if mark.tool == Number {
        let width = mark.width * (1.55f32).min(3.0 / mark.text.len().max(1) as f32);
        let fg = if (c.r() as u32 * 3 + c.g() as u32 * 6 + c.b() as u32) > 1550 {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        text(
            image,
            &mark.text,
            a - text_size(&mark.text, width) * 0.5,
            width,
            fg,
        );
    }
}

fn font() -> FontRef<'static> {
    FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap()
}

// ab_glyph scales to the full font height, while egui takes an em size.
pub fn text_em(height: f32) -> f32 {
    let font = font();
    height * font.units_per_em().unwrap() / font.height_unscaled()
}

pub fn text_size(s: &str, size: f32) -> Vec2 {
    let f = font();
    let scaled = f.as_scaled(size);
    let width = s
        .lines()
        .map(|line| {
            line.chars()
                .map(|c| scaled.h_advance(scaled.glyph_id(c)))
                .sum()
        })
        .fold(0., f32::max);
    vec2(width, size * s.lines().count() as f32)
}

fn text(image: &mut RgbaImage, s: &str, at: Pos2, size: f32, c: Color32) {
    use image::Pixel;
    let f = font();
    let scaled = f.as_scaled(size);
    for (i, line) in s.lines().enumerate() {
        let mut x = at.x;
        for ch in line.chars() {
            let id = scaled.glyph_id(ch);
            let glyph = id
                .with_scale_and_position(size, point(x, at.y + scaled.ascent() + i as f32 * size));
            x += scaled.h_advance(id);
            if let Some(g) = f.outline_glyph(glyph) {
                let bounds = g.px_bounds();
                g.draw(|u, v, coverage| {
                    let x = bounds.min.x as i32 + u as i32;
                    let y = bounds.min.y as i32 + v as i32;
                    if let Some(p) = image.get_pixel_mut_checked(x as u32, y as u32) {
                        p.blend(&image::Rgba([c.r(), c.g(), c.b(), (255. * coverage) as u8]));
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use eframe::egui::pos2;

    #[test]
    fn pointer_narrows_below_the_circle_and_tracks_the_tip() {
        let center = pos2(40., 40.);
        let mut mark = Mark::new(Tool::Number, center, Color32::RED, 20., false);
        mark.text = "1".into();
        mark.extend(pos2(180., 40.), false);
        let mut image = RgbaImage::new(200, 100);
        draw(&mut image, &mark, Pos2::ZERO);
        // The opaque circle, curved shoulder and wider taper should all be selectable.
        for (x, y, inside) in [
            (40, 23, true),
            (53, 54, true),
            (60, 53, true),
            (60, 55, false),
            (120, 46, true),
            (120, 47, false),
        ] {
            assert_eq!(image[(x, y)][3] > 127, inside);
            assert_eq!(mark.hit(pos2(x as f32 + 0.5, y as f32 + 0.5), 0.), inside);
        }
        for tip in [pos2(36., 44.), pos2(40., 93.), pos2(149., 21.)] {
            mark.extend(tip, false);
            assert_eq!(mark.number_tail().unwrap().tip, tip);
            assert!(mark.hit(tip, 0.));
        }
    }

    #[test]
    fn crop_redact_and_undo() {
        let source = RgbaImage::from_pixel(100, 100, image::Rgba([255; 4]));
        let mut d = Document::new(100, 100);
        d.scene.crop.min = pos2(40., 40.);
        let mut m = Mark::new(Tool::Redact, pos2(30., 30.), Color32::RED, 2., false);
        m.extend(pos2(50., 50.), false);
        d.add([m]);
        let result = flatten(&source, &d.scene);
        assert_eq!(result.dimensions(), (60, 60));
        assert_eq!(result[(9, 9)].0, [0, 0, 0, 255]);
        assert_eq!(result[(10, 10)].0, [255; 4]);
        d.undo();
        assert_eq!(flatten(&source, &d.scene)[(9, 9)].0, [255; 4]);
    }

    #[test]
    fn shapes_respect_fill_and_bounds() {
        for tool in [Tool::Rectangle, Tool::Ellipse] {
            for filled in [false, true] {
                let mut image = RgbaImage::from_pixel(100, 100, image::Rgba([255; 4]));
                let mut m = Mark::new(tool, pos2(10., 10.), Color32::RED, 4., filled);
                m.extend(pos2(80., 80.), false);
                draw(&mut image, &m, Pos2::ZERO);
                assert_eq!(image[(45, 10)].0, [255, 0, 0, 255]);
                assert_eq!(image[(45, 45)].0[1], if filled { 0 } else { 255 });
                assert_eq!(image[(5, 5)].0, [255; 4]);
            }
        }
    }

    #[test]
    fn privacy_filters_are_clipped() {
        let src = RgbaImage::from_fn(20, 20, |x, y| {
            image::Rgba([if (x + y) % 2 == 0 { 255 } else { 0 }, 0, 0, 255])
        });
        for tool in [Tool::Blur, Tool::Pixelate] {
            let mut image = src.clone();
            let mut m = Mark::new(tool, pos2(-1., -5.), Color32::BLACK, 12., false);
            m.extend(pos2(12., 12.), false);
            draw(&mut image, &m, Pos2::ZERO);
            assert_ne!(image[(3, 4)], src[(3, 4)]);
            assert_eq!(image[(12, 11)], src[(12, 11)]);
            m.extend(pos2(1., 1.), false);
            draw(&mut image, &m, Pos2::ZERO);
        }
    }

    #[test]
    fn drawing_tools_leave_visible_pixels() {
        for tool in [
            Tool::Arrow,
            Tool::Line,
            Tool::Pen,
            Tool::Highlight,
            Tool::Number,
            Tool::Text,
            Tool::Spotlight,
        ] {
            let src = RgbaImage::from_pixel(120, 120, image::Rgba([255; 4]));
            let mut image = src.clone();
            let mut m = Mark::new(tool, pos2(20., 20.), Color32::BLUE, 15., false);
            m.text = "1".to_owned();
            m.extend(pos2(80., 80.), false);
            draw(&mut image, &m, Pos2::ZERO);
            assert!(src != image, "{tool:?}");
        }
    }

    #[test]
    #[ignore = "requires Tesseract and English language data"]
    fn ocr() {
        let mut image = RgbaImage::from_pixel(700, 150, image::Rgba([255; 4]));
        text(
            &mut image,
            "Screenshot Utility",
            pos2(30., 30.),
            64.,
            Color32::BLACK,
        );
        let rgb = image::DynamicImage::ImageRgba8(image).into_rgb8();
        let found = crate::ocr::detect_with(&rgb, c"eng").unwrap();
        assert!(
            found.iter().any(|r| r.contains(pos2(160., 60.))),
            "{found:?}"
        );
    }
}
