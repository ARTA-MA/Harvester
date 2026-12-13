use anyhow::{Result, ensure};
use std::{
    cell::Cell,
    ptr,
    sync::{Arc, Mutex},
};
use windows_sys::Win32::{
    Graphics::{Gdi::HDC, GdiPlus as gp},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON, IMAGE_ICON, LoadImageW},
};

#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}
#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy)]
pub enum Icon {
    Home,
    Gear,
    Statistics,
    Log,
    Down,
    Close,
    Minimize,
}
pub type Color = u32;
pub enum Shape {
    Fill(Rect, f32, Color),
    Border(Rect, f32, Color, f32),
    Text(Rect, String, f32, Align, Color, bool),
    Icon(Icon, Rect, Color),
    AppIcon(Rect),
}

#[derive(Default)]
struct AppIcon {
    cached: Cell<Option<(i32, HICON)>>,
}
impl AppIcon {
    fn at_size(&self, pixels: i32) -> Option<HICON> {
        if let Some((previous_size, handle)) = self.cached.get()
            && previous_size == pixels
        {
            return Some(handle);
        }
        // Load the matching frame from the executable's primary icon group.
        let handle = unsafe {
            LoadImageW(
                GetModuleHandleW(ptr::null()),
                101usize as *const u16,
                IMAGE_ICON,
                pixels,
                pixels,
                0,
            )
        };
        if handle.is_null() {
            return None;
        }
        if let Some((_, previous)) = self.cached.replace(Some((pixels, handle))) {
            unsafe { DestroyIcon(previous) };
        }
        Some(handle)
    }
    fn draw(&self, graphics: *mut gp::GpGraphics, r: Rect, scale: f32) {
        let pixels = (r.w * scale).round() as i32;
        let Some(icon) = self.at_size(pixels) else {
            return;
        };
        let mut dc = ptr::null_mut();
        unsafe {
            if gp::GdipGetDC(graphics, &mut dc) == gp::Ok {
                DrawIconEx(
                    dc,
                    (r.x * scale).round() as i32,
                    (r.y * scale).round() as i32,
                    icon,
                    pixels,
                    pixels,
                    0,
                    ptr::null_mut(),
                    DI_NORMAL,
                );
                gp::GdipReleaseDC(graphics, dc);
            }
        }
    }
}
impl Drop for AppIcon {
    fn drop(&mut self) {
        if let Some((_, handle)) = self.cached.take() {
            unsafe { DestroyIcon(handle) };
        }
    }
}

struct GdiSession(usize);
impl Drop for GdiSession {
    fn drop(&mut self) {
        unsafe { gp::GdiplusShutdown(self.0) }
    }
}

struct Face {
    collection: *mut gp::GpFontCollection,
    family: *mut gp::GpFontFamily,
    style: i32,
}
impl Face {
    fn load(bytes: &'static [u8]) -> Result<Self> {
        let mut face = Self {
            collection: ptr::null_mut(),
            family: ptr::null_mut(),
            style: 0,
        };
        // The embedded TTF bytes outlive the private collection and every drawing operation.
        unsafe {
            ensure!(
                gp::GdipNewPrivateFontCollection(&mut face.collection) == gp::Ok,
                "Could not create font collection"
            );
            ensure!(
                gp::GdipPrivateAddMemoryFont(
                    face.collection,
                    bytes.as_ptr().cast(),
                    bytes.len() as i32
                ) == gp::Ok,
                "Could not load bundled font"
            );
            let mut count = 0;
            ensure!(
                gp::GdipGetFontCollectionFamilyList(
                    face.collection,
                    1,
                    &mut face.family,
                    &mut count
                ) == gp::Ok
                    && count == 1,
                "Bundled font has no family"
            );
            let mut bold = 0;
            gp::GdipIsStyleAvailable(face.family, gp::FontStyleBold, &mut bold);
            face.style = if bold != 0 {
                gp::FontStyleBold
            } else {
                gp::FontStyleRegular
            };
        }
        Ok(face)
    }
}
impl Drop for Face {
    fn drop(&mut self) {
        unsafe {
            // GdipGetFontCollectionFamilyList lends its family pointer. The
            // private collection releases it together with its loaded fonts.
            if !self.collection.is_null() {
                gp::GdipDeletePrivateFontCollection(&mut self.collection);
            }
        }
    }
}
struct PaintResources {
    body: Face,
    title: Face,
    app_icon: AppIcon,
    _session: GdiSession,
}

// All drawing with these native handles is serialized by the mutex. Device contexts
// and graphics objects are created and destroyed on the thread performing each draw.
unsafe impl Send for PaintResources {}

#[derive(Clone)]
pub struct Fonts(Arc<Mutex<PaintResources>>);

impl Fonts {
    pub fn new() -> Result<Self> {
        let mut token = 0;
        let startup = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        ensure!(
            unsafe { gp::GdiplusStartup(&mut token, &startup, ptr::null_mut()) } == gp::Ok,
            "Windows graphics initialization failed"
        );
        let session = GdiSession(token);
        Ok(Self(Arc::new(Mutex::new(PaintResources {
            body: Face::load(include_bytes!("../../assets/fonts/Outfit-SemiBold.ttf"))?,
            title: Face::load(include_bytes!("../../assets/fonts/RussoOne-Regular.ttf"))?,
            app_icon: AppIcon::default(),
            _session: session,
        }))))
    }
}

struct Canvas {
    graphics: *mut gp::GpGraphics,
    brush: *mut gp::GpSolidFill,
    pen: *mut gp::GpPen,
    format: *mut gp::GpStringFormat,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.format.is_null() {
                gp::GdipDeleteStringFormat(self.format);
            }
            if !self.pen.is_null() {
                gp::GdipDeletePen(self.pen);
            }
            if !self.brush.is_null() {
                gp::GdipDeleteBrush(self.brush.cast());
            }
            if !self.graphics.is_null() {
                gp::GdipDeleteGraphics(self.graphics);
            }
        }
    }
}
impl Canvas {
    fn new(dc: HDC, scale: f32) -> Option<Self> {
        let mut c = Self {
            graphics: ptr::null_mut(),
            brush: ptr::null_mut(),
            pen: ptr::null_mut(),
            format: ptr::null_mut(),
        };
        unsafe {
            if gp::GdipCreateFromHDC(dc, &mut c.graphics) != gp::Ok
                || gp::GdipCreateSolidFill(0xffffffff, &mut c.brush) != gp::Ok
                || gp::GdipCreatePen1(0xffffffff, 1., gp::UnitPixel, &mut c.pen) != gp::Ok
                || gp::GdipCreateStringFormat(gp::StringFormatFlagsNoWrap, 0, &mut c.format)
                    != gp::Ok
            {
                return None;
            }
            gp::GdipSetPageUnit(c.graphics, gp::UnitPixel);
            gp::GdipScaleWorldTransform(c.graphics, scale, scale, gp::MatrixOrderPrepend);
            gp::GdipSetSmoothingMode(c.graphics, gp::SmoothingModeAntiAlias);
            gp::GdipSetTextRenderingHint(c.graphics, gp::TextRenderingHintAntiAliasGridFit);
            gp::GdipSetStringFormatLineAlign(c.format, gp::StringAlignmentCenter);
            gp::GdipSetStringFormatTrimming(c.format, gp::StringTrimmingEllipsisCharacter);
            gp::GdipSetPenLineJoin(c.pen, gp::LineJoinRound);
        }
        Some(c)
    }
    fn pen(&self, color: Color, width: f32) {
        unsafe {
            gp::GdipSetPenColor(self.pen, color);
            gp::GdipSetPenWidth(self.pen, width);
        }
    }
    fn rect(&self, r: Rect, radius: f32, color: Color, stroke: Option<f32>) {
        let d = (2. * radius).min(r.w).min(r.h);
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        unsafe {
            if let Some(w) = stroke {
                self.pen(color, w);
            } else {
                gp::GdipSetSolidFillColor(self.brush, color);
            }
            if d <= 0. {
                if stroke.is_some() {
                    gp::GdipDrawRectangle(self.graphics, self.pen, r.x, r.y, r.w, r.h);
                } else {
                    gp::GdipFillRectangle(self.graphics, self.brush.cast(), r.x, r.y, r.w, r.h);
                }
                return;
            }
            let mut path = ptr::null_mut();
            if gp::GdipCreatePath(gp::FillModeAlternate, &mut path) != gp::Ok {
                return;
            }
            for (x, y, angle) in [
                (r.x, r.y, 180.),
                (r.x + r.w - d, r.y, 270.),
                (r.x + r.w - d, r.y + r.h - d, 0.),
                (r.x, r.y + r.h - d, 90.),
            ] {
                gp::GdipAddPathArc(path, x, y, d, d, angle, 90.);
            }
            gp::GdipClosePathFigure(path);
            if stroke.is_some() {
                gp::GdipDrawPath(self.graphics, self.pen, path);
            } else {
                gp::GdipFillPath(self.graphics, self.brush.cast(), path);
            }
            gp::GdipDeletePath(path);
        }
    }
    fn text(&self, r: Rect, string: &str, size: f32, align: Align, color: Color, face: &Face) {
        if string.is_empty() {
            return;
        }
        let chars = string.encode_utf16().collect::<Vec<_>>();
        let bounds = gp::RectF {
            X: r.x,
            Y: r.y,
            Width: r.w,
            Height: r.h,
        };
        unsafe {
            let mut font = ptr::null_mut();
            if gp::GdipCreateFont(face.family, size, face.style, gp::UnitPixel, &mut font) != gp::Ok
            {
                return;
            }
            gp::GdipSetStringFormatAlign(
                self.format,
                match align {
                    Align::Left => gp::StringAlignmentNear,
                    Align::Center => gp::StringAlignmentCenter,
                    Align::Right => gp::StringAlignmentFar,
                },
            );
            gp::GdipSetSolidFillColor(self.brush, color);
            gp::GdipDrawString(
                self.graphics,
                chars.as_ptr(),
                chars.len() as i32,
                font,
                &bounds,
                self.format,
                self.brush.cast(),
            );
            gp::GdipDeleteFont(font);
        }
    }
    fn icon(&self, kind: Icon, r: Rect, color: Color) {
        let scale = r.w / 24.;
        self.pen(color, 1.9 * scale);
        let line = |points: &[(f32, f32)]| {
            let p = points
                .iter()
                .map(|(x, y)| gp::PointF {
                    X: r.x + x * scale,
                    Y: r.y + y * scale,
                })
                .collect::<Vec<_>>();
            unsafe {
                gp::GdipDrawLines(self.graphics, self.pen, p.as_ptr(), p.len() as i32);
            }
        };
        let ring = |x: f32, y: f32, d: f32| unsafe {
            gp::GdipDrawEllipse(
                self.graphics,
                self.pen,
                r.x + x * scale,
                r.y + y * scale,
                d * scale,
                d * scale,
            );
        };
        match kind {
            Icon::Home => {
                line(&[
                    (3., 10.),
                    (12., 2.5),
                    (21., 10.),
                    (21., 21.),
                    (14., 21.),
                    (14., 13.),
                    (10., 13.),
                    (10., 21.),
                    (3., 21.),
                    (3., 10.),
                ]);
            }
            Icon::Gear => {
                let mut points = Vec::new();
                for i in 0..8 {
                    for (angle, radius) in [
                        (-0.5, 8.),
                        (-0.25, 8.),
                        (-0.18, 10.),
                        (0.18, 10.),
                        (0.25, 8.),
                    ] {
                        let a = (i as f32 + angle) * std::f32::consts::TAU / 8.;
                        points.push((12. + radius * a.cos(), 12. + radius * a.sin()));
                    }
                }
                points.push(points[0]);
                line(&points);
                ring(8.5, 8.5, 7.);
            }
            Icon::Statistics => {
                for (x, y) in [(6., 13.), (12., 8.), (18., 3.)] {
                    line(&[(x, 19.), (x, y)]);
                }
            }
            Icon::Log => {
                self.rect(
                    Rect::new(r.x + 2. * scale, r.y + 3. * scale, 20. * scale, 15. * scale),
                    3. * scale,
                    color,
                    Some(1.6 * scale),
                );
                line(&[(8., 18.), (4., 22.), (4., 17.)]);
                for x in [7., 12., 17.] {
                    ring(x - 0.6, 9.5, 1.2);
                }
            }
            Icon::Down => line(&[(5., 9.), (12., 16.), (19., 9.)]),
            Icon::Close => {
                line(&[(5., 5.), (19., 19.)]);
                line(&[(19., 5.), (5., 19.)]);
            }
            Icon::Minimize => line(&[(5., 12.), (19., 12.)]),
        }
    }
}
pub fn draw(dc: HDC, scale: f32, fonts: &Fonts, shapes: &[Shape]) {
    let fonts = fonts.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(canvas) = Canvas::new(dc, scale) else {
        return;
    };
    for shape in shapes {
        match shape {
            Shape::Fill(r, radius, color) => canvas.rect(*r, *radius, *color, None),
            Shape::Border(r, radius, color, width) => {
                canvas.rect(*r, *radius, *color, Some(*width))
            }
            Shape::Text(r, text, size, align, color, true) => {
                // Match the reference's extended title lettering while keeping the
                // remaining text at its natural width and on the same DPI grid.
                let stretch = 1.38;
                let mut state = 0;
                unsafe {
                    gp::GdipSaveGraphics(canvas.graphics, &mut state);
                    gp::GdipScaleWorldTransform(
                        canvas.graphics,
                        stretch,
                        1.,
                        gp::MatrixOrderPrepend,
                    );
                }
                canvas.text(
                    Rect::new(r.x / stretch, r.y, r.w / stretch, r.h),
                    text,
                    *size,
                    *align,
                    *color,
                    &fonts.title,
                );
                unsafe {
                    gp::GdipRestoreGraphics(canvas.graphics, state);
                }
            }
            Shape::Text(r, text, size, align, color, false) => {
                canvas.text(*r, text, *size, *align, *color, &fonts.body)
            }
            Shape::Icon(icon, r, color) => canvas.icon(*icon, *r, *color),
            Shape::AppIcon(r) => fonts.app_icon.draw(canvas.graphics, *r, scale),
        }
    }
}
