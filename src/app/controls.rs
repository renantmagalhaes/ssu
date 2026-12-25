use super::*;
use Tool::*;
use egui_phosphor::regular as icon;

pub(super) const BASE: Color32 = Color32::from_rgb(23, 23, 29);
const SURFACE: Color32 = Color32::from_rgb(39, 39, 48);
const LINE: Color32 = Color32::from_rgb(59, 59, 71);
const ACCENT: Color32 = Color32::from_rgb(114, 84, 232);
const MUTED: Color32 = Color32::from_rgb(171, 170, 189);
const FG: Color32 = Color32::from_rgb(242, 241, 250);

pub(super) const TOOLS: &[(Tool, &str, &str, Key)] = &[
    (Select, icon::CURSOR, "Select", Key::V),
    (Arrow, icon::ARROW_UP_RIGHT, "Arrow", Key::A),
    (Line, icon::LINE_SEGMENT, "Line", Key::L),
    (Rectangle, icon::RECTANGLE, "Rectangle", Key::R),
    (Ellipse, icon::CIRCLE, "Ellipse", Key::E),
    (Pen, icon::PENCIL_SIMPLE, "Pen", Key::P),
    (Highlight, icon::HIGHLIGHTER, "Highlighter", Key::H),
    (Text, icon::TEXT_T, "Text", Key::T),
    (Number, icon::NUMBER_CIRCLE_ONE, "Number", Key::N),
    (Blur, icon::DROP, "Blur", Key::B),
    (Pixelate, icon::CHECKERBOARD, "Pixelate", Key::M),
    (Redact, icon::LOCK_SIMPLE, "Redact", Key::X),
    (Spotlight, icon::CIRCLE_HALF, "Spotlight", Key::O),
    (Crop, icon::CROP, "Crop", Key::K),
];

pub(super) fn theme(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    ctx.set_visuals(Visuals::dark());
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.global_style_mut(|s| {
        s.visuals.window_fill = SURFACE;
        s.visuals.window_corner_radius = 12.into();
        s.visuals.selection.bg_fill = ACCENT;
        s.visuals.selection.stroke = Stroke::new(1., FG);
        s.visuals.widgets.active.bg_fill = ACCENT;
        s.visuals.widgets.hovered.bg_fill = LINE;
        s.visuals.widgets.inactive.bg_fill = LINE;
        s.visuals.widgets.inactive.fg_stroke.color = FG;
        s.visuals.widgets.noninteractive.fg_stroke.color = FG;
        s.spacing.interact_size.y = 30.;
        s.spacing.button_padding = vec2(12., 6.);
        s.spacing.item_spacing = vec2(8., 8.);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
    });
}

fn button(
    ui: &mut Ui,
    rect: Rect,
    glyph: &str,
    label: &str,
    active: bool,
    enabled: bool,
    tip: &str,
) -> bool {
    let resp = ui
        .interact(rect, ui.scope_id().with((glyph, tip)), Sense::click())
        .on_hover_text(tip);
    let hover = resp.hovered() && enabled;
    let bg = if active {
        if hover {
            Color32::from_rgb(135, 104, 252)
        } else {
            ACCENT
        }
    } else if hover {
        LINE
    } else {
        Color32::TRANSPARENT
    };
    let fg = if enabled { FG } else { Color32::from_gray(102) };
    let p = ui.painter();
    p.rect_filled(rect, 8, bg);
    if label.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(22.),
            fg,
        );
    } else {
        p.text(
            rect.left_center() + vec2(13., 0.),
            Align2::LEFT_CENTER,
            glyph,
            FontId::proportional(19.),
            fg,
        );
        p.text(
            rect.left_center() + vec2(39., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(16.),
            fg,
        );
    }
    enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn divider(p: &Painter, x: f32, y: f32) {
    p.line_segment([pos2(x, y - 11.), pos2(x, y + 11.)], Stroke::new(1., LINE));
}

impl Editor {
    pub(super) fn header(&mut self, ui: &mut Ui, full: Rect) {
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 60.));
        let p = ui.painter().clone();
        p.rect_filled(bar, 0, SURFACE);
        p.hline(bar.x_range(), bar.bottom(), Stroke::new(1., LINE));
        let y = bar.center().y;
        let x = bar.left();
        let right = bar.right();
        let rect = |x, w| Rect::from_center_size(pos2(x, y), vec2(w, 36.));
        p.rect_filled(rect(x + 36., 32.).shrink2(vec2(0., 2.)), 9, ACCENT);
        p.text(
            pos2(x + 36., y),
            Align2::CENTER_CENTER,
            icon::SCAN,
            FontId::proportional(24.),
            FG,
        );
        p.circle_filled(pos2(x + 36., y), 3., FG);
        p.text(
            pos2(x + 62., y),
            Align2::LEFT_CENTER,
            "SSU",
            FontId::proportional(19.),
            FG,
        );
        divider(&p, x + 117., y);
        if button(
            ui,
            rect(x + 149., 36.),
            icon::ARROW_BEND_UP_LEFT,
            "",
            false,
            self.doc.can_undo(),
            "Undo   Ctrl+Z",
        ) {
            self.history(false);
        }
        if button(
            ui,
            rect(x + 189., 36.),
            icon::ARROW_BEND_UP_RIGHT,
            "",
            false,
            self.doc.can_redo(),
            "Redo   Ctrl+Shift+Z",
        ) {
            self.history(true);
        }
        let r = self.doc.scene.crop;
        if self.window_region {
            let at = pos2((x + 207. + right - 296.) / 2., y);
            let warning = if bar.width() > 830. {
                "Check for overlapping windows"
            } else {
                "Check for overlaps"
            };
            p.text(
                at,
                Align2::CENTER_CENTER,
                warning,
                FontId::proportional(14.),
                Color32::from_rgb(255, 197, 96),
            );
        } else if bar.width() > 790. {
            p.text(
                bar.center(),
                Align2::CENTER_CENTER,
                format!("{} × {} px", r.width() as u32, r.height() as u32),
                FontId::proportional(15.),
                MUTED,
            );
        }
        if button(
            ui,
            rect(right - 278., 36.),
            icon::GEAR_SIX,
            "",
            false,
            true,
            "Settings",
        ) {
            self.dialog = Some(Dialog::Preferences(self.settings.clone()));
        }
        divider(&p, right - 246., y);
        if button(
            ui,
            rect(right - 188., 92.),
            icon::COPY,
            "Copy",
            false,
            true,
            "Copy and close   Ctrl+C",
        ) {
            self.output(ui.ctx(), true, false);
        }
        if button(
            ui,
            rect(right - 95., 88.),
            icon::FLOPPY_DISK,
            "Save",
            true,
            true,
            "Save and close   Ctrl+S",
        ) {
            self.output(ui.ctx(), false, false);
        }
        if button(
            ui,
            rect(right - 25., 34.),
            icon::X,
            "",
            false,
            true,
            "Discard   Esc",
        ) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    pub(super) fn footer(&mut self, ui: &mut Ui, full: Rect) {
        let bar = Rect::from_min_size(full.left_bottom() - vec2(0., 38.), vec2(full.width(), 38.));
        let p = ui.painter().clone();
        p.rect_filled(bar, 0, SURFACE);
        p.hline(bar.x_range(), bar.top(), Stroke::new(1., LINE));
        let at = bar.left_center() + vec2(20., 0.);
        let name = TOOLS.iter().find(|t| t.0 == self.tool).unwrap().2;
        let label = p.text(at, Align2::LEFT_CENTER, name, FontId::proportional(14.), FG);
        let hint = match self.tool {
            Select => {
                "Drag corners to resize    ·    Ctrl +/− size    ·    Ctrl+A select all    ·    Ctrl+D duplicate"
            }
            Number => "Click for a circle    ·    Drag to point at a target",
            Text if self.editing.is_some() => {
                "Enter to finish    ·    Shift+Enter for a new line    ·    Esc to cancel"
            }
            Text => "Click to type or edit    ·    Drag text to move",
            Crop => "Drag to crop    ·    Shift for square    ·    Ctrl+Z to undo",
            Blur | Pixelate | Redact => "Drag over private details    ·    Review before sharing",
            Pen | Highlight | Spotlight => "Drag to draw    ·    Space to pan",
            _ => "Drag to draw    ·    Shift to snap    ·    Space to pan",
        };
        p.text(
            label.right_center() + vec2(17., 0.),
            Align2::LEFT_CENTER,
            hint,
            FontId::proportional(14.),
            MUTED,
        );
        let at = bar.right_center() - vec2(118., 0.);
        let rect = |x| Rect::from_center_size(at + vec2(x, 0.), vec2(30., 28.));
        if button(ui, rect(-43.), icon::MINUS, "", false, true, "Zoom out") {
            self.zoom = (self.zoom / 1.2).max(0.1);
        }
        p.text(
            at,
            Align2::CENTER_CENTER,
            format!("{:.0}%", 100. * self.scale),
            FontId::proportional(14.),
            FG,
        );
        if button(ui, rect(43.), icon::PLUS, "", false, true, "Zoom in") {
            self.zoom = (self.zoom * 1.2).min(32.);
        }
        divider(&p, at.x + 68., at.y);
        if button(
            ui,
            rect(90.),
            icon::CORNERS_OUT,
            "",
            false,
            true,
            "Fit to window   Ctrl+0",
        ) {
            self.fit();
        }
    }

    pub(super) fn dock(&mut self, ui: &mut Ui, full: Rect) {
        let at = full.center_bottom() - vec2(0., 83.);
        let step = ((full.width() - 156.) / 14.).min(45.);
        let dock = Rect::from_center_size(at, vec2(step * 14. + 135., 60.));
        let p = ui.painter().clone();
        p.rect_filled(
            dock.translate(vec2(0., 5.)),
            15,
            Color32::from_black_alpha(48),
        );
        p.rect(dock, 15, SURFACE, Stroke::new(1., LINE), StrokeKind::Inside);
        let mut x = dock.left() + 10.;
        for &(tool, glyph, name, key) in TOOLS {
            let r = Rect::from_center_size(pos2(x + step * 0.5, at.y), vec2(step - 4., 40.));
            if button(
                ui,
                r,
                glyph,
                "",
                self.tool == tool,
                true,
                &format!("{name}   {key:?}"),
            ) {
                self.choose(tool);
            }
            x += step;
        }
        divider(&p, x + 3., at.y);
        let rect = Rect::from_center_size(dock.right_center() - vec2(61., 0.), vec2(109., 40.));
        if button(
            ui,
            rect,
            icon::MAGIC_WAND,
            "Auto blur",
            false,
            true,
            "Detect and blur text locally",
        ) {
            self.detect(ui.ctx());
        }
        let options =
            Rect::from_center_size(dock.center_top() - vec2(0., 21.), vec2(dock.width(), 32.));
        self.properties(ui, options);
    }

    fn properties(&mut self, ui: &mut Ui, rect: Rect) {
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt("properties")
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let ui = &mut row;
        if self.tool == Select {
            if !self.selected.is_empty() {
                ui.add_space(rect.width() / 2. - 135.);
                ui.label(RichText::new(format!("{} selected", self.selected.len())).color(MUTED));
                if ui.button("Duplicate").clicked() {
                    self.edit_selected(true);
                }
                if ui.button("Delete").clicked() {
                    self.edit_selected(false);
                }
            }
            return;
        }
        if matches!(self.tool, Redact | Spotlight | Crop) {
            return;
        }
        let colors = !matches!(self.tool, Blur | Pixelate);
        let shapes = matches!(self.tool, Rectangle | Ellipse);
        let width = if !colors {
            218.
        } else if shapes {
            560.
        } else {
            448.
        };
        ui.add_space((rect.width() - width) * 0.5);
        if colors {
            for color in [
                0xff4964, 0xff9838, 0xffda49, 0x33d491, 0x48a7ff, 0xa27bff, 0xffffff, 0x121217,
            ] {
                let c = Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
                let (r, resp) = ui.allocate_exact_size(vec2(18., 26.), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let p = ui.painter();
                p.circle(
                    r.center(),
                    8.,
                    c,
                    Stroke::new(1., Color32::from_white_alpha(60)),
                );
                if c == self.color || resp.hovered() {
                    p.circle_stroke(r.center(), 10.5, Stroke::new(1.5, FG));
                }
                if resp.clicked() {
                    self.color = c;
                }
            }
            ui.spacing_mut().interact_size = vec2(26., 22.);
            egui::color_picker::color_edit_button_srgba(
                ui,
                &mut self.color,
                egui::color_picker::Alpha::Opaque,
            )
            .on_hover_text("Custom color");
            ui.add_space(4.);
            ui.separator();
            ui.add_space(4.);
        }
        let (name, value, max) = match self.tool {
            Text => ("Size", &mut self.text_size, 160.),
            Highlight | Number => ("Size", &mut self.marker_size, 90.),
            Blur => ("Strength", &mut self.radius, 50.),
            Pixelate => ("Block", &mut self.radius, 50.),
            _ => ("Width", &mut self.stroke, 40.),
        };
        ui.label(RichText::new(name).color(MUTED).size(14.));
        ui.spacing_mut().slider_width = 94.;
        // Keep fractional shortcut steps intact between frames. Rounding the
        // bound value here would turn every 5 / 1.1 back into 5.
        ui.add(
            Slider::new(value, 1.0..=max)
                .clamping(SliderClamping::Edits)
                .max_decimals(1)
                .suffix(" px"),
        );
        if shapes {
            ui.checkbox(&mut self.filled, "Filled");
        }
    }

    pub(super) fn modal(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut close = false;
        let mut message = None;
        let modal=Modal::new(Id::unique("popup")).frame(Frame::popup(&ctx.global_style()).inner_margin(22)).show(ctx,|ui|{
            ui.set_width(360.);
            ui.spacing_mut().item_spacing.y=13.;
            match &mut dialog {
                Dialog::Preferences(settings)=>{
                    ui.heading("Settings");
                    ui.checkbox(&mut settings.direct,"Save directly with Ctrl+S");
                    ui.label(RichText::new("Screenshot folder").color(MUTED));
                    ui.label(settings.display_directory().display().to_string());
                    if ui.button("Choose folder…").clicked() && let Some(path)=rfd::FileDialog::new().pick_folder(){settings.directory=path;}
                    ui.separator();
                    ui.horizontal(|ui|{
                        if ui.button("Cancel").clicked(){close=true;}
                        if ui.button("Save settings").clicked(){
                            if let Err(e)=settings.store(){message=Some(e.to_string());}
                            else {self.settings=settings.clone();}
                            close=true;
                        }
                    });
                }
                Dialog::Detect(rx)=>{
                    ui.horizontal(|ui|{ui.spinner();ui.label("Finding text on this device…");});
                    match rx.try_recv(){
                        Ok(Ok(lines))=>{
                            if lines.is_empty(){message=Some("No text detected. You can blur an area manually.".to_owned());}
                            else {
                                let crop=self.doc.scene.crop;
                                let count=lines.len();
                                self.doc.add(lines.into_iter().map(|r|{
                                    let r=r.translate(crop.min.to_vec2()).intersect(crop);
                                    let mut m=Mark::new(Blur,r.min,Color32::BLACK,self.radius,false);
                                    m.extend(r.max,false);
                                    m
                                }));
                                self.invalidate();
                                let noun=if count==1 {"region"} else {"regions"};
                                message=Some(format!("Blurred {count} text {noun}. Check for missed text before sharing. Use solid redaction for secrets. Ctrl+Z undoes this batch."));
                            }
                            close=true;
                        }
                        Ok(Err(e))=>message=Some(format!("{e:#}")),
                        Err(mpsc::TryRecvError::Empty)=>{},
                        Err(_)=>message=Some("Text detection stopped.".into()),
                    }
                    if ui.button("Cancel").clicked(){close=true;}
                }
                Dialog::Message(msg)=>{
                    ui.label(msg.as_str());
                    if ui.button("OK").clicked() || ui.input(|i|i.key_pressed(Key::Enter)){close=true;}
                }
            }
        });
        if let Some(msg) = message {
            self.dialog = Some(Dialog::Message(msg));
            ctx.request_repaint();
        } else if !(close || modal.should_close()) {
            self.dialog = Some(dialog);
        } else {
            ctx.request_repaint();
        }
    }
}
