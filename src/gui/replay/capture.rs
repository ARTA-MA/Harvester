use super::*;
use anyhow::{bail, ensure};
use harvester::platform::WindowCapture;
use std::{
    io::{BufReader, Read, Write},
    process::{ChildStdin, Stdio},
};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsHungAppWindow, IsIconic};

type Bounds = ([i32; 2], [i32; 4], [i32; 4]);

fn cloaked(game: GameWindow) -> bool {
    let mut flags = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            game.hwnd(),
            DWMWA_CLOAKED as u32,
            (&mut flags as *mut u32).cast(),
            4,
        ) >= 0
            && flags != 0
    }
}

pub(super) fn run(r: &Arc<Recording>) -> Result<()> {
    let mut candidate = 0;
    let mut last_hidden = None;
    while !r.stop.load(Ordering::Acquire) && r.game.is_open() {
        if unsafe { IsIconic(r.game.hwnd()) != 0 || IsHungAppWindow(r.game.hwnd()) != 0 } {
            thread::sleep(Duration::from_millis(80));
            continue;
        }
        let hidden = cloaked(r.game);
        if last_hidden != Some(hidden) {
            candidate = 0;
            last_hidden = Some(hidden);
        }
        let Ok(bounds) = replay_bounds(r.game) else {
            thread::sleep(Duration::from_millis(80));
            continue;
        };
        let modes = [
            (true, "h264_nvenc"),
            (true, "h264_amf"),
            (true, "h264_mf"),
            (false, "h264_nvenc"),
            (false, "h264_amf"),
            (false, "h264_mf"),
            (false, "libx264"),
        ];
        if hidden {
            candidate = candidate.max(3);
        }
        let (gpu_source, encoder) = modes[candidate];
        match stream(r, bounds, hidden, gpu_source, encoder) {
            Ok(()) => continue,
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Err(e.context("Install FFmpeg with gfxcapture, libass and H.264 support or place ffmpeg.exe beside Harvester.exe"));
            }
            Err(e) => {
                let text = format!(
                    "{} / {encoder}: {e:#}",
                    if gpu_source {
                        "Windows Graphics Capture"
                    } else {
                        "PrintWindow"
                    }
                );
                r.record(Instant::now(), Entry::Warning { text: text.clone() });
                candidate += 1;
                if candidate == modes.len() {
                    let _ = r
                        .notify
                        .send(format!("Replay capture interrupted; retrying: {text}"));
                    for _ in 0..30 {
                        if r.stop.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    candidate = 0;
                }
            }
        }
    }
    Ok(())
}

fn stream(
    r: &Arc<Recording>,
    bounds: Bounds,
    hidden: bool,
    gpu_source: bool,
    encoder: &str,
) -> Result<()> {
    let (size, client, [x, y, w, h]) = bounds;
    let clock = format!("settb=1/90000,setpts=(RTCTIME-{})*0.09", r.unix_us);
    let mut cmd = codec(&r.ffmpeg);
    cmd.args(["-copyts", "-filter_complex_threads", "1"]);
    if gpu_source {
        // NVENC and AMF accept the D3D11 BGRA texture directly. MF needs NV12.
        let conversion = if encoder == "h264_mf" {
            "scale_d3d11=format=nv12,"
        } else {
            ""
        };
        let source = format!(
            "gfxcapture=hwnd={}:capture_cursor=0:capture_border=0:display_border=0:max_framerate=30:width=1920:height=1080:resize_mode=scale_aspect:crop_left={}:crop_top={}:crop_right={}:crop_bottom={},{conversion}{clock}[video]",
            r.game.hwnd() as usize,
            x - client[0],
            y - client[1],
            client[0] + client[2] - x - w,
            client[1] + client[3] - y - h
        );
        cmd.args(["-filter_complex", &source, "-map", "[video]"])
            .stdin(Stdio::null());
    } else {
        let size = format!("{}x{}", size[0], size[1]);
        let filter = format!(
            "crop={w}:{h}:{x}:{y},scale=1920:1080:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=fast_bilinear,pad=1920:1080:0:0,setsar=1,format=nv12,{clock}"
        );
        cmd.args([
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
            "-video_size",
            &size,
            "-framerate",
            "30",
            "-i",
            "pipe:0",
            "-filter_threads",
            "1",
            "-vf",
            &filter,
        ])
        .stdin(Stdio::piped());
    }
    cmd.args(["-c:v", encoder]);
    match encoder {
        "h264_nvenc" => {
            cmd.args(["-preset", "p2", "-tune", "ull", "-zerolatency", "1"]);
        }
        "h264_mf" => {
            cmd.args(["-hw_encoding", "1", "-scenario", "display_remoting"]);
        }
        "h264_amf" => {
            cmd.args(["-usage", "ultralowlatency"]);
        }
        _ => {
            cmd.args([
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-threads",
                "2",
            ]);
        }
    }
    cmd.args([
        "-b:v",
        "5M",
        "-maxrate",
        "7M",
        "-bufsize",
        "2M",
        "-g",
        "30",
        "-bf",
        "0",
        "-fps_mode",
        "passthrough",
        "-enc_time_base",
        "1:90000",
        "-f",
        "mpegts",
        "-mpegts_copyts",
        "1",
        "-mpegts_flags",
        "pat_pmt_at_frames",
        "-muxdelay",
        "0",
        "-flush_packets",
        "1",
        "pipe:1",
    ]);
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let errors = thread::spawn(move || {
        let mut text = String::new();
        let _ = BufReader::new(err).take(8192).read_to_string(&mut text);
        text
    });
    let quit = Arc::new(AtomicBool::new(false));
    let writer = child.stdin.take().map(|pipe| {
        let quit = quit.clone();
        let game = r.game;
        thread::spawn(move || feed(game, size, pipe, &quit))
    });
    let started = r.at(Instant::now());
    let shared = r.clone();
    let reader = thread::spawn(move || {
        transport(out, |mut f| {
            // MPEG transport timestamps wrap after about 26.5 hours.
            const WRAP: u64 = (1u64 << 33) / 90;
            let now = shared.at(Instant::now());
            f.ms += (now.saturating_sub(f.ms) + WRAP / 2) / WRAP * WRAP;
            shared.ring.lock().unwrap().push(f);
        })
    });
    let mut reported = false;
    let result = loop {
        if r.stop.load(Ordering::Acquire)
            || !r.game.is_open()
            || unsafe { IsIconic(r.game.hwnd()) != 0 || IsHungAppWindow(r.game.hwnd()) != 0 }
            || cloaked(r.game) != hidden
            || replay_bounds(r.game).ok() != Some(bounds)
        {
            break Ok(());
        }
        if child.try_wait()?.is_some() {
            break Err(anyhow::anyhow!("Encoder exited"));
        }
        let now = r.at(Instant::now());
        let last = r.ring.lock().unwrap().frames.back().map_or(0, |f| f.ms);
        if !reported && last > started {
            let name = format!(
                "{} / {encoder}",
                if gpu_source {
                    "Windows Graphics Capture (D3D11)"
                } else {
                    "PrintWindow"
                }
            );
            r.record(
                Instant::now(),
                Entry::Backend {
                    name: name.clone(),
                    frame_size: size,
                    play_rect: bounds.2,
                },
            );
            let _ = r.notify.send(format!("Instant Replay recording · {name}"));
            reported = true;
        }
        if now.saturating_sub(last.max(started)) > 2500 {
            break Err(anyhow::anyhow!(
                "No timestamped video frames for 2.5 seconds"
            ));
        }
        thread::sleep(Duration::from_millis(80));
    };
    quit.store(true, Ordering::Release);
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    // PrintWindow can block inside the selected game. The writer owns no recording
    // state, and exits on the closed pipe or quit flag once the game responds.
    drop(writer);
    let message = errors.join().unwrap_or_default();
    if !message.trim().is_empty() {
        result.context(message.trim().to_owned())
    } else {
        result
    }
}

fn feed(game: GameWindow, size: [i32; 2], mut pipe: ChildStdin, quit: &AtomicBool) -> Result<()> {
    let mut cap = WindowCapture::new(game.hwnd())?;
    while !quit.load(Ordering::Acquire) && game.is_open() {
        let start = Instant::now();
        let (w, h, data) = cap.bgra()?;
        ensure!([w as i32, h as i32] == size, "Capture resized");
        pipe.write_all(data)?;
        thread::sleep(Duration::from_micros(33_333).saturating_sub(start.elapsed()));
    }
    Ok(())
}

// FFmpeg emits PAT/PMT immediately before every video access unit. Preserve those tables
// with each frame so a keyframe from anywhere in the ring opens as an independent TS.
fn transport(input: impl Read, mut push: impl FnMut(VideoFrame)) -> Result<()> {
    let mut input = BufReader::with_capacity(64 * 1024, input);
    let mut packet = [0u8; 188];
    let mut bytes = Vec::new();
    let mut timing = None;
    loop {
        let read = input.read_exact(&mut packet);
        let at_end = read.is_err();
        if !at_end {
            ensure!(packet[0] == 0x47, "Invalid MPEG-TS sync");
        }
        let pid = (u16::from(packet[1] & 31) << 8) | u16::from(packet[2]);
        let first = packet[1] & 0x40 != 0;
        if at_end || (pid == 0 && first) {
            if let Some((ms, key)) = timing.take() {
                push(VideoFrame {
                    ms,
                    key,
                    bytes: std::mem::take(&mut bytes).into(),
                });
            }
            bytes.clear();
            if at_end {
                return Ok(());
            }
        }
        bytes.extend_from_slice(&packet);
        if bytes.len() > 5 * 1024 * 1024 {
            bail!("Oversized video access unit");
        }
        if pid == 256 && first {
            let adaptation = packet[3] & 0x20 != 0;
            let key = adaptation && packet[4] > 0 && packet[5] & 0x40 != 0;
            let pos = if adaptation {
                5 + usize::from(packet[4])
            } else {
                4
            };
            if let Some(p) = packet.get(pos..pos + 14)
                && p[..3] == [0, 0, 1]
                && p[7] & 0x80 != 0
            {
                let pts = (u64::from((p[9] >> 1) & 7) << 30)
                    | (u64::from(p[10]) << 22)
                    | (u64::from(p[11] >> 1) << 15)
                    | (u64::from(p[12]) << 7)
                    | u64::from(p[13] >> 1);
                timing = Some((pts / 90, key));
            }
        }
    }
}
