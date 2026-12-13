use super::*;
use crate::gui::{
    app::{Dashboard, Tab},
    motion::Motion,
    paint::{self, Fonts},
    view,
};
use anyhow::ensure;
use std::{fmt::Write as _, fs};
use windows_sys::Win32::Graphics::Gdi::*;

pub(super) fn panels(
    dir: &Path,
    fonts: &Fonts,
    mut history: VecDeque<String>,
    events: &[Timed],
    start: u64,
    end: u64,
) -> Result<()> {
    let mut model = Dashboard::new(Config::default(), PathBuf::new(), fonts.clone());
    model.tab = Tab::Activity;
    model.motion = Motion::new(Tab::Activity);
    model.has_replays = false;
    let mut list = "ffconcat version 1.0\n".to_owned();
    let mut time = start;
    let mut index = 0;
    let mut snapshot = |history: &VecDeque<String>, duration: u64| -> Result<()> {
        model.history = history
            .iter()
            .filter_map(|line| line.split_once("  "))
            .map(|(t, v)| (t.to_string(), v.to_string()))
            .collect();
        let file = format!("activity-{index}.png");
        render(&dir.join(&file), &model, fonts)?;
        writeln!(
            list,
            "file '{file}'\noption framerate 1000\nduration {:.3}",
            duration as f64 / 1000.
        )?;
        index += 1;
        Ok(())
    };
    for event in events {
        if matches!(
            event.entry,
            Entry::Activity { .. } | Entry::Failure { .. } | Entry::Clear
        ) {
            // Coalesce changes within one video frame. The final frame always includes the failure.
            let t = event.ms.min(end.saturating_sub(33)).max(start);
            if t >= time + 33 {
                snapshot(&history, t - time)?;
                time = t;
            }
            apply_activity(&mut history, event);
        }
    }
    snapshot(&history, end.saturating_sub(time) + 34)?;
    fs::write(dir.join("activity.ffconcat"), list)?;
    Ok(())
}

fn render(path: &Path, model: &Dashboard, fonts: &Fonts) -> Result<()> {
    let (w, h) = (view::W as usize, view::H as usize);
    let mut bits = std::ptr::null_mut();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // The DIB stays selected only during synchronous painting and the pixel copy.
    let pixels = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        ensure!(!dc.is_null(), "Cannot create Activity drawing context");
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bmp.is_null() {
            DeleteDC(dc);
            anyhow::bail!("Cannot allocate Activity image");
        }
        let old = SelectObject(dc, bmp);
        paint::draw(dc, 1., fonts, &view::render(model).shapes);
        GdiFlush();
        let data = std::slice::from_raw_parts(bits.cast::<u8>(), w * h * 4);
        let mut rgb = Vec::with_capacity(w * h * 3);
        for p in data.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[p[2], p[1], p[0]]);
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        rgb
    };
    image::save_buffer(path, &pixels, w as u32, h as u32, image::ColorType::Rgb8)?;
    Ok(())
}

fn stamp(ms: u64) -> String {
    format!(
        "{}:{:02}:{:02}.{:02}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms / 10 % 100
    )
}
fn safe(s: &str) -> String {
    s.replace('\\', "／")
        .replace('{', "(")
        .replace('}', ")")
        .replace(['\r', '\n'], " ")
}
fn wrap(s: &str) -> String {
    let mut out = String::new();
    let mut col = 0;
    for word in safe(s).split_whitespace() {
        if col + word.chars().count() > 32 && col != 0 {
            out.push_str(r"\N");
            col = 0;
        }
        if col != 0 {
            out.push(' ');
            col += 1;
        }
        out.push_str(word);
        col += word.chars().count();
    }
    out
}
fn marker([x, y]: [i32; 2], [left, top, w, h]: [i32; 4]) -> Option<(i32, i32)> {
    if w <= 0 || h <= 0 || !(left..left + w).contains(&x) || !(top..top + h).contains(&y) {
        return None;
    }
    let scale = (1920. / w as f64).min(1080. / h as f64);
    Some((
        1920 + ((x - left) as f64 * scale).round() as i32,
        40 + ((y - top) as f64 * scale).round() as i32,
    ))
}
pub(super) fn subtitles(
    dir: &Path,
    events: &[Timed],
    gaps: &[(u64, u64)],
    start: u64,
    end: u64,
    reason: &str,
) -> Result<()> {
    let mut ass = String::from(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 4276\nPlayResY: 1120\nWrapStyle: 2\n[V4+ Styles]\nFormat: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding\nStyle: UI,Segoe UI,24,&H00FFFFFF,&H00FFFFFF,&H00202020,&H00000000,0,0,0,0,100,100,0,0,1,1,0,7,0,0,0,1\n[Events]\nFormat: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text\n",
    );
    let mut line = |from: u64, to: u64, text: String| {
        let _ = writeln!(
            ass,
            "Dialogue: 0,{},{},UI,,0,0,0,,{}",
            stamp(from),
            stamp(to.max(from + 10)),
            text
        );
    };
    let dur = end - start + 34;
    for (x, label) in [
        (12, "Game"),
        (1932, "Harvester interactions"),
        (3852, "Activity and errors"),
    ] {
        line(0, dur, format!(r"{{\pos({x},4)\b1}}{label}"));
    }
    line(
        0,
        dur,
        format!(
            r"{{\pos(3856,646)\fs19\c&H89BFFF&}}Gameplay error at +{:.3}s",
            (end - start) as f64 / 1000.
        ),
    );
    line(0, dur, format!(r"{{\pos(3856,681)\fs21}}{}", wrap(reason)));
    for &(from, to) in gaps {
        line(
            from - start,
            to - start,
            r"{\pos(3856,1045)\fs18\c&H89BFFF&}Capture gap · game frame unavailable".into(),
        );
    }
    for e in events {
        let Entry::Input { input, play_rect } = &e.entry else {
            continue;
        };
        let from = e.ms.saturating_sub(start);
        let to = (from + input.duration_ms + 450).min(dur);
        let color = if input.delivered { "62F4BE" } else { "56AAFF" };
        let clip = r"\clip(1920,40,3839,1119)";
        let points: Vec<_> = input
            .points
            .iter()
            .filter_map(|&p| marker(p, *play_rect))
            .collect();
        if let [(x, y), (u, v)] = points.as_slice()
            && input.kind == "drag"
        {
            let (dx, dy) = ((u - x) as f64, (v - y) as f64);
            let len = dx.hypot(dy).max(1.);
            let (a, b) = (
                (-3. * dy / len).round() as i32,
                (3. * dx / len).round() as i32,
            );
            line(
                from,
                to,
                format!(
                    r"{{\an7\pos(0,0){clip}\c&H{color}&\p1}}m {} {} l {} {} {} {} {} {}",
                    x + a,
                    y + b,
                    u + a,
                    v + b,
                    u - a,
                    v - b,
                    x - a,
                    y - b
                ),
            );
            line(
                from,
                to,
                format!(
                    r"{{\an5\move({x},{y},{u},{v},0,{}){clip}\fs38\c&H{color}&}}⊕",
                    input.duration_ms.max(1)
                ),
            );
        } else {
            for (x, y) in points {
                line(
                    from,
                    to,
                    format!(r"{{\an5\pos({x},{y}){clip}\fs42\bord2\c&H{color}&}}⊕"),
                );
            }
        }
        if let Some(&[x, y]) = input.points.first()
            && let Some((px, py)) = marker([x, y], *play_rect)
        {
            let status = if input.delivered {
                ""
            } else {
                " · undelivered"
            };
            let action = if input.kind == "zoom" {
                format!("zoom {:+}", input.notches)
            } else {
                input.kind.into()
            };
            line(
                from,
                to,
                format!(
                    r"{{\pos({},{}){clip}\fs19\c&H{color}&}}{action}{status}",
                    (px + 15).min(3680),
                    (py + 10).min(1088)
                ),
            );
        }
    }
    fs::write(dir.join("overlay.ass"), ass)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_use_the_playable_crop() {
        assert_eq!(marker([820, 450], [20, 0, 1600, 900]), Some((2880, 580)));
        assert_eq!(marker([4, 4], [20, 0, 1600, 900]), None);
    }

    #[test]
    fn repeated_exports_render_the_same_lettering_as_the_dashboard() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let fonts = Fonts::new()?;
        let message = "Around the Base / deploy lower-left half of troop stacks";
        let mut model = Dashboard::new(Config::default(), PathBuf::new(), fonts.clone());
        model.tab = Tab::Activity;
        model.motion = Motion::new(Tab::Activity);
        model.has_replays = false;
        model.history.push_back(("00:23".into(), message.into()));
        let live = dir.path().join("live.png");
        render(&live, &model, &fonts)?;
        let expected = fs::read(live)?;
        for _ in 0..6 {
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        panels(
                            dir.path(),
                            &fonts,
                            [format!("00:23  {message}")].into(),
                            &[],
                            0,
                            1000,
                        )
                    })
                    .join()
                    .unwrap()
            })?;
            assert!(fs::read(dir.path().join("activity-0.png"))? == expected);
        }
        Ok(())
    }
}
