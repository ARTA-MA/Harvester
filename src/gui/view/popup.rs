use super::super::app::Popup;
use super::*;

impl View {
    pub(super) fn popup(&mut self, popup: &Popup, model: &Dashboard) {
        let (anchor, width) = match popup.choice {
            Choice::Mode => (R::new(16., 274., 196., 34.), 196.),
            Choice::Rule => (R::new(224., 274., 196., 34.), 196.),
            Choice::AttackType => (R::new(16., 484., 196., 31.), 196.),
            Choice::Backend if model.game.is_none() && !model.limits_open => {
                (R::new(244., 381., 160., 32.), 160.)
            }
            Choice::Backend => (R::new(170., 234., 141., 33.), 160.),
            Choice::Window if model.game.is_some() || model.limits_open => {
                (R::new(170., 149., 235., 33.), 235.)
            }
            Choice::Window => (R::new(32., 204., 372., 42.), 372.),
        };
        let count = popup.options.len().min(6);
        let row_height = 34.;
        let height = count as f32 * row_height + 8.;
        let x = anchor.x.clamp(8., W - width - 8.);
        let below = anchor.y + anchor.h + 5.;
        let y = if below + height <= H - 8. {
            below
        } else {
            (anchor.y - height - 5.).max(8.)
        };
        let panel = R::new(x, y, width, height);

        self.hitbox(R::new(0., 0., W, H), Action::Dismiss);
        self.shapes
            .push(Shape::Shadow(panel, 9., 0xa8000000, 8., 22.));
        self.panel(panel, 9., 0xff202834, 0xff465366);

        let last = popup.options.len().saturating_sub(1);
        for visible in 0..count {
            let index = (popup.offset + visible).min(last);
            if index >= popup.options.len() {
                break;
            }
            let row = R::new(
                x + 4.,
                y + 4. + visible as f32 * row_height,
                width - 8.,
                row_height,
            );
            if index == popup.highlighted {
                self.fill(row, 6., 0xff294744);
                self.icon(
                    Icon::CheckCircleFill,
                    R::new(row.x + 10., row.y + 10., 14., 14.),
                    TEAL,
                );
            }
            let left = if index == popup.highlighted { 34. } else { 12. };
            self.label(
                R::new(row.x + left, row.y, row.w - left - 10., row.h),
                popup.options[index].clone(),
                13.,
                if index == popup.highlighted {
                    SemiBold
                } else {
                    Medium
                },
                TEXT,
            );
            self.hitbox(row, Action::Option(index));
        }
    }
}
