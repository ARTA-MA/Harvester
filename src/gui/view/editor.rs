use super::*;

const EDIT_SIZE: f32 = 16.;
const EDIT_WEIGHT: Weight = SemiBold;

fn panel_rect(m: &Dashboard, f: Field, now: Instant) -> Rect {
    let (x, width) = match f {
        Field::Gold | Field::Elixir => (118., 302.),
        Field::WallStorage if !m.cfg.auto_attack => (16., 350.),
        Field::WallStorage => (70., 350.),
        _ => (55., 350.),
    };
    // Only the gold row has enough space for the panel below its trigger.
    let height = 160.;
    let gap = 7.;
    let y = if f == Field::Gold {
        f.row_top() + 30. + gap
    } else {
        f.row_top() - height - gap
    };
    R::new(x, y + m.motion.editor_offset(now), width, height)
}

fn field_rect(panel: Rect) -> Rect {
    R::new(panel.x + 15., panel.y + 45., panel.w - 30., 36.)
}

pub fn edit_rect(m: &Dashboard) -> Rect {
    let f = m.edit.or(m.exiting_edit).unwrap_or(Field::Gold);
    field_rect(panel_rect(m, f, Instant::now()))
}

pub fn exiting_editor_contains(m: &Dashboard, x: f32, y: f32) -> bool {
    let now = Instant::now();
    m.exiting_edit
        .is_some_and(|field| m.motion.editor(now) > 0. && panel_rect(m, field, now).contains(x, y))
}

fn utf16_boundaries(text: &str) -> Vec<(usize, usize)> {
    let mut boundaries = Vec::with_capacity(text.chars().count() + 1);
    boundaries.push((0, 0));
    let mut units = 0;
    for (byte, character) in text.char_indices() {
        units += character.len_utf16();
        boundaries.push((byte + character.len_utf8(), units));
    }
    boundaries
}

fn byte_at_utf16(text: &str, index: usize, round_up: bool) -> usize {
    let units = index.min(text.encode_utf16().count());
    for (byte, boundary) in utf16_boundaries(text) {
        if boundary == units {
            return byte;
        }
        if boundary > units {
            if round_up {
                return byte;
            }
            return text[..byte]
                .char_indices()
                .last()
                .map_or(0, |(previous, _)| previous);
        }
    }
    text.len()
}

fn display_range(text: &str, selection: (usize, usize), width: f32) -> (usize, usize) {
    let boundaries = utf16_boundaries(text);
    let focus = if selection.0 == selection.1 {
        selection.0
    } else {
        selection.1
    };
    let focus_byte = byte_at_utf16(text, focus, false);
    let focus_index = boundaries
        .iter()
        .position(|(byte, _)| *byte == focus_byte)
        .unwrap_or(0);
    let mut first = focus_index;
    let mut last = focus_index;

    while first > 0 {
        let candidate = measure(
            &text[boundaries[first - 1].0..boundaries[last].0],
            EDIT_SIZE,
            EDIT_WEIGHT,
            0.,
        );
        if candidate > width {
            break;
        }
        first -= 1;
    }
    while last + 1 < boundaries.len() {
        let candidate = measure(
            &text[boundaries[first].0..boundaries[last + 1].0],
            EDIT_SIZE,
            EDIT_WEIGHT,
            0.,
        );
        if candidate > width {
            break;
        }
        last += 1;
    }

    (boundaries[first].0, boundaries[last].0)
}

pub fn edit_index_at(m: &Dashboard, x: f32) -> usize {
    let rect = edit_rect(m);
    let text = &m.edit_text;
    let selection = m.edit_selection;
    let text_left = rect.x + 12.;
    let text_width = (rect.w - 20.).max(0.);
    let (start, end) = display_range(text, selection, text_width);
    let target = (x - text_left).clamp(0., text_width);
    let mut best = text[start..end].encode_utf16().count();
    let mut distance = f32::INFINITY;
    for (offset, _) in text[start..end].char_indices() {
        let byte = start + offset;
        let width = measure(&text[start..byte], EDIT_SIZE, EDIT_WEIGHT, 0.);
        if (width - target).abs() < distance {
            distance = (width - target).abs();
            best = text[..byte].encode_utf16().count();
        }
    }
    let end_width = measure(&text[start..end], EDIT_SIZE, EDIT_WEIGHT, 0.);
    if (end_width - target).abs() < distance {
        best = text[..end].encode_utf16().count();
    }
    best
}

impl View {
    pub(super) fn editor(&mut self, m: &Dashboard, f: Field) {
        // The focus shade starts before the panel moves into place.
        self.shapes
            .push(Shape::BeginOpacity(m.motion.shade(self.now)));
        let shade = R::new(1., 44., W - 2., H - 45.);
        self.fill(shade, 0., 0x8f050810);
        if matches!(f, Field::Gold | Field::Elixir) {
            self.amount_anchor(m, f, true);
        }
        self.shapes.push(Shape::EndOpacity);

        let panel = panel_rect(m, f, self.now);
        let Rect { x, y, w, .. } = panel;
        self.shapes
            .push(Shape::BeginOpacity(m.motion.editor(self.now)));
        self.shapes
            .push(Shape::Shadow(panel, 12., 0x99030509, 9., 30.));
        self.panel(panel, 12., 0xff202834, 0xff465366);
        let accent = match f {
            Field::Gold => GOLD,
            Field::Elixir => ELIXIR,
            _ => TEAL,
        };
        let art = R::new(x + 15., y + 12., 22.88, 22.88);
        let icon = R::new(x + 16., y + 13., 20., 20.);
        match f {
            Field::Gold => self.art(Art::Gold, art),
            Field::Elixir => self.art(Art::Elixir, art),
            Field::WallStorage => {
                self.icon(Icon::Wall, R::new(x + 16., y + 15., 20., 15.4), accent)
            }
            Field::AttackDelay => self.icon(Icon::Sword, icon, accent),
            Field::Skips => self.icon(
                Icon::SkipForward,
                R::new(x + 18., y + 13., 16.7, 20.),
                accent,
            ),
            Field::Timeout | Field::PanelTimeout => {
                self.icon(Icon::Timer, R::new(x + 17., y + 13., 17.14, 20.), accent)
            }
        }
        self.label(
            R::new(x + 48., y + 10., w - 64., 26.),
            f.name(),
            15.,
            SemiBold,
            TEXT,
        );
        let field = field_rect(panel);
        let error = m.edit_error.as_ref();
        let invalid = error.is_some();
        self.panel(field, 7., BG, if invalid { 0xffff938e } else { accent });

        // Draw the exact draft from the native edit control. Its horizontal scroll
        // keeps the caret visible, so render the corresponding fitting slice here.
        let text = &m.edit_text;
        let (start, end) = display_range(text, m.edit_selection, (field.w - 20.).max(0.));
        let text_left = field.x + 12.;
        let (selection_start, selection_end) = m.edit_selection;
        let selected_start = byte_at_utf16(text, selection_start.min(selection_end), false);
        let selected_end = byte_at_utf16(text, selection_start.max(selection_end), true);
        let visible_selection_start = selected_start.max(start);
        let visible_selection_end = selected_end.min(end);
        if visible_selection_start < visible_selection_end {
            let left = text_left
                + measure(
                    &text[start..visible_selection_start],
                    EDIT_SIZE,
                    EDIT_WEIGHT,
                    0.,
                );
            let width = measure(
                &text[visible_selection_start..visible_selection_end],
                EDIT_SIZE,
                EDIT_WEIGHT,
                0.,
            )
            .max(2.);
            self.fill(R::new(left, field.y + 5., width, 26.), 4., 0xff315972);
        }
        self.label(
            R::new(text_left, field.y, field.w - 20., field.h),
            &text[start..end],
            EDIT_SIZE,
            EDIT_WEIGHT,
            TEXT,
        );
        if m.edit_caret {
            let caret_byte = byte_at_utf16(text, selection_start, false).clamp(start, end);
            let mut caret =
                text_left + measure(&text[start..caret_byte], EDIT_SIZE, EDIT_WEIGHT, 0.);
            if selection_start == selection_end && !text.is_empty() && caret_byte == text.len() {
                caret = (caret + 2.).min(field.x + field.w - 4.);
            }
            self.fill(
                R::new(caret, field.y + 8., 1.5, 20.),
                0.,
                if invalid { ERROR } else { accent },
            );
        }
        let hint = if invalid {
            error.unwrap().as_str()
        } else {
            match f {
                Field::Gold | Field::Elixir => "You can enter more than 2,000,000.",
                Field::WallStorage => "Enter a storage percentage from 1 to 100.",
                Field::AttackDelay => "Enter 0 to 5,000 milliseconds.",
                Field::Skips => "Enter zero or a positive whole number.",
                Field::Timeout | Field::PanelTimeout => "Enter a positive number of seconds.",
            }
        };
        self.label(
            R::new(x + 15., y + 84., w - 30., 22.),
            hint,
            12.5,
            Medium,
            if invalid { ERROR } else { 0xffc2cddc },
        );
        let cancel_width = (w - 42.) / 2.;
        let cancel = R::new(x + 15., y + 112., cancel_width, 34.);
        let save = R::new(
            x + cancel_width + 24.,
            y + 112.,
            w - cancel_width - 39.,
            34.,
        );
        self.panel(cancel, 8., 0xff303b4d, 0xff404b5f);
        self.text(cancel, "Cancel", 13., SemiBold, TEXT, (Center, 0.));
        let valid = !invalid;
        if valid {
            let press = m.motion.highlight(Action::Save, self.now).1;
            self.fill(save, 8., mix(TEAL, 0xff27bfa8, press));
            self.border(save, 8., mix(TEAL, FOCUS, press), 1. + press);
        } else {
            self.fill(save, 8., 0xff374450);
        }
        self.text(
            save,
            "Save",
            13.,
            Bold,
            if valid { INK } else { MUTED },
            (Center, 0.),
        );
        if m.edit.is_some() {
            self.hits
                .retain(|(_, action)| matches!(*action, Action::Minimize | Action::Close));
            self.hitbox(cancel, Action::Dismiss);
            if valid {
                self.hitbox(save, Action::Save);
            }
        }
        self.shapes.push(Shape::EndOpacity);
    }
}
