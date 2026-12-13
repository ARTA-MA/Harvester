use super::*;
use anyhow::{bail, ensure};
use serde_json::json;
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    process::Stdio,
};
use zip::{ZipWriter, write::SimpleFileOptions};

pub(super) fn save(r: &Recording, end: u64, reason: String, mut cfg: Config) -> Result<PathBuf> {
    let start = end.saturating_sub(WINDOW);
    let (frames, mut events, mut history, backend) = {
        let ring = r.ring.lock().unwrap();
        let backend = ring
            .events
            .iter()
            .rev()
            .find(|e| e.ms <= end && matches!(e.entry, Entry::Backend { .. }))
            .or(ring.preceding_backend.as_ref())
            .cloned();
        (
            ring.clip(start, end),
            ring.events
                .iter()
                .filter(|e| e.ms <= end)
                .cloned()
                .collect::<Vec<_>>(),
            ring.baseline.clone(),
            backend,
        )
    };
    events.sort_by_key(|e| e.ms);
    for e in events.iter().take_while(|e| e.ms < start) {
        apply_activity(&mut history, e);
    }
    events.retain(|e| e.ms >= start);
    fs::create_dir_all(&r.folder).context("Create replays folder")?;
    let work = tempfile::tempdir_in(&r.folder)?;
    let dir = work.path();
    let mut gaps = Vec::new();
    let mut last = start;
    let mut ts = BufWriter::new(File::create(dir.join("capture.ts"))?);
    for frame in &frames {
        if frame.ms > last + 250 {
            gaps.push((last, frame.ms));
        }
        ts.write_all(&frame.bytes)?;
        last = last.max(frame.ms);
    }
    if end > last + 250 || frames.is_empty() {
        gaps.push((last, end));
    }
    ts.flush()?;
    drop(ts);
    let frame_count = frames.len();
    let first_ms = frames.first().map_or(start, |f| f.ms);
    drop(frames);
    cfg.extra.clear();
    let mut log = BufWriter::new(File::create(dir.join("events.jsonl"))?);
    writeln!(
        log,
        "{}",
        json!({"type":"replay","version":env!("CARGO_PKG_VERSION"),"clip_unix_ms":r.unix_us/1000+start,
        "trigger_ms":end-start,"trigger":reason,"settings":cfg,"encoder":backend.map(|e|e.entry),"capture_frames_including_preroll":frame_count})
    )?;
    for e in &events {
        let mut value = serde_json::to_value(&e.entry)?;
        value["ms"] = json!(e.ms - start);
        writeln!(log, "{value}")?;
    }
    for &(from, to) in &gaps {
        writeln!(
            log,
            "{}",
            json!({"type":"capture_gap","ms":from-start,"end_ms":to-start})
        )?;
    }
    log.flush()?;
    drop(log);
    let _serial = r.export_lock.lock().unwrap();
    let video = (|| -> Result<()> {
        ensure!(
            frame_count > 0,
            "No game frames were available before the failure"
        );
        overlay::panels(dir, &r.fonts, history, &events, start, end)?;
        overlay::subtitles(dir, &events, &gaps, start, end, &reason)?;
        encode(&r.ffmpeg, dir, start, end, first_ms, &gaps)
    })();
    let mut file = tempfile::NamedTempFile::new_in(&r.folder)?;
    {
        let mut zip = ZipWriter::new(file.as_file_mut());
        let opt = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut add = |name: &str| -> Result<()> {
            zip.start_file(name, opt)?;
            std::io::copy(&mut File::open(dir.join(name))?, &mut zip)?;
            Ok(())
        };
        add("events.jsonl")?;
        if let Err(error) = &video {
            if frame_count > 0 {
                add("capture.ts")?;
            }
            zip.start_file("export-error.txt", opt)?;
            writeln!(zip, "{error:#}")?;
        } else {
            add("replay.mp4")?;
        }
        zip.finish()?;
    }
    let stem = format!("Harvester-{}", r.unix_us / 1000 + end);
    let mut index = 0;
    let path = loop {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("-{index}")
        };
        let path = r.folder.join(format!("{stem}{suffix}.zip"));
        match file.persist_noclobber(&path) {
            Ok(_) => break path,
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                file = e.file;
                index += 1;
            }
            Err(e) => return Err(e.error.into()),
        }
    };
    video.with_context(|| format!("Diagnostics saved to {}", path.display()))?;
    Ok(path)
}

fn encode(
    binary: &Path,
    dir: &Path,
    start: u64,
    end: u64,
    first_ms: u64,
    gaps: &[(u64, u64)],
) -> Result<()> {
    let duration = ((end - start).max(1) as f64 / 1000.).max(1. / 30.);
    let mut blank = String::new();
    for &(from, to) in gaps {
        use std::fmt::Write;
        write!(
            blank,
            "drawbox=x=0:y=0:w=iw:h=ih:color=black:t=fill:enable='gte(t,{:.3})*lt(t,{:.3})',",
            (from - start) as f64 / 1000.,
            (to - start) as f64 / 1000.
        )?;
    }
    let graph = format!(
        "[0:v]setpts=PTS-STARTPTS+({:.3})/TB,fps=30:start_time=0,tpad=stop_mode=clone:stop_duration=30,trim=duration={duration:.6},{blank}setsar=1,split=2[l][r];[l][r]hstack,pad=4276:1120:0:40:color=0x181818[base];[base][1:v]overlay=3840:40:eof_action=repeat,ass=overlay.ass,format=yuv420p[v]",
        (first_ms as i64 - start as i64) as f64 / 1000.
    );
    let mut errors = Vec::new();
    for encoder in [
        "h264_nvenc",
        "av1_nvenc",
        "h264_mf",
        "av1_qsv",
        "av1_amf",
        "libsvtav1",
    ] {
        let mut cmd = codec(binary);
        cmd.current_dir(dir).args([
            "-y",
            "-copyts",
            "-filter_complex_threads",
            "2",
            "-i",
            "capture.ts",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            "activity.ffconcat",
            "-filter_complex",
            &graph,
            "-map",
            "[v]",
            "-an",
            "-c:v",
            encoder,
        ]);
        match encoder {
            "h264_nvenc" | "av1_nvenc" => {
                cmd.args(["-preset", "p3", "-b:v", "12M"]);
            }
            "h264_mf" => {
                cmd.args(["-hw_encoding", "1", "-b:v", "12M"]);
            }
            "libsvtav1" => {
                cmd.args(["-preset", "11", "-crf", "34", "-svtav1-params", "lp=4"]);
            }
            _ => {
                cmd.args(["-b:v", "12M"]);
            }
        }
        let out = cmd
            .args([
                "-t",
                &format!("{duration:.6}"),
                "-movflags",
                "+faststart",
                "replay.mp4",
            ])
            .stdin(Stdio::null())
            .output()?;
        if out.status.success() && fs::metadata(dir.join("replay.mp4")).is_ok_and(|m| m.len() > 512)
        {
            return Ok(());
        }
        errors.push(format!(
            "{encoder}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    bail!("Video export failed: {}", errors.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_clips_at_error_with_one_decodable_preroll() {
        let mut ring = Ring::default();
        for ms in (0..=80_000).step_by(100) {
            ring.push(VideoFrame {
                ms,
                key: ms % 1000 == 0,
                bytes: Arc::from([0u8; 3]),
            });
        }
        let frames = ring.clip(49_350, 79_350);
        assert_eq!(frames.first().unwrap().ms, 49_000);
        assert_eq!(frames.last().unwrap().ms, 79_300);
        assert!(ring.frames.len() < 330);
    }
}
