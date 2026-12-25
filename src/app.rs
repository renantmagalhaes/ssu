mod canvas;
mod controls;
mod text;

use crate::{
    document::{Document, Mark, Tool},
    ocr,
    platform::{self, Settings},
    render,
};
use eframe::egui::{self, *};
use image::RgbaImage;
use std::sync::{Arc, mpsc};

pub fn open(image: RgbaImage, settings: Settings, window_region: bool) -> anyhow::Result<()> {
    let viewport = ViewportBuilder::default()
        .with_app_id("ssu")
        .with_title("SSU  ·  Edit screenshot")
        .with_inner_size([1130., 810.])
        .with_min_inner_size([680., 430.]);
    eframe::run_native(
        "ssu",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| {
            controls::theme(&cc.egui_ctx);
            Ok(Box::new(Editor {
                window_region,
                ..Editor::new(image, settings)
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

enum Dialog {
    Preferences(Settings),
    Detect(mpsc::Receiver<anyhow::Result<Vec<Rect>>>),
    Message(String),
}

struct Move {
    hit: usize,
    start: Pos2,
    delta: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    fn pos(self, rect: Rect) -> Pos2 {
        match self {
            Self::TopLeft => rect.left_top(),
            Self::TopRight => rect.right_top(),
            Self::BottomLeft => rect.left_bottom(),
            Self::BottomRight => rect.right_bottom(),
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::TopLeft => Self::BottomRight,
            Self::TopRight => Self::BottomLeft,
            Self::BottomLeft => Self::TopRight,
            Self::BottomRight => Self::TopLeft,
        }
    }

    fn sign(self) -> Vec2 {
        match self {
            Self::TopLeft => vec2(-1., -1.),
            Self::TopRight => vec2(1., -1.),
            Self::BottomLeft => vec2(-1., 1.),
            Self::BottomRight => vec2(1., 1.),
        }
    }

    fn cursor(self) -> CursorIcon {
        match self {
            Self::TopLeft | Self::BottomRight => CursorIcon::ResizeNwSe,
            Self::TopRight | Self::BottomLeft => CursorIcon::ResizeNeSw,
        }
    }
}

struct Resize {
    from: Rect,
    to: Rect,
    corner: Corner,
    press: Pos2,
    proportional: bool,
}

impl Resize {
    fn anchor(&self) -> Pos2 {
        self.corner.opposite().pos(self.from)
    }
}

struct Editor {
    source: RgbaImage,
    window_region: bool,
    doc: Document,
    settings: Settings,
    tool: Tool,
    color: Color32,
    stroke: f32,
    text_size: f32,
    marker_size: f32,
    radius: f32,
    filled: bool,
    // A single mark, the entire stack, or the copies appended by Duplicate.
    selected: std::ops::Range<usize>,
    editing: Option<text::InlineText>,
    draft: Option<Mark>,
    moving: Option<Move>,
    resizing: Option<Resize>,
    panning: bool,
    dialog: Option<Dialog>,
    zoom: f32,
    pan: Vec2,
    scale: f32,
    texture: Option<TextureHandle>,
    cached: Option<RgbaImage>,
    refresh: bool,
}

impl Editor {
    fn new(source: RgbaImage, settings: Settings) -> Self {
        Self {
            doc: Document::new(source.width(), source.height()),
            source,
            window_region: false,
            settings,
            tool: Tool::Arrow,
            color: Color32::from_rgb(255, 73, 100),
            stroke: 5.,
            text_size: 36.,
            marker_size: 20.,
            radius: 12.,
            filled: false,
            selected: 0..0,
            editing: None,
            draft: None,
            moving: None,
            resizing: None,
            panning: false,
            dialog: None,
            zoom: 1.,
            pan: Vec2::ZERO,
            scale: 1.,
            texture: None,
            cached: None,
            refresh: true,
        }
    }

    fn width(&self) -> f32 {
        match self.tool {
            Tool::Text => self.text_size,
            Tool::Highlight | Tool::Number => self.marker_size,
            Tool::Blur | Tool::Pixelate => self.radius,
            _ => self.stroke,
        }
    }

    fn choose(&mut self, tool: Tool) {
        self.cancel();
        self.tool = tool;
    }

    fn cancel(&mut self) {
        self.selected = 0..0;
        self.draft = None;
        self.moving = None;
        self.resizing = None;
        self.panning = false;
        self.refresh = true;
    }

    fn fit(&mut self) {
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
    }

    fn invalidate(&mut self) {
        self.cancel();
        self.cached = None;
    }

    fn history(&mut self, redo: bool) {
        let crop = self.doc.scene.crop;
        if redo {
            self.doc.redo();
        } else {
            self.doc.undo();
        }
        if crop != self.doc.scene.crop {
            self.fit();
        }
        self.invalidate();
    }

    fn edit_selected(&mut self, duplicate: bool) {
        if self.selected.is_empty() {
            return;
        }
        self.doc.checkpoint();
        let marks = &mut self.doc.scene.marks;
        if duplicate {
            let start = marks.len();
            marks.extend_from_within(self.selected.clone());
            self.selected = start..marks.len();
            self.doc
                .scene
                .translate(self.selected.clone(), Vec2::splat(12.));
        } else {
            marks.drain(self.selected.clone());
            self.selected = 0..0;
        }
        self.cached = None;
        self.refresh = true;
    }

    fn gesture_active(&self) -> bool {
        self.draft.is_some() || self.moving.is_some() || self.resizing.is_some() || self.panning
    }

    fn scale_selected(&mut self, increase: bool) {
        const STEP: f32 = 1.1;
        if self.selected.is_empty() {
            self.adjust_tool_size(increase);
            return;
        }
        let Some(bounds) = self.doc.scene.bounds(self.selected.clone()) else {
            return;
        };
        let mut factor = if increase { STEP } else { 1.0 / STEP };
        if factor < 1.0 {
            let floor = self.doc.scene.marks[self.selected.clone()]
                .iter()
                .map(|mark| mark.min_scale())
                .fold(0.0f32, f32::max);
            factor = factor.max(floor);
            if factor >= 1.0 {
                return;
            }
        }
        self.doc.checkpoint();
        self.doc
            .scene
            .scale(self.selected.clone(), bounds.center(), factor);
        self.cached = None;
        self.refresh = true;
    }

    fn adjust_tool_size(&mut self, increase: bool) -> bool {
        let factor = if increase { 1.1 } else { 1.0 / 1.1 };
        let (value, min, max) = match self.tool {
            Tool::Text => (&mut self.text_size, 1.0, 800.0),
            Tool::Highlight | Tool::Number => (&mut self.marker_size, 1.0, 90.0),
            Tool::Blur | Tool::Pixelate => (&mut self.radius, 1.0, 50.0),
            Tool::Arrow | Tool::Line | Tool::Rectangle | Tool::Ellipse | Tool::Pen => {
                (&mut self.stroke, 1.0, 40.0)
            }
            _ => return false,
        };
        if !increase && *value <= min {
            return false;
        }
        let next = (*value * factor).clamp(min, max);
        if next != *value {
            *value = next;
            self.refresh = true;
            return true;
        }
        false
    }

    fn output(&mut self, ctx: &Context, copy: bool, force_prompt: bool) {
        // The drag preview can show a redaction in a different position
        // from the committed scene. Never export that stale scene.
        if self.gesture_active() || self.editing.is_some() {
            return;
        }
        let image = render::flatten(&self.source, &self.doc.scene);
        let done = if copy {
            platform::copy(&image).map(|_| true)
        } else if self.settings.direct && !force_prompt {
            self.settings.quick_save(&image).map(|_| true)
        } else {
            platform::save_as(&image, &self.settings)
        };
        match done {
            Ok(true) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Ok(false) => {}
            Err(e) => self.dialog = Some(Dialog::Message(format!("{e:#}"))),
        }
    }

    fn detect(&mut self, ctx: &Context) {
        let (send, recv) = mpsc::channel();
        // An outline or highlighter drawn over text can confuse OCR.
        let crop = self.doc.scene.crop;
        let raw = image::imageops::crop_imm(
            &self.source,
            crop.left() as u32,
            crop.top() as u32,
            crop.width() as u32,
            crop.height() as u32,
        )
        .to_image();
        let image = image::DynamicImage::ImageRgba8(raw).into_rgb8();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(ocr::detect(&image));
            ctx.request_repaint();
        });
        self.dialog = Some(Dialog::Detect(recv));
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.dialog.is_some() || Popup::is_any_open(ctx) || ctx.egui_wants_keyboard_input() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            if event == Event::Copy {
                self.output(ctx, true, false);
                return;
            }
            let Event::Key {
                key,
                modifiers: m,
                pressed: true,
                repeat,
                ..
            } = event
            else {
                continue;
            };
            let resizing_key = m.command && matches!(key, Key::Plus | Key::Equals | Key::Minus);
            if repeat && !resizing_key {
                continue;
            }
            if key == Key::Escape {
                if !self.selected.is_empty() || self.gesture_active() {
                    self.cancel();
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                return;
            }
            if resizing_key && self.draft.is_some() {
                if self.adjust_tool_size(key != Key::Minus) {
                    let width = self.width();
                    if let Some(draft) = &mut self.draft {
                        draft.width = width;
                    }
                    self.refresh = true;
                    ctx.request_repaint();
                }
                return;
            }
            if self.gesture_active() {
                continue;
            }
            if m.command {
                match key {
                    Key::C | Key::S => {
                        self.output(ctx, key == Key::C, m.shift);
                        return;
                    }
                    Key::Z => self.history(m.shift),
                    Key::Y => self.history(true),
                    Key::A if self.tool == Tool::Select => {
                        self.selected = 0..self.doc.scene.marks.len()
                    }
                    Key::D => self.edit_selected(true),
                    Key::Num0 => self.fit(),
                    Key::Plus | Key::Equals => {
                        self.scale_selected(true);
                        return;
                    }
                    Key::Minus => {
                        self.scale_selected(false);
                        return;
                    }
                    _ => {}
                }
            } else if matches!(key, Key::Delete | Key::Backspace) {
                self.edit_selected(false);
            } else if !m.alt {
                for &(tool, _, _, shortcut) in controls::TOOLS {
                    if key == shortcut {
                        self.choose(tool);
                    }
                }
            }
        }
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let was_editing = self.editing.is_some();
        if was_editing {
            self.click_away(&ctx, full);
        } else {
            self.shortcuts(&ctx);
        }
        ui.painter().rect_filled(full, 0, controls::BASE);
        self.header(ui, full);
        self.footer(ui, full);
        self.dock(ui, full);
        let canvas = Rect::from_min_max(full.min + vec2(0., 60.), full.max - vec2(0., 151.));
        self.canvas(ui, canvas, was_editing);
        self.modal(&ctx);
    }
}
