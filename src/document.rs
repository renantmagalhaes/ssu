use eframe::egui::{Color32, Pos2, Rect, Vec2, pos2};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Arrow,
    Line,
    Rectangle,
    Ellipse,
    Pen,
    Highlight,
    Text,
    Number,
    Blur,
    Pixelate,
    Redact,
    Spotlight,
    Crop,
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub tool: Tool,
    pub points: Vec<Pos2>,
    pub color: Color32,
    pub width: f32,
    pub filled: bool,
    pub text: String,
}

impl Mark {
    pub fn new(tool: Tool, start: Pos2, color: Color32, width: f32, filled: bool) -> Self {
        Self {
            tool,
            points: vec![start, start],
            color,
            width,
            filled,
            text: String::new(),
        }
    }

    pub fn extend(&mut self, to: Pos2, snap: bool) {
        use Tool::*;
        if matches!(self.tool, Pen | Highlight) {
            if self.points.last().unwrap().distance(to) >= 0.6 {
                self.points.push(to);
            }
            return;
        }
        let start = self.points[0];
        let d = to - start;
        self.points[1] = match (self.tool, snap) {
            (Arrow | Line, true) => {
                let step = std::f32::consts::FRAC_PI_4;
                start + Vec2::angled((d.angle() / step).round() * step) * d.length()
            }
            (Rectangle | Ellipse | Crop, true) => {
                start + Vec2::new(d.x.signum(), d.y.signum()) * d.abs().min_elem()
            }
            _ => to,
        };
    }

    /// Vectors from the arrow base to its tip and from the base to one wing.
    pub fn arrow_head(&self) -> (Vec2, Vec2) {
        let v = self.points[1] - self.points[0];
        let axis = v.normalized() * (self.width * 3.8 + 6.).min(v.length() * 0.8);
        (axis, axis.rot90() * 0.46)
    }

    // A short drag still needs a visible point outside the numbered circle.
    // Back the circle away from the target without moving the tip.
    pub fn number_center(&self) -> Pos2 {
        let offset = self.points[1] - self.points[0];
        let clearance = self.width * 1.65;
        if offset.length_sq() > 0. && offset.length() < clearance {
            self.points[1] - offset.normalized() * clearance
        } else {
            self.points[0]
        }
    }

    pub fn number_tail(&self) -> Option<NumberTail> {
        let center = self.number_center();
        let tip = self.points[1];
        let axis = tip - center;
        let distance = axis.length();
        let radius = self.width;
        if distance <= radius {
            return None;
        }
        // Keep 80% of the original tangent triangle's width along the taper.
        let slope = 0.8 * radius / (distance * distance - radius * radius).sqrt();
        let direction = axis / distance;
        // Start halfway between the original tangent and the front of the
        // circle so the round rim remains visible even on short pointers.
        let join = (radius * radius / distance + radius) * 0.5;
        let rim = (radius * radius - join * join).sqrt();
        let start = center + direction * join;
        let length = distance - join;
        let shoulder = rim - slope * length;
        // Match the quadratic's end slopes to the circle and the taper.
        let bend = 2. * shoulder / (join / rim - slope);
        Some(NumberTail {
            tip,
            start,
            direction,
            length,
            slope,
            shoulder,
            bend,
        })
    }

    pub fn bounds(&self) -> Rect {
        let start = self.points[0];
        match self.tool {
            Tool::Arrow => {
                let (axis, side) = self.arrow_head();
                let base = self.points[1] - axis;
                Rect::from_points(&[start, self.points[1], base + side, base - side])
            }
            Tool::Number => {
                let mut bounds =
                    Rect::from_center_size(self.number_center(), Vec2::splat(self.width * 2.0));
                bounds.extend_with(self.points[1]);
                bounds
            }
            Tool::Text => {
                Rect::from_min_size(start, crate::render::text_size(&self.text, self.width))
            }
            _ => Rect::from_points(&self.points),
        }
    }

    pub fn translate(&mut self, delta: Vec2) {
        for p in &mut self.points {
            *p += delta;
        }
    }

    pub fn hit(&self, p: Pos2, tolerance: f32) -> bool {
        let r = self.bounds();
        let delta = tolerance + self.width / 2.0;
        match self.tool {
            Tool::Number => {
                if p.distance(self.number_center()) <= self.width + tolerance {
                    return true;
                }
                self.number_tail()
                    .is_some_and(|tail| tail.hit(p, tolerance))
            }
            Tool::Arrow | Tool::Line | Tool::Pen | Tool::Highlight => {
                if self.tool == Tool::Arrow {
                    let (axis, side) = self.arrow_head();
                    let from_tip = self.points[1] - p;
                    let fraction = from_tip.dot(axis) / axis.length_sq().max(0.001);
                    if (0.0..=1.0).contains(&fraction)
                        && from_tip.dot(side.normalized()).abs()
                            <= side.length() * fraction + tolerance
                    {
                        return true;
                    }
                }
                self.points.windows(2).any(|s| {
                    let v = s[1] - s[0];
                    let t = ((p - s[0]).dot(v) / v.length_sq().max(0.001)).clamp(0.0, 1.0);
                    (s[0] + v * t).distance(p) <= delta
                })
            }
            Tool::Rectangle if !self.filled => {
                r.expand(delta).contains(p) && !r.shrink(delta).contains(p)
            }
            Tool::Ellipse | Tool::Spotlight => {
                let d = (p - r.center()) / (r.size() * 0.5).max(Vec2::splat(0.01));
                let gap = 2.0 * tolerance / r.size().min_elem().max(1.0);
                (d.length() - 1.0).abs() <= gap || self.filled && d.length() <= 1.0
            }
            _ => r.expand(tolerance).contains(p),
        }
    }
}

pub struct NumberTail {
    pub tip: Pos2,
    start: Pos2,
    direction: Vec2,
    length: f32,
    slope: f32,
    shoulder: f32,
    bend: f32,
}

impl NumberTail {
    /// Start, control point and end of one curved shoulder.
    pub fn side(&self, sign: f32) -> [Pos2; 3] {
        let normal = self.direction.rot90() * sign;
        let taper =
            |x: f32| self.start + self.direction * x + normal * ((self.length - x) * self.slope);
        [
            taper(0.) + normal * self.shoulder,
            taper(self.bend / 2.),
            taper(self.bend),
        ]
    }

    fn hit(&self, p: Pos2, tolerance: f32) -> bool {
        let offset = p - self.start;
        let x = offset.dot(self.direction);
        if p.distance(self.tip) <= tolerance {
            return true;
        }
        if x < 0. || x > self.length {
            return false;
        }
        let curve = (1. - x / self.bend).max(0.);
        let width = self.slope * (self.length - x) + self.shoulder * curve * curve;
        offset.dot(self.direction.rot90()).abs() <= width + tolerance
    }
}

#[derive(Clone)]
pub struct Scene {
    pub crop: Rect,
    pub marks: Vec<Arc<Mark>>,
}

impl Scene {
    pub fn translate(&mut self, indices: std::ops::Range<usize>, delta: Vec2) {
        for mark in &mut self.marks[indices] {
            Arc::make_mut(mark).translate(delta);
        }
    }
}

pub struct Document {
    pub scene: Scene,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
}

impl Document {
    pub fn new(w: u32, h: u32) -> Self {
        let crop = Rect::from_min_max(Pos2::ZERO, pos2(w as f32, h as f32));
        Self {
            scene: Scene {
                crop,
                marks: vec![],
            },
            undo: vec![],
            redo: vec![],
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn checkpoint(&mut self) {
        self.undo.push(self.scene.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn add(&mut self, marks: impl IntoIterator<Item = Mark>) {
        self.checkpoint();
        self.scene.marks.extend(marks.into_iter().map(Arc::new));
    }

    pub fn undo(&mut self) {
        if let Some(scene) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.scene, scene));
        }
    }

    pub fn redo(&mut self) {
        if let Some(scene) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.scene, scene));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_and_snap() {
        let mut d = Document::new(100, 100);
        let mut m = Mark::new(Tool::Rectangle, pos2(10., 10.), Color32::RED, 2., false);
        m.extend(pos2(40., 90.), true);
        assert_eq!(m.bounds().size(), Vec2::splat(30.));
        d.add([m.clone()]);
        d.undo();
        assert!(d.scene.marks.is_empty());
        d.redo();
        assert_eq!(d.scene.marks.len(), 1);
        d.undo();
        d.add([m]);
        assert!(!d.can_redo());
    }
}
