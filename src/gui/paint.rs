use anyhow::{Result, ensure};
use image::{DynamicImage, GenericImageView};
use std::{
    collections::HashMap,
    ptr,
    sync::{Arc, Mutex},
};
use windows_sys::Win32::Graphics::{Gdi::HDC, GdiPlus as gp};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
}
pub type Color = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    AppWindow,
    CaretDown,
    CaretRight,
    ChartBar,
    CheckCircle,
    CheckCircleFill,
    Clock,
    Eye,
    FolderOpen,
    House,
    HouseFill,
    HouseLine,
    Info,
    Intersect,
    ListBullets,
    LockSimple,
    Monitor,
    PauseCircleFill,
    PauseFill,
    PencilSimple,
    PlayFill,
    SkipForward,
    SlidersHorizontal,
    StopCircleFill,
    StopFill,
    Sword,
    Timer,
    Wall,
    X,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    DarkElixir,
    Elixir,
    Gold,
    Logo,
    MatchValley,
    SearchValley,
    StatsValley,
    StoppedValley,
    Valley,
}

pub enum Shape {
    Fill(Rect, f32, Color),
    Border(Rect, f32, Color, f32),
    Label(Rect, String, f32, Align, Color, Weight, f32),
    Icon(Icon, Rect, Color),
    Art(Art, Rect),
    Gradient(Rect, f32, Color, Color, bool),
    Shadow(Rect, f32, Color, f32, f32),
    BeginOpacity(f32),
    EndOpacity,
}

fn font_bytes(weight: Weight) -> &'static [u8] {
    match weight {
        Weight::Medium => include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
        Weight::SemiBold => include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
        Weight::Bold => include_bytes!("../../assets/fonts/Inter-Bold.ttf"),
        Weight::ExtraBold => include_bytes!("../../assets/fonts/Inter-ExtraBold.ttf"),
    }
}

/// Logical text measurement used by layout and input hit testing.
pub fn measure(text: &str, size: f32, weight: Weight, tracking: f32) -> f32 {
    let Ok(face) = ttf_parser::Face::parse(font_bytes(weight), 0) else {
        return text.chars().count() as f32 * size * 0.55;
    };
    layout_text(&face, text, size, tracking, |_, _| {}).0
}

/// Keep alignment, caret hit testing and the positions sent to GDI+ in sync.
/// The second result indicates whether every character has a bundled glyph.
fn layout_text(
    face: &ttf_parser::Face<'_>,
    text: &str,
    size: f32,
    tracking: f32,
    mut place: impl FnMut(char, f32),
) -> (f32, bool) {
    let em = face.units_per_em() as f32;
    let mut width = 0.0;
    let mut previous = None;
    let mut supported = true;
    for (index, c) in text.chars().enumerate() {
        if index > 0 {
            width += tracking;
        }
        let glyph = face.glyph_index(c);
        if let (Some(prev), Some(current)) = (previous, glyph)
            && let Some(kern) = face.tables().kern.and_then(|k| {
                k.subtables
                    .into_iter()
                    .find(|s| s.horizontal)
                    .and_then(|s| s.glyphs_kerning(prev, current))
            })
        {
            width += kern as f32 / em * size;
        }
        place(c, width);
        if let Some(glyph) = glyph {
            width += face.glyph_hor_advance(glyph).unwrap_or(0) as f32 / em * size;
        } else {
            supported = false;
            width += size * 0.5;
        }
        previous = glyph;
    }
    (width.max(0.0), supported)
}

struct GdiSession(usize);
impl Drop for GdiSession {
    fn drop(&mut self) {
        unsafe {
            gp::GdiplusShutdown(self.0);
        }
    }
}

struct Face {
    collection: *mut gp::GpFontCollection,
    family: *mut gp::GpFontFamily,
    style: i32,
    metrics: ttf_parser::Face<'static>,
}
impl Face {
    fn load(bytes: &'static [u8]) -> Result<Self> {
        let metrics = ttf_parser::Face::parse(bytes, 0)
            .map_err(|error| anyhow::anyhow!("Could not read bundled font metrics: {error:?}"))?;
        let mut face = Self {
            collection: ptr::null_mut(),
            family: ptr::null_mut(),
            style: gp::FontStyleRegular,
            metrics,
        };
        // GDI+ also reports synthetic bold as available. Each private collection
        // contains one Inter face, so use only the style declared by that face.
        if face.metrics.is_bold() {
            face.style = gp::FontStyleBold;
        }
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
        }
        Ok(face)
    }
}
impl Drop for Face {
    fn drop(&mut self) {
        unsafe {
            if !self.collection.is_null() {
                gp::GdipDeletePrivateFontCollection(&mut self.collection);
            }
        }
    }
}

struct Bitmap {
    _pixels: Box<[u8]>,
    width: u32,
    height: u32,
    image: *mut gp::GpBitmap,
}
impl Bitmap {
    fn load(bytes: &'static [u8]) -> Result<Self> {
        let decoded = image::load_from_memory(bytes)?;
        let (width, height) = decoded.dimensions();
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        match decoded {
            DynamicImage::ImageLuma8(luma) => {
                for p in luma.pixels() {
                    pixels.extend([255, 255, 255, p.0[0]]);
                }
            }
            _ => {
                for p in decoded.to_rgba8().pixels() {
                    pixels.extend([p.0[2], p.0[1], p.0[0], p.0[3]]);
                }
            }
        }
        Self::from_bgra(width, height, pixels)
    }
    fn from_bgra(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        ensure!(
            pixels.len() == width as usize * height as usize * 4,
            "Invalid UI bitmap size"
        );
        let mut image = ptr::null_mut();
        let pixels = pixels.into_boxed_slice();
        unsafe {
            ensure!(
                gp::GdipCreateBitmapFromScan0(
                    width as i32,
                    height as i32,
                    (width * 4) as i32,
                    0x26200a,
                    pixels.as_ptr(),
                    &mut image
                ) == gp::Ok,
                "Could not create UI bitmap"
            );
        }
        Ok(Self {
            _pixels: pixels,
            width,
            height,
            image,
        })
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            if !self.image.is_null() {
                gp::GdipDisposeImage(self.image.cast());
            }
        }
    }
}

// Keep one bicubic raster per asset. Replacing it on changes to the device
// geometry or tint bounds memory even while a button moves across the window.
struct Sprite {
    source: Bitmap,
    raster: Option<(Rect, Option<Color>, Bitmap)>,
}
impl Sprite {
    fn load(bytes: &'static [u8]) -> Result<Self> {
        Ok(Self {
            source: Bitmap::load(bytes)?,
            raster: None,
        })
    }
}

struct PaintResources {
    fonts: [Face; 4],
    icons: HashMap<Icon, Sprite>,
    art: HashMap<Art, Sprite>,
    shadows: Vec<([u32; 4], Bitmap)>,
    _session: GdiSession,
}
unsafe impl Send for PaintResources {}
#[derive(Clone)]
pub struct Fonts(Arc<Mutex<PaintResources>>);

fn icon_asset(icon: Icon) -> &'static [u8] {
    match icon {
        Icon::AppWindow => include_bytes!("../../assets/ui/app-window.png"),
        Icon::CaretDown => include_bytes!("../../assets/ui/caret-down.png"),
        Icon::CaretRight => include_bytes!("../../assets/ui/caret-right.png"),
        Icon::ChartBar => include_bytes!("../../assets/ui/chart-bar.png"),
        Icon::CheckCircle => include_bytes!("../../assets/ui/check-circle.png"),
        Icon::CheckCircleFill => include_bytes!("../../assets/ui/check-circle-fill.png"),
        Icon::Clock => include_bytes!("../../assets/ui/clock.png"),
        Icon::Eye => include_bytes!("../../assets/ui/eye.png"),
        Icon::FolderOpen => include_bytes!("../../assets/ui/folder-open.png"),
        Icon::House => include_bytes!("../../assets/ui/house.png"),
        Icon::HouseFill => include_bytes!("../../assets/ui/house-fill.png"),
        Icon::HouseLine => include_bytes!("../../assets/ui/house-line.png"),
        Icon::Info => include_bytes!("../../assets/ui/info.png"),
        Icon::Intersect => include_bytes!("../../assets/ui/intersect.png"),
        Icon::ListBullets => include_bytes!("../../assets/ui/list-bullets.png"),
        Icon::LockSimple => include_bytes!("../../assets/ui/lock-simple.png"),
        Icon::Monitor => include_bytes!("../../assets/ui/monitor.png"),
        Icon::PauseCircleFill => include_bytes!("../../assets/ui/pause-circle-fill.png"),
        Icon::PauseFill => include_bytes!("../../assets/ui/pause-fill.png"),
        Icon::PencilSimple => include_bytes!("../../assets/ui/pencil-simple.png"),
        Icon::PlayFill => include_bytes!("../../assets/ui/play-fill.png"),
        Icon::SkipForward => include_bytes!("../../assets/ui/skip-forward.png"),
        Icon::SlidersHorizontal => include_bytes!("../../assets/ui/sliders-horizontal.png"),
        Icon::StopCircleFill => include_bytes!("../../assets/ui/stop-circle-fill.png"),
        Icon::StopFill => include_bytes!("../../assets/ui/stop-fill.png"),
        Icon::Sword => include_bytes!("../../assets/ui/sword.png"),
        Icon::Timer => include_bytes!("../../assets/ui/timer.png"),
        Icon::Wall => include_bytes!("../../assets/ui/wall.png"),
        Icon::X => include_bytes!("../../assets/ui/x.png"),
    }
}
fn art_asset(art: Art) -> &'static [u8] {
    match art {
        Art::DarkElixir => include_bytes!("../../assets/ui/dark-elixir.png"),
        Art::Elixir => include_bytes!("../../assets/ui/elixir.png"),
        Art::Gold => include_bytes!("../../assets/ui/gold.png"),
        Art::Logo => include_bytes!("../../assets/ui/logo.png"),
        Art::MatchValley => include_bytes!("../../assets/ui/match-valley.png"),
        Art::SearchValley => include_bytes!("../../assets/ui/search-valley.png"),
        Art::StatsValley => include_bytes!("../../assets/ui/stats-valley.png"),
        Art::StoppedValley => include_bytes!("../../assets/ui/stopped-valley.png"),
        Art::Valley => include_bytes!("../../assets/ui/valley.png"),
    }
}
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
        let fonts = [
            Face::load(font_bytes(Weight::Medium))?,
            Face::load(font_bytes(Weight::SemiBold))?,
            Face::load(font_bytes(Weight::Bold))?,
            Face::load(font_bytes(Weight::ExtraBold))?,
        ];
        let mut icons = HashMap::new();
        for icon in [
            Icon::AppWindow,
            Icon::CaretDown,
            Icon::CaretRight,
            Icon::ChartBar,
            Icon::CheckCircle,
            Icon::CheckCircleFill,
            Icon::Clock,
            Icon::Eye,
            Icon::FolderOpen,
            Icon::House,
            Icon::HouseFill,
            Icon::HouseLine,
            Icon::Info,
            Icon::Intersect,
            Icon::ListBullets,
            Icon::LockSimple,
            Icon::Monitor,
            Icon::PauseCircleFill,
            Icon::PauseFill,
            Icon::PencilSimple,
            Icon::PlayFill,
            Icon::SkipForward,
            Icon::SlidersHorizontal,
            Icon::StopCircleFill,
            Icon::StopFill,
            Icon::Sword,
            Icon::Timer,
            Icon::Wall,
            Icon::X,
        ] {
            icons.insert(icon, Sprite::load(icon_asset(icon))?);
        }
        let mut art = HashMap::new();
        for item in [
            Art::DarkElixir,
            Art::Elixir,
            Art::Gold,
            Art::Logo,
            Art::MatchValley,
            Art::SearchValley,
            Art::StatsValley,
            Art::StoppedValley,
            Art::Valley,
        ] {
            art.insert(item, Sprite::load(art_asset(item))?);
        }
        Ok(Self(Arc::new(Mutex::new(PaintResources {
            fonts,
            icons,
            art,
            shadows: Vec::new(),
            _session: session,
        }))))
    }
}

struct Canvas {
    graphics: *mut gp::GpGraphics,
    brush: *mut gp::GpSolidFill,
    format: *mut gp::GpStringFormat,
    scale: f32,
    opacity: f32,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.format.is_null() {
                gp::GdipDeleteStringFormat(self.format);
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
            format: ptr::null_mut(),
            scale,
            opacity: 1.,
        };
        unsafe {
            if gp::GdipCreateFromHDC(dc, &mut c.graphics) != gp::Ok
                || gp::GdipCreateSolidFill(0xffffffff, &mut c.brush) != gp::Ok
                || gp::GdipCreateStringFormat(gp::StringFormatFlagsNoWrap, 0, &mut c.format)
                    != gp::Ok
            {
                return None;
            }
            gp::GdipSetPageUnit(c.graphics, gp::UnitPixel);
            gp::GdipScaleWorldTransform(c.graphics, scale, scale, gp::MatrixOrderPrepend);
            gp::GdipSetSmoothingMode(c.graphics, gp::SmoothingModeAntiAlias8x8);
            gp::GdipSetInterpolationMode(c.graphics, gp::InterpolationModeHighQualityBicubic);
            gp::GdipSetPixelOffsetMode(c.graphics, gp::PixelOffsetModeHighQuality);
            gp::GdipSetTextRenderingHint(c.graphics, gp::TextRenderingHintAntiAliasGridFit);
            gp::GdipSetStringFormatLineAlign(c.format, gp::StringAlignmentCenter);
            gp::GdipSetStringFormatTrimming(c.format, gp::StringTrimmingEllipsisCharacter);
        }
        Some(c)
    }
    fn color(&self, color: Color) -> Color {
        let a = (((color >> 24) as f32 * self.opacity).round() as u32).min(255);
        (color & 0x00ff_ffff) | (a << 24)
    }
    fn add_rect(path: *mut gp::GpPath, r: Rect, radius: f32) {
        let d = (2. * radius).min(r.w).min(r.h);
        unsafe {
            if d <= 0. {
                gp::GdipAddPathRectangle(path, r.x, r.y, r.w, r.h);
            } else {
                for (x, y, a) in [
                    (r.x, r.y, 180.),
                    (r.x + r.w - d, r.y, 270.),
                    (r.x + r.w - d, r.y + r.h - d, 0.),
                    (r.x, r.y + r.h - d, 90.),
                ] {
                    gp::GdipAddPathArc(path, x, y, d, d, a, 90.);
                }
                gp::GdipClosePathFigure(path);
            }
        }
    }
    fn path_rect(r: Rect, radius: f32, stroke: Option<f32>) -> *mut gp::GpPath {
        let mut path = ptr::null_mut();
        if unsafe { gp::GdipCreatePath(gp::FillModeAlternate, &mut path) } != gp::Ok {
            return ptr::null_mut();
        }
        Self::add_rect(path, r, radius);
        // An inner contour keeps the entire stroke inside its logical bounds at every DPI.
        if let Some(w) = stroke {
            let inner = Rect::new(r.x + w, r.y + w, r.w - 2. * w, r.h - 2. * w);
            if inner.w > 0. && inner.h > 0. {
                Self::add_rect(path, inner, radius - w);
            }
        }
        path
    }
    fn rect(&self, r: Rect, radius: f32, color: Color, stroke: Option<f32>) {
        if r.w <= 0. || r.h <= 0. || stroke.is_some_and(|w| w <= 0.) {
            return;
        }
        let path = Self::path_rect(r, radius, stroke);
        if path.is_null() {
            return;
        }
        unsafe {
            gp::GdipSetSolidFillColor(self.brush, self.color(color));
            gp::GdipFillPath(self.graphics, self.brush.cast(), path);
            gp::GdipDeletePath(path);
        }
    }
    fn gradient(&self, r: Rect, radius: f32, from: Color, to: Color, vertical: bool) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let path = Self::path_rect(r, radius, None);
        if path.is_null() {
            return;
        }
        unsafe {
            let rect = gp::RectF {
                X: r.x,
                Y: r.y,
                Width: r.w,
                Height: r.h,
            };
            let mut gradient = ptr::null_mut();
            let mode = if vertical {
                gp::LinearGradientModeVertical
            } else {
                gp::LinearGradientModeHorizontal
            };
            // GDI+ line brushes reject WrapModeClamp. Reflect samples at the edges.
            let created = gp::GdipCreateLineBrushFromRect(
                &rect,
                self.color(from),
                self.color(to),
                mode,
                gp::WrapModeTileFlipXY,
                &mut gradient,
            ) == gp::Ok;
            if !created || gp::GdipFillPath(self.graphics, gradient.cast(), path) != gp::Ok {
                gp::GdipSetSolidFillColor(self.brush, self.color(from));
                gp::GdipFillPath(self.graphics, self.brush.cast(), path);
            }
            if created {
                gp::GdipDeleteBrush(gradient.cast());
            }
            gp::GdipDeletePath(path);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        r: Rect,
        string: &str,
        size: f32,
        align: Align,
        color: Color,
        tracking: f32,
        face: &Face,
    ) {
        if string.is_empty() || r.w <= 0. || r.h <= 0. {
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
            gp::GdipSetSolidFillColor(self.brush, self.color(color));
            let metrics = &face.metrics;
            let mut positions = Vec::with_capacity(chars.len());
            let (measured, supported) = layout_text(metrics, string, size, tracking, |ch, x| {
                for _ in 0..ch.len_utf16() {
                    positions.push(gp::PointF { X: x, Y: 0. });
                }
            });
            // Driver strings ignore layout bounds. Use the native ellipsis and
            // font fallback path for long window titles and runtime messages.
            if supported && measured <= r.w + 0.01 {
                let x = match align {
                    Align::Left => r.x,
                    Align::Center => r.x + (r.w - measured) * 0.5,
                    Align::Right => r.x + r.w - measured,
                };
                // GDI+ shifts driver strings half a device pixel up and left in
                // high-quality pixel offset mode. Small grid-fitted Inter glyphs
                // need a further half-pixel to keep the cap height centered.
                let half_pixel = 0.5 / self.scale;
                let baseline = r.y
                    + r.h * 0.5
                    + (metrics.ascender() as f32 + metrics.descender() as f32) * size
                        / (2. * metrics.units_per_em() as f32)
                    + half_pixel
                    + if size * self.scale < 15. {
                        half_pixel
                    } else {
                        0.
                    };
                for point in &mut positions {
                    point.X += x + half_pixel;
                    point.Y = baseline;
                }
                gp::GdipDrawDriverString(
                    self.graphics,
                    chars.as_ptr(),
                    chars.len() as i32,
                    font,
                    self.brush.cast(),
                    positions.as_ptr(),
                    gp::DriverStringOptionsCmapLookup | gp::DriverStringOptionsLimitSubpixel,
                    ptr::null(),
                );
            } else {
                gp::GdipDrawString(
                    self.graphics,
                    chars.as_ptr(),
                    chars.len() as i32,
                    font,
                    &bounds,
                    self.format,
                    self.brush.cast(),
                );
            }
            gp::GdipDeleteFont(font);
        }
    }
    fn image(&self, bitmap: &Bitmap, r: Rect, tint: Option<Color>) -> bool {
        if self.opacity <= 0. {
            return true;
        }
        unsafe {
            let mut attrs = ptr::null_mut();
            let attrs_ref = if tint.is_some() || self.opacity < 1. {
                if gp::GdipCreateImageAttributes(&mut attrs) != gp::Ok {
                    ptr::null()
                } else {
                    let mut matrix = gp::ColorMatrix { m: [0.; 25] };
                    matrix.m[24] = 1.;
                    if let Some(color) = tint {
                        // Icons and shadows use the source alpha as a mask.
                        let c = self.color(color);
                        matrix.m[15] = ((c >> 16) & 255) as f32 / 255.;
                        matrix.m[16] = ((c >> 8) & 255) as f32 / 255.;
                        matrix.m[17] = (c & 255) as f32 / 255.;
                        matrix.m[18] = (c >> 24) as f32 / 255.;
                    } else {
                        // Keep the original artwork's RGB as its panel fades.
                        matrix.m[0] = 1.;
                        matrix.m[6] = 1.;
                        matrix.m[12] = 1.;
                        matrix.m[18] = self.opacity;
                    }
                    gp::GdipSetImageAttributesColorMatrix(
                        attrs,
                        gp::ColorAdjustTypeBitmap,
                        1,
                        &matrix,
                        ptr::null(),
                        gp::ColorMatrixFlagsDefault,
                    );
                    attrs as *const gp::GpImageAttributes
                }
            } else {
                ptr::null()
            };
            let status = gp::GdipDrawImageRectRect(
                self.graphics,
                bitmap.image.cast(),
                r.x,
                r.y,
                r.w,
                r.h,
                0.,
                0.,
                bitmap.width as f32,
                bitmap.height as f32,
                gp::UnitPixel,
                attrs_ref,
                0,
                ptr::null_mut(),
            );
            if !attrs.is_null() {
                gp::GdipDisposeImageAttributes(attrs);
            }
            status == gp::Ok
        }
    }
    fn rasterize(source: &Bitmap, bounds: Rect, tint: Option<Color>) -> Option<Bitmap> {
        let mut dst = Bitmap {
            _pixels: Box::default(),
            width: (bounds.x + bounds.w).ceil() as u32,
            height: (bounds.y + bounds.h).ceil() as u32,
            image: ptr::null_mut(),
        };
        let mut layer = Self {
            graphics: ptr::null_mut(),
            brush: ptr::null_mut(),
            format: ptr::null_mut(),
            scale: 1.,
            opacity: 1.,
        };
        unsafe {
            // GDI+ owns the transparent 32bpp premultiplied ARGB storage.
            if gp::GdipCreateBitmapFromScan0(
                dst.width as i32,
                dst.height as i32,
                0,
                0xe200b,
                ptr::null(),
                &mut dst.image,
            ) != gp::Ok
                || gp::GdipGetImageGraphicsContext(dst.image.cast(), &mut layer.graphics) != gp::Ok
            {
                return None;
            }
            gp::GdipGraphicsClear(layer.graphics, 0);
            gp::GdipSetPageUnit(layer.graphics, gp::UnitPixel);
            gp::GdipSetSmoothingMode(layer.graphics, gp::SmoothingModeAntiAlias8x8);
            gp::GdipSetInterpolationMode(layer.graphics, gp::InterpolationModeHighQualityBicubic);
            gp::GdipSetPixelOffsetMode(layer.graphics, gp::PixelOffsetModeHighQuality);
        }
        if !layer.image(source, bounds, tint) {
            return None;
        }
        Some(dst)
    }
    fn sprite(&self, sprite: &mut Sprite, r: Rect, tint: Option<Color>) {
        if self.opacity <= 0. {
            return;
        }
        // Keep tint and layer alpha in a single color matrix for fading icons.
        if self.opacity < 1. && tint.is_some() {
            self.image(&sprite.source, r, tint);
            return;
        }
        let x = r.x * self.scale;
        let y = r.y * self.scale;
        let bounds = Rect::new(
            x - x.floor(),
            y - y.floor(),
            r.w * self.scale,
            r.h * self.scale,
        );
        if !matches!(&sprite.raster, Some((b, t, _)) if *b == bounds && *t == tint) {
            sprite.raster =
                Self::rasterize(&sprite.source, bounds, tint).map(|b| (bounds, tint, b));
        }
        if let Some((_, _, bitmap)) = &sprite.raster {
            // The raster already includes the fractional device-pixel position.
            // Apply live layer opacity only on the final, unscaled draw.
            let dst = Rect::new(
                x.floor(),
                y.floor(),
                bitmap.width as f32,
                bitmap.height as f32,
            );
            unsafe {
                gp::GdipResetWorldTransform(self.graphics);
                let drawn = self.image(bitmap, dst, None);
                gp::GdipScaleWorldTransform(
                    self.graphics,
                    self.scale,
                    self.scale,
                    gp::MatrixOrderPrepend,
                );
                if drawn {
                    return;
                }
            }
        }
        self.image(&sprite.source, r, tint);
    }
}

fn shadow_mask(width: u32, height: u32, pad: f32, radius: f32, sigma: f32) -> Result<Bitmap> {
    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    let mask = image::GrayImage::from_fn(width, height, |x, y| {
        let dx = ((x as f32 + 0.5 - cx).abs() - (cx - pad - radius)).max(0.);
        let dy = ((y as f32 + 0.5 - cy).abs() - (cy - pad - radius)).max(0.);
        image::Luma([if dx * dx + dy * dy <= radius * radius {
            255
        } else {
            0
        }])
    });
    // Small knobs need a precise kernel. Three box passes are cheaper on large panels.
    let mask = if sigma <= 2. {
        image::imageops::blur(&mask, sigma)
    } else {
        image::imageops::fast_blur(&mask, sigma)
    };
    let pixels = mask
        .into_raw()
        .into_iter()
        .flat_map(|a| [255, 255, 255, a])
        .collect();
    Bitmap::from_bgra(width, height, pixels)
}

fn shadow(
    canvas: &Canvas,
    cache: &mut Vec<([u32; 4], Bitmap)>,
    r: Rect,
    radius: f32,
    color: Color,
    offset_y: f32,
    blur: f32,
) {
    if r.w <= 0. || r.h <= 0. || canvas.opacity <= 0. {
        return;
    }
    if blur <= 0. {
        canvas.rect(
            Rect::new(r.x, r.y + offset_y, r.w, r.h),
            radius,
            color,
            None,
        );
        return;
    }
    // Rasterize once in logical pixels. Position, DPI, tint and opacity are applied at draw time.
    let sigma = blur * 0.5;
    let pad = (3. * sigma).ceil();
    let width = (r.w + 2. * pad).ceil() as u32;
    let height = (r.h + 2. * pad).ceil() as u32;
    let key = [width, height, radius.to_bits(), sigma.to_bits()];
    let bitmap = if let Some((_, bitmap)) = cache.iter().find(|(k, _)| *k == key) {
        bitmap
    } else {
        let Ok(bitmap) = shadow_mask(width, height, pad, radius, sigma) else {
            return;
        };
        if cache.len() >= 8 {
            cache.remove(0);
        }
        cache.push((key, bitmap));
        &cache.last().unwrap().1
    };
    let bounds = Rect::new(
        r.x - pad,
        r.y + offset_y - pad,
        r.w + 2. * pad,
        r.h + 2. * pad,
    );
    canvas.image(bitmap, bounds, Some(color));
}

pub fn draw(dc: HDC, scale: f32, fonts: &Fonts, shapes: &[Shape]) {
    let mut resources = fonts.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut canvas) = Canvas::new(dc, scale) else {
        return;
    };
    let mut opacity = vec![1.0f32];
    for shape in shapes {
        match shape {
            Shape::Fill(r, rad, c) => canvas.rect(*r, *rad, *c, None),
            Shape::Border(r, rad, c, w) => canvas.rect(*r, *rad, *c, Some(*w)),
            Shape::Label(r, text, size, align, color, weight, tracking) => {
                let idx = match weight {
                    Weight::Medium => 0,
                    Weight::SemiBold => 1,
                    Weight::Bold => 2,
                    Weight::ExtraBold => 3,
                };
                canvas.text(
                    *r,
                    text,
                    *size,
                    *align,
                    *color,
                    *tracking,
                    &resources.fonts[idx],
                );
            }
            Shape::Icon(icon, r, c) => {
                if let Some(sprite) = resources.icons.get_mut(icon) {
                    canvas.sprite(sprite, *r, Some(*c));
                }
            }
            Shape::Art(art, r) => {
                if let Some(sprite) = resources.art.get_mut(art) {
                    canvas.sprite(sprite, *r, None);
                }
            }
            Shape::Gradient(r, rad, a, b, h) => canvas.gradient(*r, *rad, *a, *b, *h),
            Shape::Shadow(r, rad, c, offset_y, blur) => shadow(
                &canvas,
                &mut resources.shadows,
                *r,
                *rad,
                *c,
                *offset_y,
                *blur,
            ),
            Shape::BeginOpacity(alpha) => {
                let next = opacity.last().copied().unwrap_or(1.0) * alpha.clamp(0.0, 1.0);
                opacity.push(next);
                canvas.opacity = next;
            }
            Shape::EndOpacity => {
                if opacity.len() > 1 {
                    opacity.pop();
                }
                canvas.opacity = opacity.last().copied().unwrap_or(1.0);
            }
        }
    }
}
