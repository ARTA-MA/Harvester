//! Dashboard layout. All geometry is in 96-DPI logical pixels. The Win32 window
//! and the replay renderer consume the same display list and hit map.
mod editor;
mod home;
mod popup;
mod tabs;

use super::app::{Action, Choice, Dashboard, Field, Tab};
use super::paint::{Align, Art, Color, Icon, Rect, Shape, Weight, measure};
use Align::{Center, Left, Right};
use Rect as R;
use Weight::{Bold, ExtraBold, Medium, SemiBold};
pub use editor::{edit_index_at, edit_rect, exiting_editor_contains};
use harvester::logic::format_number;
use std::time::Instant;

pub const W: f32 = 436.;
pub const H: f32 = 584.;
pub const TRACK_X: f32 = 18.;
pub const TRACK_W: f32 = W - 2. * TRACK_X;
pub const SLIDER_MAX: i64 = 2_000_000;

const BG: Color = 0xff10141c;
const CARD: Color = 0xff191f2a;
const CONTROL: Color = 0xff1c2330;
const EDGE: Color = 0xff303948;
const TEAL: Color = 0xff52e7d1;
const INK: Color = 0xff0a2524;
const TEXT: Color = 0xfff3f6fc;
const MUTED: Color = 0xffb4bfd0;
const GOLD: Color = 0xffffd36e;
const ELIXIR: Color = 0xffff85c7;
const GOOD: Color = 0xff73e9a7;
const ERROR: Color = 0xffffaaa4;
const FOCUS: Color = 0xffa1f9ec;
const TABS: [(f32, f32); 4] = [(16., 91.), (108., 102.), (211., 110.), (322., 98.)];

impl Field {
    // Keep the editor and its source row aligned, including the optional wall row.
    fn row_top(self) -> f32 {
        match self {
            Self::Gold => 318.,
            Self::Elixir => 372.,
            Self::WallStorage => 484.,
            Self::AttackDelay => 387.,
            Self::Skips => 431.,
            Self::Timeout => 475.,
            Self::PanelTimeout => 519.,
        }
    }
}

pub struct View {
    pub shapes: Vec<Shape>,
    pub hits: Vec<(Rect, Action)>,
    now: Instant,
}

fn opacity(color: Color, alpha: f32) -> Color {
    let a = ((color >> 24) as f32 * alpha.clamp(0., 1.)).round() as u32;
    (color & 0x00ff_ffff) | (a << 24)
}

fn lock_blend(m: &Dashboard, frame: Option<super::motion::SessionFrame>) -> f32 {
    // A slow shutdown must not snap the controls back to their locked positions.
    // Hit testing separately requires the worker to have joined.
    let locked = m.busy() && (m.status != "Stopping" || m.motion.reduced);
    frame.map_or(u8::from(locked) as f32, |f| f.locked())
}

fn interrupted(m: &Dashboard, phase: super::motion::Phase) -> Option<super::motion::SessionFrame> {
    m.stop_origin
        .as_ref()
        .and_then(|s| s.frame)
        .filter(|old| old.phase == phase)
}

fn mix(from: Color, to: Color, amount: f32) -> Color {
    let channel = |shift: u32| {
        let a = ((from >> shift) & 255) as f32;
        let b = ((to >> shift) & 255) as f32;
        ((a + (b - a) * amount).round() as u32) << shift
    };
    channel(24) | channel(16) | channel(8) | channel(0)
}

impl View {
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|v| v.1)
    }
    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.shapes.push(Shape::Fill(r, radius, color));
    }
    fn border(&mut self, r: Rect, radius: f32, color: Color, width: f32) {
        self.shapes.push(Shape::Border(r, radius, color, width));
    }
    fn panel(&mut self, r: Rect, radius: f32, face: Color, stroke: Color) {
        self.fill(r, radius, face);
        self.border(r, radius, stroke, 1.);
    }
    fn text(
        &mut self,
        r: Rect,
        s: impl Into<String>,
        size: f32,
        weight: Weight,
        color: Color,
        layout: (Align, f32),
    ) {
        self.shapes.push(Shape::Label(
            r,
            s.into(),
            size,
            layout.0,
            color,
            weight,
            layout.1,
        ));
    }
    fn label(&mut self, r: Rect, s: impl Into<String>, size: f32, weight: Weight, color: Color) {
        self.text(r, s, size, weight, color, (Left, 0.));
    }
    fn value(
        &mut self,
        r: Rect,
        text: String,
        size: f32,
        color: Color,
        tracking: f32,
        align: Align,
    ) {
        let weight = if size >= 18. { Bold } else { SemiBold };
        let width = measure(&text, size, weight, tracking);
        let scale = (r.w / width.max(1.)).min(1.);
        self.text(
            r,
            text,
            (size * scale).max(10.),
            weight,
            color,
            (align, tracking * scale),
        );
    }
    fn hitbox(&mut self, r: Rect, a: Action) {
        self.hits.push((r, a));
    }
    fn icon(&mut self, icon: Icon, r: Rect, color: Color) {
        self.shapes.push(Shape::Icon(icon, r, color));
    }
    fn art(&mut self, art: Art, r: Rect) {
        self.shapes.push(Shape::Art(art, r));
    }
    fn switch(&mut self, r: Rect, on: bool, off: Color) {
        self.fill(r, 10., if on { TEAL } else { off });
        let knob = R::new(r.x + if on { 17. } else { 3. }, r.y + 3., 14., 14.);
        self.shapes
            .push(Shape::Shadow(knob, 7., 0x24000000, 1., 2.));
        self.fill(knob, 7., if on { INK } else { 0xffeff3fc });
    }
    fn picker(&mut self, m: &Dashboard, r: Rect, name: &str, choice: Choice) {
        use super::motion::Phase;

        let locked = m.busy();
        let (session, blend) = if matches!(choice, Choice::Mode | Choice::Rule) {
            let frame = m.motion.session(self.now);
            (frame, lock_blend(m, frame))
        } else {
            (None, u8::from(locked) as f32)
        };
        let bg = mix(CONTROL, 0xff161b24, blend);
        let edge = mix(0xff344050, 0xff242c38, blend);
        let fg = mix(TEXT, MUTED, blend);
        let icon = mix(MUTED, 0xff798798, blend);
        self.panel(r, 7., bg, edge);
        let left = r.x + 12.;
        let mid = r.y + r.h / 2.;
        match choice {
            Choice::Mode => self.icon(Icon::Eye, R::new(left, mid - 5., 16., 10.66), icon),
            Choice::Rule => self.icon(Icon::Intersect, R::new(left, mid - 8., 16., 16.), icon),
            Choice::AttackType => self.icon(Icon::Sword, R::new(left, mid - 7., 16., 16.), icon),
            Choice::Window => self.icon(Icon::Monitor, R::new(left, mid - 7., 13.65, 12.6), icon),
            Choice::Backend => {}
        }
        let inset = if choice == Choice::Backend { 12. } else { 36. };
        self.label(
            R::new(r.x + inset, r.y, r.w - inset - 26., r.h),
            name,
            13.,
            SemiBold,
            fg,
        );
        let (caret, lock) = match session {
            Some(f) if f.phase == Phase::Start => (f.exit(70), f.enter(80, 120)),
            Some(f) if f.phase == Phase::Stop => {
                let (caret, lock) = interrupted(m, Phase::Start)
                    .map_or((0., 1.), |old| (old.exit(70), old.enter(80, 120)));
                (caret + (1. - caret) * f.enter(100, 120), lock * f.exit(70))
            }
            _ => (1. - blend, blend),
        };
        if lock > 0. {
            self.icon(
                Icon::LockSimple,
                R::new(r.x + r.w - 24., mid - 7., 11.56, 13.),
                opacity(0xff8190a8, lock),
            );
        }
        if caret > 0. {
            self.icon(
                Icon::CaretDown,
                R::new(r.x + r.w - 24., mid - 3., 11., 6.),
                opacity(MUTED, caret),
            );
        }
        if !locked {
            self.hitbox(r, Action::Select(choice));
        }
    }
    fn caption(&mut self, m: &Dashboard) {
        self.fill(R::new(0., 0., W, H), 0., BG);
        self.border(R::new(0., 0., W, H), 13., 0xff343c49, 1.);
        self.art(Art::Logo, R::new(18., 12., 19., 23.));
        self.text(
            R::new(45., 1., 142., 43.),
            "HARVESTER",
            15.,
            ExtraBold,
            TEXT,
            (Left, 1.1),
        );
        self.label(
            R::new(156., 1., 58., 43.),
            concat!("v", env!("CARGO_PKG_VERSION")),
            11.,
            Medium,
            MUTED,
        );
        self.fill(R::new(359., 22., 13., 1.5), 0., MUTED);
        self.icon(Icon::X, R::new(400., 16., 13., 13.), MUTED);
        self.hitbox(R::new(345., 0., 40., 44.), Action::Minimize);
        self.hitbox(R::new(385., 0., 51., 44.), Action::Close);
        self.fill(R::new(0., 87., W, 1.), 0., 0xff28303d);
        for (tab, (x, w)) in Tab::ALL.into_iter().zip(TABS) {
            let active = m.tab == tab;
            let color = if active { TEAL } else { MUTED };
            let (icon, rect) = match tab {
                Tab::Home => (
                    if active { Icon::HouseFill } else { Icon::House },
                    R::new(28., 56., 17.28, 18.),
                ),
                Tab::Settings => (Icon::SlidersHorizontal, R::new(119., 58., 18., 15.)),
                Tab::Statistics => (Icon::ChartBar, R::new(222., 57., 18., 16.)),
                Tab::Activity => (Icon::ListBullets, R::new(333., 58., 18., 14.25)),
            };
            self.icon(icon, rect, color);
            let inset = if tab == Tab::Home { 37. } else { 36. };
            self.label(
                R::new(x + inset, 44., w - inset + 2., 42.),
                tab.name(),
                13.,
                if active { Bold } else { SemiBold },
                color,
            );
            self.hitbox(R::new(x, 44., w, 44.), Action::Tab(tab));
        }
        let cursor = m.motion.tab.value(self.now).clamp(0., 3.);
        let (x, w) = TABS[cursor.floor() as usize];
        let (next_x, next_w) = TABS[cursor.ceil() as usize];
        self.fill(
            R::new(
                x + (next_x - x) * cursor.fract(),
                85.,
                w + (next_w - w) * cursor.fract(),
                3.,
            ),
            1.5,
            TEAL,
        );
    }
    fn feedback(&mut self, m: &Dashboard) {
        // Feedback is painted last. Keep editor controls on their panel's fade
        // even when Tab or the pointer reaches them during the opening delay.
        let visibility = |action| {
            if m.edit.is_some() && matches!(action, Action::Save | Action::Dismiss) {
                m.motion.editor(self.now)
            } else {
                1.
            }
        };
        for &(r, action) in &self.hits {
            if (r.w == W && r.h == H) || matches!(action, Action::Slider(_)) {
                continue;
            }
            let (hover, press) = m.motion.highlight(action, self.now);
            let highlight = if matches!(action, Action::Save | Action::Start) {
                hover * 0.05 * (1. - press)
            } else {
                hover * 0.06 + press * 0.12
            };
            let highlight = highlight * visibility(action);
            if highlight > 0. {
                let tint = if action == Action::Close {
                    0xffff6969
                } else {
                    0xffdbffff
                };
                self.shapes
                    .push(Shape::Fill(r, 7., opacity(tint, highlight)));
            }
        }
        if let Some(f) = m.focused
            && !matches!(f, Action::Slider(_))
            && let Some(&(r, _)) = self.hits.iter().find(|(_, a)| *a == f)
            && r.w != W
        {
            self.border(r, 7., opacity(FOCUS, visibility(f)), 2.);
        }
    }
}

pub fn render(m: &Dashboard) -> View {
    render_at(m, Instant::now())
}

pub(super) fn render_at(m: &Dashboard, now: Instant) -> View {
    let mut v = View {
        shapes: Vec::with_capacity(90),
        hits: Vec::with_capacity(20),
        now,
    };
    v.caption(m);
    match m.tab {
        Tab::Home => v.home(m),
        Tab::Settings => v.settings(m),
        Tab::Statistics => v.statistics(m),
        Tab::Activity => v.activity(m),
    }
    if let Some(p) = &m.popup {
        v.popup(p, m);
    }
    if let Some(f) = m.edit.or(m.exiting_edit) {
        v.editor(m, f);
    }
    v.feedback(m);
    v
}

#[cfg(test)]
mod tests;
