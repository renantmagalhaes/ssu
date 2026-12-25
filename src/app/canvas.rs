use super::*;

const HANDLE_HIT: f32 = 10.0;

fn hit_handle(bounds: Rect, pointer: Pos2) -> Option<Corner> {
    Corner::ALL
        .into_iter()
        .filter_map(|corner| {
            let distance = (corner.pos(bounds) - pointer).length();
            (distance <= HANDLE_HIT).then_some((corner, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(corner, _)| corner)
}

fn resized_bounds(
    from: Rect,
    corner: Corner,
    point: Pos2,
    keep_aspect: bool,
    min_extent: f32,
) -> Rect {
    let anchor = corner.opposite().pos(from);
    let sign = corner.sign();
    let delta = point - anchor;
    let mut extent = vec2(
        (delta.x * sign.x).max(min_extent),
        (delta.y * sign.y).max(min_extent),
    );
    let (width, height) = (from.width(), from.height());
    if keep_aspect && width > 0.001 && height > 0.001 {
        // Project the pointer onto the diagonal. Dragging along just one
        // axis can then shrink as well as enlarge a proportional selection.
        let factor = (extent.dot(from.size()) / from.size().length_sq())
            .max(min_extent / width)
            .max(min_extent / height);
        extent = vec2(width * factor, height * factor);
    }
    let dragged = anchor + vec2(extent.x * sign.x, extent.y * sign.y);
    Rect::from_two_pos(anchor, dragged)
}

impl Editor {
    fn mark_at(&self, at: Pos2, text_only: bool) -> Option<usize> {
        let editing = self.editing.as_ref().and_then(|edit| edit.index);
        self.doc.scene.marks.iter().enumerate().rposition(|(i, m)| {
            Some(i) != editing && (!text_only || m.tool == Tool::Text) && m.hit(at, 6. / self.scale)
        })
    }

    fn start_resize(&mut self, map: emath::RectTransform, screen: Pos2) -> bool {
        if self.tool != Tool::Select || self.editing.is_some() {
            return false;
        }
        let Some(bounds) = self.doc.scene.bounds(self.selected.clone()) else {
            return false;
        };
        let Some(corner) = hit_handle(map.transform_rect(bounds), screen) else {
            return false;
        };
        self.resizing = Some(Resize {
            from: bounds,
            to: bounds,
            corner,
            press: map.inverse() * screen,
            proportional: self.doc.scene.marks[self.selected.clone()]
                .iter()
                .any(|m| matches!(m.tool, Tool::Number | Tool::Text)),
        });
        self.refresh = true;
        true
    }

    fn start(&mut self, ctx: &Context, at: Pos2) {
        use Tool::*;
        let mut mark = Mark::new(self.tool, at, self.color, self.width(), self.filled);
        match self.tool {
            Select | Text => {
                if let Some(i) = self.mark_at(at, self.tool == Text) {
                    // Preserve a multi-selection until a click is released without dragging.
                    if !self.selected.contains(&i) {
                        self.selected = i..i + 1;
                    }
                    self.moving = Some(Move {
                        hit: i,
                        start: at,
                        delta: Vec2::ZERO,
                    });
                } else {
                    self.selected = 0..0;
                    if self.tool == Text {
                        self.begin_text(ctx, mark, None);
                    }
                }
            }
            Number => {
                let n = self
                    .doc
                    .scene
                    .marks
                    .iter()
                    .filter(|m| m.tool == Number)
                    .filter_map(|m| m.text.parse::<usize>().ok())
                    .max()
                    .unwrap_or(0)
                    + 1;
                mark.text = n.to_string();
                self.draft = Some(mark);
            }
            _ => self.draft = Some(mark),
        }
    }

    fn drag(&mut self, point: Pos2, snap: bool) {
        if let Some(resize) = &mut self.resizing {
            let min_extent = (2.0 / self.scale.max(0.01)).max(1.0);
            let delta = point - resize.press;
            // Keep a click (including a little hand jitter) an exact no-op.
            // The handle has a larger hit area than its visible dot.
            resize.to = if delta.length() * self.scale < 3.0 {
                resize.from
            } else {
                let corner = resize.corner.pos(resize.from);
                resized_bounds(
                    resize.from,
                    resize.corner,
                    corner + delta,
                    snap || resize.proportional,
                    min_extent,
                )
            };
            self.refresh = true;
            return;
        }
        if let Some(moving) = &mut self.moving {
            let delta = point - moving.start;
            if delta.length() * self.scale < 3. && moving.delta == Vec2::ZERO {
                return;
            }
            moving.delta = delta;
        } else if let Some(m) = &mut self.draft {
            let end = if m.tool == Tool::Number && point.distance(m.points[0]) * self.scale < 4. {
                m.points[0]
            } else {
                point
            };
            m.extend(end, snap);
        }
        if self.moving.is_some() || !matches!(self.tool, Tool::Crop | Tool::Pixelate | Tool::Blur) {
            self.refresh = true;
        }
    }

    fn finish(&mut self, ctx: &Context, double_click: bool) {
        if let Some(resize) = self.resizing.take() {
            if resize.to != resize.from {
                self.doc.checkpoint();
                self.doc.scene.resize(
                    self.selected.clone(),
                    resize.from,
                    resize.to,
                    resize.anchor(),
                );
                self.cached = None;
                self.refresh = true;
            }
            return;
        }
        if let Some(moving) = self.moving.take() {
            let i = moving.hit;
            if moving.delta != Vec2::ZERO {
                self.doc.checkpoint();
                self.doc
                    .scene
                    .translate(self.selected.clone(), moving.delta);
                self.cached = None;
                self.refresh = true;
            } else if (self.tool == Tool::Text || double_click)
                && self.doc.scene.marks[i].tool == Tool::Text
            {
                self.begin_text(ctx, (*self.doc.scene.marks[i]).clone(), Some(i));
            } else {
                self.selected = i..i + 1;
            }
            return;
        }
        let Some(m) = self.draft.take() else {
            return;
        };
        let r = m.bounds();
        if m.tool == Tool::Crop {
            let crop =
                Rect::from_min_max(r.min.round(), r.max.round()).intersect(self.doc.scene.crop);
            if crop.size().min_elem() >= 1. {
                self.doc.checkpoint();
                self.doc.scene.crop = crop;
                self.fit();
                self.choose(Tool::Select);
                self.invalidate();
            }
        } else {
            let distance = matches!(
                m.tool,
                Tool::Pen | Tool::Highlight | Tool::Line | Tool::Arrow
            );
            if (distance && r.size().length() >= 1.) || r.size().min_elem() >= 1. {
                self.doc.add([m]);
                self.invalidate();
            }
        }
        self.refresh = true;
    }

    fn update_texture(&mut self, ctx: &Context) {
        if !self.refresh {
            return;
        }
        self.refresh = false;
        let scene = &self.doc.scene;
        let base = self.cached.get_or_insert_with(|| {
            if let Some(i) = self.editing.as_ref().and_then(|e| e.index) {
                let mut background = scene.clone();
                background.marks.remove(i);
                render::flatten(&self.source, &background)
            } else {
                render::flatten(&self.source, scene)
            }
        });
        let mut preview;
        let image = if let Some(resize) = &self.resizing
            && resize.to != resize.from
        {
            let mut scene = scene.clone();
            scene.resize(
                self.selected.clone(),
                resize.from,
                resize.to,
                resize.anchor(),
            );
            preview = render::flatten(&self.source, &scene);
            &preview
        } else if let Some(moving) = &self.moving
            && moving.delta != Vec2::ZERO
        {
            let mut scene = scene.clone();
            scene.translate(self.selected.clone(), moving.delta);
            preview = render::flatten(&self.source, &scene);
            &preview
        } else if let Some(m) = &self.draft
            && !matches!(m.tool, Tool::Crop | Tool::Blur | Tool::Pixelate)
        {
            preview = base.clone();
            render::draw(&mut preview, m, scene.crop.min);
            &preview
        } else {
            base
        };
        // Only reduce the preview for captures beyond the GPU texture limit.
        let limit = ctx.input(|i| i.max_texture_side) as u32;
        let thumbnail;
        let image = if image.width().max(image.height()) > limit {
            let ratio = limit as f32 / image.width().max(image.height()) as f32;
            thumbnail = image::imageops::thumbnail(
                image,
                ((image.width() as f32 * ratio) as u32).max(1),
                ((image.height() as f32 * ratio) as u32).max(1),
            );
            &thumbnail
        } else {
            image
        };
        let pixels = ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image,
        );
        let options = TextureOptions {
            magnification: TextureFilter::Nearest,
            ..TextureOptions::LINEAR
        };
        if let Some(tex) = &mut self.texture {
            tex.set(pixels, options);
        } else {
            self.texture = Some(ctx.load_texture("Screenshot", pixels, options));
        }
    }

    pub(super) fn canvas(&mut self, ui: &mut Ui, area: Rect, was_editing: bool) {
        let response = ui.interact(area, ui.scope_id().with("canvas"), Sense::click_and_drag());
        let crop = self.doc.scene.crop;
        let size = crop.size();
        let fit = (area.shrink(24.).size() / size).min_elem().clamp(0.001, 2.);
        let pointer = ui.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        let space = self.editing.is_none() && ui.input(|i| i.key_down(Key::Space));
        if response.hovered() && self.resizing.is_none() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            let factor = (scroll * 0.003).exp() * ui.input(|i| i.zoom_delta());
            if factor != 1. {
                let old = self.zoom;
                self.zoom = (old * factor).clamp(0.1, 32.);
                let delta = pointer - area.center();
                self.pan = delta - (delta - self.pan) * self.zoom / old;
            }
        }
        self.scale = fit * self.zoom;
        let bounds = (size * self.scale + area.size()) * 0.5 - Vec2::splat(20.);
        self.pan = self.pan.clamp(-bounds, bounds);
        let rect = Rect::from_center_size(area.center() + self.pan, size * self.scale);
        let map = emath::RectTransform::from_to(crop, rect);
        if let Some(resize) = &self.resizing {
            ui.ctx().set_cursor_icon(resize.corner.cursor());
        } else if response.hovered() {
            let hovered_handle = if self.tool == Tool::Select
                && self.editing.is_none()
                && self.moving.is_none()
                && !self.panning
            {
                self.doc
                    .scene
                    .bounds(self.selected.clone())
                    .and_then(|bounds| hit_handle(map.transform_rect(bounds), pointer))
            } else {
                None
            };
            let cursor = if space || self.panning {
                CursorIcon::Grab
            } else if let Some(corner) = hovered_handle {
                corner.cursor()
            } else if self.moving.is_some() {
                CursorIcon::Grabbing
            } else if self.tool == Tool::Select {
                CursorIcon::Default
            } else if self.tool == Tool::Text {
                CursorIcon::Text
            } else {
                CursorIcon::Crosshair
            };
            ui.ctx().set_cursor_icon(cursor);
        }
        // Press and release can both arrive in one frame on a fast drag.
        let button_position = |down| {
            ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        ..
                    } if *pressed == down => Some(*pos),
                    _ => None,
                })
            })
        };
        let drag_pos = button_position(false).unwrap_or(pointer);
        let point = map.inverse() * rect.clamp(drag_pos);
        if self.dialog.is_none()
            && !self.gesture_active()
            && response.secondary_clicked()
            && let Some(pos) = response
                .interact_pointer_pos()
                .filter(|p| rect.contains(*p))
        {
            let at = map.inverse() * pos;
            // Commit a pending label only on a hit. It may change the mark indices.
            if self.editing.is_some() && self.mark_at(at, false).is_some() {
                self.finish_text(ui.ctx(), true);
            }
            if let Some(i) = self.mark_at(at, false) {
                self.choose(Tool::Select);
                self.selected = i..i + 1;
                ui.ctx().request_repaint();
            }
        }
        if self.dialog.is_none() && self.editing.is_none() {
            if !self.gesture_active()
                && response.hovered()
                && ui.input(|i| {
                    i.pointer.primary_pressed() || i.pointer.button_pressed(PointerButton::Middle)
                })
            {
                if space || ui.input(|i| i.pointer.button_pressed(PointerButton::Middle)) {
                    self.panning = true;
                } else if let Some(press) = button_position(true)
                    && !self.start_resize(map, press)
                {
                    if rect.contains(press) {
                        let at = map.inverse() * press;
                        // Clicking away commits the label without starting a new one.
                        if !was_editing || self.mark_at(at, true).is_some() {
                            self.start(ui.ctx(), at);
                        }
                    } else {
                        self.cancel();
                    }
                }
            }
            if self.panning {
                self.pan += ui.input(|i| i.pointer.delta());
                ui.ctx().request_repaint();
                if !ui.input(|i| i.pointer.any_down()) {
                    self.panning = false;
                }
            } else if self.draft.is_some() || self.moving.is_some() || self.resizing.is_some() {
                if ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.primary_released()) {
                    let at = if self.resizing.is_some() {
                        map.inverse() * drag_pos
                    } else {
                        point
                    };
                    self.drag(at, ui.input(|i| i.modifiers.shift));
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    self.finish(ui.ctx(), response.double_clicked());
                    ui.ctx().request_repaint();
                }
            }
        }
        self.update_texture(ui.ctx());
        let p = ui.painter_at(area);
        for i in 1..=12 {
            p.rect_filled(
                rect.translate(vec2(0., 5.)).expand(i as f32),
                i as u8,
                Color32::from_black_alpha(6),
            );
        }
        p.image(
            self.texture.as_ref().unwrap().id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if self.tool == Tool::Text
            && self.editing.is_none()
            && response.hovered()
            && self.mark_at(point, true).is_some()
        {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        self.inline_field(ui, area, map);
        let delta = self.moving.as_ref().map_or(Vec2::ZERO, |m| m.delta);
        let selected = if let Some(resize) = &self.resizing {
            let mut bounds: Option<Rect> = None;
            for mark in &self.doc.scene.marks[self.selected.clone()] {
                let mut mark = (**mark).clone();
                mark.resize(resize.from, resize.to, resize.anchor());
                let mark_bounds = mark.bounds();
                bounds = Some(bounds.map_or(mark_bounds, |current| current.union(mark_bounds)));
            }
            bounds
        } else if !self.selected.is_empty() {
            self.doc
                .scene
                .bounds(self.selected.clone())
                .map(|bounds| bounds.translate(delta))
        } else {
            None
        };
        let draft = self
            .draft
            .as_ref()
            .filter(|m| matches!(m.tool, Tool::Crop | Tool::Blur | Tool::Pixelate))
            .map(Mark::bounds);
        for r in selected.into_iter().chain(draft) {
            let r = map.transform_rect(r);
            p.rect_stroke(
                r.expand(1.),
                1,
                Stroke::new(1., Color32::BLACK),
                StrokeKind::Outside,
            );
            p.rect_stroke(r, 1, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
            for corner in Corner::ALL {
                p.circle_filled(corner.pos(r), 3., Color32::WHITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_during_pan_keeps_the_editor_open() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(100, 50), Settings::default());
        editor.panning = true;
        let input = RawInput {
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| editor.shortcuts(ui.ctx()));
        assert!(!editor.panning);
        assert!(
            !output.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::Close))
        );
    }

    #[test]
    fn right_click_selects_the_topmost_mark_in_image_coordinates() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        let mut arrow = Mark::new(Tool::Arrow, pos2(50., 80.), Color32::RED, 12., false);
        arrow.extend(pos2(200., 80.), false);
        let mut rect = Mark::new(Tool::Rectangle, pos2(35., 40.), Color32::BLUE, 3., true);
        rect.extend(pos2(220., 120.), false);
        editor.doc.add([rect, arrow]);
        editor.choose(Tool::Pen);
        editor.zoom = 1.5;
        let area = Rect::from_min_size(pos2(0., 0.), vec2(348., 248.));
        let frame = |editor: &mut Editor, events| {
            let input = RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| editor.canvas(ui, area, false));
        };
        frame(&mut editor, vec![]);
        let click = |editor: &mut Editor, at: Pos2| {
            let pos = area.center() + (at - editor.doc.scene.crop.center()) * editor.zoom;
            for pressed in [true, false] {
                frame(
                    editor,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Secondary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut editor, pos2(170., 148.));
        assert_eq!(editor.tool, Tool::Pen);
        assert!(editor.selected.is_empty());
        // On the wing, outside the shaft's selection tolerance.
        click(&mut editor, pos2(151., 99.));
        assert_eq!(editor.tool, Tool::Select);
        assert_eq!(editor.selected, 1..2);
        assert!(editor.moving.is_none() && editor.draft.is_none());
        click(&mut editor, pos2(95., 55.));
        assert_eq!(editor.selected, 0..1);
        assert_eq!(editor.doc.scene.marks.len(), 2);
        editor.history(false);
        assert!(editor.doc.scene.marks.is_empty());
    }

    #[test]
    fn select_all_is_scoped_and_group_edits_are_atomic() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        let positions = [pos2(40., 40.), pos2(180., 60.)];
        editor
            .doc
            .add(positions.map(|p| Mark::new(Tool::Number, p, Color32::RED, 20., false)));
        let crop = editor.doc.scene.crop;
        let select_all = |editor: &mut Editor| {
            let input = RawInput {
                events: [true, false]
                    .map(|pressed| Event::Key {
                        key: Key::A,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::COMMAND,
                    })
                    .to_vec(),
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| editor.shortcuts(ui.ctx()));
        };
        select_all(&mut editor);
        assert!(editor.selected.is_empty());
        editor.choose(Tool::Select);
        select_all(&mut editor);
        assert_eq!(editor.selected, 0..2);

        let delta = vec2(23., 12.);
        editor.start(&ctx, positions[1]);
        editor.drag(positions[1] + delta, false);
        editor.finish(&ctx, false);
        let anchors = |editor: &Editor| {
            editor
                .doc
                .scene
                .marks
                .iter()
                .map(|m| m.points[0])
                .collect::<Vec<_>>()
        };
        let moved = positions.map(|p| p + delta);
        assert_eq!(anchors(&editor), moved);
        editor.edit_selected(true);
        assert_eq!(editor.selected, 2..4);
        assert_eq!(anchors(&editor)[2..], moved.map(|p| p + Vec2::splat(12.)));
        editor.edit_selected(false);
        assert_eq!(anchors(&editor), moved);
        editor.history(false);
        assert_eq!(editor.doc.scene.marks.len(), 4);
        editor.history(false);
        assert_eq!(anchors(&editor), moved);
        editor.history(false);
        assert_eq!(anchors(&editor), positions);
        assert_eq!(editor.doc.scene.crop, crop);
    }

    #[test]
    fn deleting_an_earlier_step_does_not_reuse_an_existing_number() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        editor.choose(Tool::Number);
        for x in [30., 90., 150.] {
            editor.start(&ctx, pos2(x, 50.));
            editor.finish(&ctx, false);
        }
        editor.selected = 1..2;
        editor.edit_selected(false);
        editor.start(&ctx, pos2(210., 50.));
        editor.finish(&ctx, false);
        let labels: Vec<_> = editor
            .doc
            .scene
            .marks
            .iter()
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(labels, ["1", "3", "4"]);
    }

    #[test]
    fn export_waits_until_redaction_is_committed() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            directory: dir.path().to_owned(),
            direct: true,
        };
        let mut editor = Editor::new(
            RgbaImage::from_pixel(100, 50, image::Rgba([255; 4])),
            settings,
        );
        editor.choose(Tool::Redact);
        editor.start(&ctx, pos2(10., 10.));
        editor.drag(pos2(30., 30.), false);
        editor.output(&ctx, false, false);
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        editor.finish(&ctx, false);
        editor.choose(Tool::Select);
        editor.start(&ctx, pos2(20., 20.));
        editor.drag(pos2(70., 20.), false);
        editor.output(&ctx, false, false);
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        editor.finish(&ctx, false);
        editor.output(&ctx, false, false);
        let path = dir
            .path()
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let saved = image::open(path).unwrap().to_rgba8();
        assert_eq!(saved[(70, 20)].0, [0, 0, 0, 255]);
        assert_eq!(saved[(20, 20)].0, [255; 4]);
    }

    #[test]
    fn click_and_drag_steps_share_one_counter_and_undo_separately() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        editor.choose(Tool::Number);
        let start = pos2(60., 80.);
        editor.start(&ctx, start);
        editor.drag(start + vec2(1., 1.), false);
        editor.finish(&ctx, false);
        let circle = &editor.doc.scene.marks[0];
        assert_eq!(circle.text, "1");
        assert_eq!(circle.number_center(), start);
        assert!(circle.number_tail().is_none());

        let tip = pos2(215., 135.);
        editor.start(&ctx, start);
        editor.drag(tip, false);
        assert_eq!(
            editor.draft.as_ref().unwrap().number_tail().unwrap().tip,
            tip
        );
        editor.finish(&ctx, false);
        let step = &editor.doc.scene.marks[1];
        assert_eq!(step.text, "2");
        assert_eq!(step.number_center(), start);
        assert!(step.hit(start.lerp(tip, 0.8), 0.));
        assert!(!step.hit(pos2(200., 80.), 0.));
        editor.history(false);
        assert_eq!(editor.doc.scene.marks.len(), 1);
        editor.history(true);
        assert_eq!(editor.doc.scene.marks[1].number_tail().unwrap().tip, tip);
    }

    #[test]
    fn text_drags_in_text_mode_and_click_reopens_without_moving() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(400, 200), Settings::default());
        editor.choose(Tool::Text);
        let mut label = Mark::new(Tool::Text, pos2(10., 10.), Color32::WHITE, 28., false);
        label.text = "Drag me".to_owned();
        editor.doc.add([label]);
        editor.start(&ctx, pos2(20., 20.));
        editor.drag(pos2(140., 80.), false);
        editor.finish(&ctx, false);
        assert_eq!(editor.doc.scene.marks[0].points[0], pos2(130., 70.));
        assert!(editor.editing.is_none());
        editor.start(&ctx, pos2(140., 80.));
        editor.finish(&ctx, false);
        assert_eq!(editor.editing.as_ref().unwrap().index, Some(0));
    }

    #[test]
    fn shift_resize_preserves_aspect_ratio_and_anchor() {
        let from = Rect::from_min_max(pos2(0., 0.), pos2(100., 50.));
        let to = resized_bounds(from, Corner::BottomRight, pos2(200., 80.), true, 1.);
        assert_eq!(to.min, pos2(0., 0.));
        assert!((to.width() / to.height() - 2.0).abs() < 1e-4);
        let shrunk = resized_bounds(from, Corner::TopLeft, pos2(10., 10.), false, 1.);
        assert_eq!(shrunk.max, pos2(100., 50.));
        assert_eq!(shrunk.min, pos2(10., 10.));
    }

    #[test]
    fn clicking_near_a_handle_keeps_the_entire_redaction_and_history() {
        let ctx = Context::default();
        let image = RgbaImage::from_pixel(120, 100, image::Rgba([255; 4]));
        let mut editor = Editor::new(image, Settings::default());
        let mut mask = Mark::new(Tool::Redact, pos2(20., 20.), Color32::BLACK, 1., true);
        mask.extend(pos2(100., 80.), false);
        editor.doc.add([mask]);
        editor.choose(Tool::Select);
        editor.selected = 0..1;
        let map = emath::RectTransform::identity(editor.doc.scene.crop);
        let before = render::flatten(&editor.source, &editor.doc.scene);
        let press = pos2(94., 74.);
        for delta in [Vec2::ZERO, vec2(-1., -1.)] {
            assert!(editor.start_resize(map, press));
            editor.drag(press + delta, false);
            editor.finish(&ctx, false);
            assert!(before == render::flatten(&editor.source, &editor.doc.scene));
        }
        // Drag by the mouse displacement, without jumping to the press point.
        assert!(editor.start_resize(map, press));
        editor.drag(press + vec2(10., 4.), false);
        editor.finish(&ctx, false);
        assert_eq!(editor.doc.scene.marks[0].bounds().max, pos2(110., 84.));
        editor.history(false);
        assert!(before == render::flatten(&editor.source, &editor.doc.scene));
        editor.history(false);
        assert!(editor.doc.scene.marks.is_empty());
    }

    #[test]
    fn resized_step_scales_the_circle_and_pointer_around_the_opposite_corner() {
        let ctx = Context::default();
        for tip in [pos2(60., 60.), pos2(110., 80.)] {
            let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
            editor.choose(Tool::Number);
            editor.start(&ctx, pos2(60., 60.));
            editor.drag(tip, false);
            editor.finish(&ctx, false);
            editor.choose(Tool::Select);
            editor.selected = 0..1;
            let map = emath::RectTransform::identity(editor.doc.scene.crop);
            let before = editor.doc.scene.marks[0].bounds();
            assert!(editor.start_resize(map, before.max));
            editor.drag(before.max + before.size(), false);
            editor.finish(&ctx, false);
            let step = &editor.doc.scene.marks[0];
            assert_eq!(step.bounds().min, before.min);
            assert_eq!(step.bounds().size(), before.size() * 2.);
            assert_eq!(step.width, 40.);
            assert_eq!(step.points[1], before.min + (tip - before.min) * 2.);
        }
    }

    #[test]
    fn size_repeats_survive_the_real_toolbar_slider() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        editor.choose(Tool::Arrow);
        editor.start(&ctx, pos2(20., 20.));
        editor.drag(pos2(200., 20.), false);
        for repeat in [false, true, true, true] {
            let input = RawInput {
                events: vec![Event::Key {
                    key: Key::Minus,
                    physical_key: None,
                    pressed: true,
                    repeat,
                    modifiers: Modifiers::COMMAND,
                }],
                ..Default::default()
            };
            let old = editor.stroke;
            let _ = ctx.run_ui(input, |ui| {
                editor.shortcuts(ui.ctx());
                editor.dock(ui, Rect::from_min_size(Pos2::ZERO, vec2(1000., 700.)));
            });
            assert!(editor.stroke < old);
            assert_eq!(editor.stroke, editor.draft.as_ref().unwrap().width);
        }
    }

    #[test]
    fn corner_handles_resize_selection_with_one_undo() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        let mut rect = Mark::new(Tool::Rectangle, pos2(40., 50.), Color32::RED, 4., false);
        rect.extend(pos2(140., 120.), false);
        editor.doc.add([rect]);
        editor.choose(Tool::Select);
        editor.selected = 0..1;
        let area = Rect::from_min_size(Pos2::ZERO, vec2(348., 248.));
        let frame = |editor: &mut Editor, events| {
            let input = RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| editor.canvas(ui, area, false));
        };
        let screen = |p: Pos2| area.center() + (p - pos2(150., 100.));
        let press = screen(pos2(140., 120.));
        let dest = screen(pos2(200., 160.));
        frame(&mut editor, vec![]);
        frame(
            &mut editor,
            vec![
                Event::PointerMoved(press),
                Event::PointerButton {
                    pos: press,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(editor.resizing.is_some());
        assert!(editor.moving.is_none());
        frame(&mut editor, vec![Event::PointerMoved(dest)]);
        frame(
            &mut editor,
            vec![
                Event::PointerMoved(dest),
                Event::PointerButton {
                    pos: dest,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(editor.resizing.is_none());
        let mark = &editor.doc.scene.marks[0];
        assert_eq!(mark.points, vec![pos2(40., 50.), pos2(200., 160.)]);
        assert_eq!(mark.width, 4.);
        assert_eq!(editor.selected, 0..1);
        editor.history(false);
        assert_eq!(
            editor.doc.scene.marks[0].points,
            vec![pos2(40., 50.), pos2(140., 120.)]
        );
    }

    #[test]
    fn ctrl_size_shortcuts_resize_active_draft_while_drawing() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        editor.choose(Tool::Arrow);
        editor.start(&ctx, pos2(20., 20.));
        editor.drag(pos2(100., 20.), false);
        assert!(editor.draft.is_some());
        let initial = editor.draft.as_ref().unwrap().width;
        let key = |key, repeat| RawInput {
            events: vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat,
                modifiers: Modifiers::COMMAND,
            }],
            ..Default::default()
        };
        let _ = ctx.run_ui(key(Key::Equals, false), |ui| editor.shortcuts(ui.ctx()));
        assert!((editor.draft.as_ref().unwrap().width - initial * 1.1).abs() < 1e-4);
        assert!((editor.stroke - initial * 1.1).abs() < 1e-4);
        let _ = ctx.run_ui(key(Key::Plus, true), |ui| editor.shortcuts(ui.ctx()));
        assert!((editor.draft.as_ref().unwrap().width - initial * 1.21).abs() < 1e-4);
        let _ = ctx.run_ui(key(Key::Minus, false), |ui| editor.shortcuts(ui.ctx()));
        assert!((editor.draft.as_ref().unwrap().width - initial * 1.1).abs() < 1e-4);
        editor.finish(&ctx, false);
        assert!((editor.doc.scene.marks[0].width - initial * 1.1).abs() < 1e-4);
    }

    #[test]
    fn ctrl_plus_and_minus_scale_selected_annotations() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(300, 200), Settings::default());
        let mut rect = Mark::new(Tool::Rectangle, pos2(40., 50.), Color32::RED, 4., false);
        rect.extend(pos2(140., 120.), false);
        editor.doc.add([rect]);
        editor.choose(Tool::Select);
        editor.selected = 0..1;
        let key = |key, repeat| RawInput {
            events: vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat,
                modifiers: Modifiers::COMMAND,
            }],
            ..Default::default()
        };
        let initial = editor.doc.scene.bounds(0..1).unwrap();
        let _ = ctx.run_ui(key(Key::Equals, false), |ui| editor.shortcuts(ui.ctx()));
        let after_plus = editor.doc.scene.bounds(0..1).unwrap();
        assert!((after_plus.width() - initial.width() * 1.1).abs() < 1e-3);
        assert!((after_plus.height() - initial.height() * 1.1).abs() < 1e-3);
        assert!((after_plus.center() - initial.center()).length() < 1e-4);
        assert!((editor.doc.scene.marks[0].width - 4.4).abs() < 1e-4);
        let _ = ctx.run_ui(key(Key::Plus, true), |ui| editor.shortcuts(ui.ctx()));
        let after_repeat = editor.doc.scene.bounds(0..1).unwrap();
        assert!((after_repeat.width() - initial.width() * 1.21).abs() < 1e-3);
        let _ = ctx.run_ui(key(Key::Minus, false), |ui| editor.shortcuts(ui.ctx()));
        assert!((editor.doc.scene.marks[0].bounds().width() - after_plus.width()).abs() < 1e-3);
        assert!((editor.doc.scene.marks[0].width - 4.4).abs() < 1e-4);
        editor.history(false);
        editor.history(false);
        editor.history(false);
        let restored = editor.doc.scene.bounds(0..1).unwrap();
        assert!((restored.width() - initial.width()).abs() < 1e-4);
        assert_eq!(editor.doc.scene.marks[0].width, 4.);

        editor.choose(Tool::Arrow);
        let stroke = editor.stroke;
        let _ = ctx.run_ui(key(Key::Minus, false), |ui| editor.shortcuts(ui.ctx()));
        assert!((editor.stroke - stroke / 1.1).abs() < 1e-4);
        let _ = ctx.run_ui(key(Key::Plus, false), |ui| editor.shortcuts(ui.ctx()));
        assert!((editor.stroke - stroke).abs() < 1e-4);
    }
}
