use super::*;

/// Keep the original label in the document until the edit is accepted.
/// The canvas hides just that label while the inline field is active.
pub(super) struct InlineText {
    pub index: Option<usize>,
    mark: Mark,
    bounds: Rect,
    id: Id,
    grab_offset: Vec2,
}

impl Editor {
    pub(super) fn begin_text(&mut self, ctx: &Context, mark: Mark, index: Option<usize>) {
        self.invalidate();
        self.tool = Tool::Text;
        self.text_size = mark.width;
        self.color = mark.color;
        let id = Id::unique(("inline annotation", ctx.cumulative_frame_nr()));
        ctx.memory_mut(|m| m.request_focus(id));
        self.editing = Some(InlineText {
            index,
            mark,
            id,
            bounds: Rect::NOTHING,
            grab_offset: Vec2::ZERO,
        });
        ctx.request_repaint();
    }

    pub(super) fn finish_text(&mut self, ctx: &Context, accept: bool) {
        let Some(edit) = self.editing.take() else {
            return;
        };
        ctx.memory_mut(|m| m.surrender_focus(edit.id));
        self.invalidate();
        if accept {
            let mark = edit.mark;
            let empty = mark.text.trim().is_empty();
            if let Some(index) = edit.index {
                let old = &self.doc.scene.marks[index];
                if old.text != mark.text
                    || old.points != mark.points
                    || old.width != mark.width
                    || old.color != mark.color
                {
                    self.doc.checkpoint();
                    if empty {
                        self.doc.scene.marks.remove(index);
                    } else {
                        self.doc.scene.marks[index] = Arc::new(mark);
                    }
                }
            } else if !empty {
                self.doc.add([mark]);
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn click_away(&mut self, ctx: &Context, full: Rect) {
        if Popup::is_any_open(ctx) {
            return;
        }
        let edit = self.editing.as_ref().unwrap();
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    let properties = (114.0..=151.0).contains(&(full.bottom() - p.y));
                    !edit.bounds.contains(p) && !properties
                })
        });
        if clicked_outside {
            self.finish_text(ctx, true);
        }
    }

    // Let TextEdit consume this frame's typing before committing on Enter or export.
    fn text_keys(&mut self, ctx: &Context, selection: bool) {
        if Popup::is_any_open(ctx) {
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command && matches!(key, Key::Plus | Key::Equals) => {
                    if self.adjust_tool_size(true) {
                        ctx.request_repaint();
                    }
                }
                Event::Key {
                    key: Key::Minus,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command => {
                    if self.adjust_tool_size(false) {
                        ctx.request_repaint();
                    }
                }
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => self.finish_text(ctx, false),
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.shift => self.finish_text(ctx, true),
                Event::Key {
                    key: Key::S,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command => {
                    self.finish_text(ctx, true);
                    self.output(ctx, false, modifiers.shift);
                }
                Event::Copy if !selection => {
                    self.finish_text(ctx, true);
                    self.output(ctx, true, false);
                }
                _ => continue,
            }
            break;
        }
    }

    pub(super) fn inline_field(&mut self, ui: &mut Ui, clip: Rect, map: emath::RectTransform) {
        let Some(edit) = self.editing.as_mut() else {
            return;
        };
        let mark = &mut edit.mark;
        mark.color = self.color;
        mark.width = self.text_size;
        let height = mark.width * self.scale;
        let pos = map * mark.points[0];
        let painter = ui.painter_at(clip);
        let handle = Rect::from_center_size(pos + vec2(-17., 9.), Vec2::splat(22.));
        let drag = ui
            .interact(handle.intersect(clip), edit.id.with("move"), Sense::drag())
            .on_hover_cursor(CursorIcon::Grab);
        if drag.drag_started() {
            edit.grab_offset =
                pos - ui.input(|i| i.pointer.press_origin().unwrap_or(handle.center()));
        }
        if (drag.dragged() || drag.drag_stopped())
            && let Some(pointer) = drag.interact_pointer_pos()
        {
            let new_pos = self
                .doc
                .scene
                .crop
                .clamp(map.inverse() * (pointer + edit.grab_offset));
            mark.translate(new_pos - mark.points[0]);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            ui.ctx().request_repaint();
        }

        // Grow with the text. Newlines are explicit, just as in the PNG renderer.
        let mut field = ui.new_child(
            UiBuilder::new()
                .id_salt(edit.id)
                .max_rect(Rect::from_min_size(pos, vec2(clip.width(), clip.height()))),
        );
        field.set_clip_rect(clip);
        field.spacing_mut().interact_size = Vec2::ZERO;
        let font = FontId::proportional(render::text_em(height).clamp(1., 512.));
        let color = mark.color;
        let mut layout = |ui: &Ui, text: &dyn TextBuffer, _: f32| {
            let mut job = egui::text::LayoutJob::simple(
                text.as_str().to_owned(),
                font.clone(),
                color,
                f32::INFINITY,
            );
            job.keep_trailing_whitespace = true;
            job.sections[0].format.line_height = Some(height);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let output = TextEdit::multiline(&mut mark.text)
            .id(edit.id)
            .frame(Frame::NONE)
            .font(font.clone())
            .desired_width(68.)
            .desired_rows(1)
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
            .layouter(&mut layout)
            .show(&mut field);
        if !Popup::is_any_open(ui.ctx()) && ui.memory(|m| m.focused().is_none()) {
            output.response.request_focus();
        }
        let selection = output.cursor_range.is_some_and(|r| !r.is_empty());
        let bounds = output.response.rect.expand(5.);
        edit.bounds = bounds.union(handle);
        painter.rect_stroke(
            bounds.expand(1.),
            4,
            Stroke::new(2., Color32::from_black_alpha(170)),
            StrokeKind::Outside,
        );
        painter.rect_stroke(
            bounds,
            4,
            Stroke::new(1.5, Color32::WHITE),
            StrokeKind::Outside,
        );
        painter.rect_filled(handle, 5, Color32::from_rgb(114, 84, 232));
        painter.text(
            handle.center(),
            Align2::CENTER_CENTER,
            egui_phosphor::regular::ARROWS_OUT_CARDINAL,
            FontId::proportional(16.),
            Color32::WHITE,
        );
        self.text_keys(ui.ctx(), selection);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_size_keys_resize_text_while_editing() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(400, 200), Settings::default());
        let mark = Mark::new(Tool::Text, pos2(30., 25.), Color32::RED, 20., false);
        editor.begin_text(&ctx, mark, None);
        let input = RawInput {
            events: vec![Event::Key {
                key: Key::Equals,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| editor.text_keys(ui.ctx(), false));
        assert!((editor.text_size - 22.0).abs() < 1e-4);
        assert!(editor.editing.is_some());
    }

    #[test]
    fn edit_and_cancel_keep_original_position_and_history() {
        let ctx = Context::default();
        let mut editor = Editor::new(RgbaImage::new(400, 200), Settings::default());
        let mark = Mark::new(Tool::Text, pos2(30., 25.), Color32::RED, 20., false);
        editor.begin_text(&ctx, mark, None);
        editor.editing.as_mut().unwrap().mark.text = "First".into();
        editor.finish_text(&ctx, true);
        let original = (*editor.doc.scene.marks[0]).clone();
        for accept in [false, true] {
            editor.begin_text(&ctx, original.clone(), Some(0));
            let label = &mut editor.editing.as_mut().unwrap().mark;
            label.text = "Second".into();
            label.translate(vec2(10., 5.));
            editor.finish_text(&ctx, accept);
            if accept {
                editor.history(false);
            }
            let restored = &editor.doc.scene.marks[0];
            assert_eq!(restored.text, "First");
            assert_eq!(restored.points, original.points);
        }
        editor.history(true);
        assert_eq!(editor.doc.scene.marks.len(), 1);
        assert_eq!(editor.doc.scene.marks[0].text, "Second");
    }
}
