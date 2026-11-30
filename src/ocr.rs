use crate::{
    imaging::{self, Frame},
    logic::{self, Read},
};
use anyhow::{Context, Result, anyhow, bail};
use ndarray::ArrayView4;
use ort::{
    environment::Environment,
    ep::CPU,
    session::{Session, builder::GraphOptimizationLevel},
    value::TensorRef,
};
use std::{
    env,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Instant,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Auto,
    Gpu,
    Cpu,
}
impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gpu => "gpu",
            Self::Cpu => "cpu",
        }
    }
}
impl std::str::FromStr for Backend {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "auto" => Ok(Self::Auto),
            "gpu" => Ok(Self::Gpu),
            "cpu" => Ok(Self::Cpu),
            _ => bail!("backend must be auto, gpu or cpu"),
        }
    }
}

pub fn model_path() -> Result<PathBuf> {
    ocr_asset(
        "COC_MODEL_PATH",
        "assets/models/ch_PP-OCRv3_rec_infer.onnx",
        None,
    )
}
fn runtime_path() -> Result<PathBuf> {
    ocr_asset(
        "ORT_DYLIB_PATH",
        "assets/runtime/onnxruntime.dll",
        Some("onnxruntime.dll"),
    )
}
fn ocr_asset(override_var: &str, relative: &str, development_dll: Option<&str>) -> Result<PathBuf> {
    if let Some(path) = env::var_os(override_var).map(PathBuf::from) {
        anyhow::ensure!(
            path.is_file(),
            "{override_var} points to a missing file: {}",
            path.display()
        );
        return Ok(path);
    }
    if let Some(name) = development_dll
        && crate::paths::package_root().is_none()
        && let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join(name).is_file()
    {
        // The development executable may also sit directly beside the ORT DLL.
        return Ok(dir.join(name));
    }
    crate::paths::asset_candidates(relative)
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            anyhow!("Missing {relative}; extract the full release beside the executable")
        })
}
fn environment() -> Result<&'static Environment> {
    static ENV: OnceLock<std::result::Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| {
        let p = runtime_path().map_err(|e| e.to_string())?;
        eprintln!("[ocr] runtime={}", p.display());
        let builder = ort::init_from(p).map_err(|e| e.to_string())?;
        builder.build().map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| anyhow!(e.clone()))
}
fn make_session(env: &Environment, model: &Path, gpu: bool) -> Result<Session> {
    let mut builder = Session::builder(env).map_err(|e| anyhow!(e.to_string()))?;
    builder = builder
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| anyhow!(e.to_string()))?;
    let threads = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .clamp(1, 4);
    builder = builder
        .with_intra_threads(threads)
        .map_err(|e| anyhow!(e.to_string()))?;
    if let Some(directory) = env::var_os("COC_ORT_PROFILE_DIR") {
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory).context("Create local inference profile directory")?;
        builder = builder
            .with_profiling(directory.join(if gpu { "native-gpu" } else { "native-cpu" }))
            .map_err(|e| anyhow!(e.to_string()))?;
    }
    if gpu {
        #[cfg(windows)]
        {
            use ort::ep::DirectML;
            builder = builder
                .with_memory_pattern(false)
                .map_err(|e| anyhow!(e.to_string()))?;
            builder = builder
                .with_execution_providers([DirectML::default().build().error_on_failure()])
                .map_err(|e| anyhow!(e.to_string()))?;
        }
        #[cfg(not(windows))]
        bail!("DirectML is supported only on Windows");
    } else {
        builder = builder
            .with_execution_providers([CPU::default().build()])
            .map_err(|e| anyhow!(e.to_string()))?;
    }
    builder
        .commit_from_file(model)
        .map_err(|e| anyhow!(e.to_string()))
        .with_context(|| {
            if gpu {
                "Create DirectML inference session"
            } else {
                "Create CPU inference session"
            }
        })
}

pub struct OcrEngine {
    cpu: Session,
    gpu: Option<Session>,
    chars: Vec<String>,
    input_name: String,
    backend: &'static str,
    profile_enabled: bool,
    _env: Environment,
}
impl OcrEngine {
    pub fn new(backend: Backend) -> Result<Self> {
        let env = environment()?.clone();
        let model = model_path()?;
        eprintln!("[ocr] model={}", model.display());
        let mut cpu = make_session(&env, &model, false)?;
        let (chars, input_name) = metadata(&cpu)?;
        let mut gpu = match backend {
            Backend::Cpu => None,
            _ => match make_session(&env, &model, true) {
                Ok(session) => Some(session),
                Err(error) if backend == Backend::Auto => {
                    eprintln!("[ocr] DirectML session failed ({error:#}); using CPU");
                    None
                }
                Err(error) => {
                    return Err(error).context("GPU backend requested but DirectML is unavailable");
                }
            },
        };
        let (cpu_ms, gpu_ms) = if backend == Backend::Auto
            && let Some(session) = &mut gpu
        {
            let tensor = imaging::prep(&sample_crop()?, false);
            let cpu_ms = benchmark(&mut cpu, &input_name, &tensor, 10)?;
            match benchmark(session, &input_name, &tensor, 10) {
                Ok(ms) => {
                    eprintln!("[ocr] benchmark ms/read: cpu={cpu_ms:.2}, gpu={ms:.2}");
                    (cpu_ms, Some(ms))
                }
                Err(error) => {
                    eprintln!("[ocr] DirectML inference failed ({error:#}); using CPU");
                    gpu = None;
                    (cpu_ms, None)
                }
            }
        } else {
            (0.0, None)
        };
        let selected = select_backend(backend, gpu.is_some(), cpu_ms, gpu_ms)?;
        eprintln!("[ocr] backend={selected}");
        Ok(Self {
            cpu,
            gpu,
            chars,
            input_name,
            backend: selected,
            profile_enabled: env::var_os("COC_ORT_PROFILE_DIR").is_some(),
            _env: env,
        })
    }
    pub fn backend(&self) -> &'static str {
        self.backend
    }
    pub fn read_logits(&mut self, tensor: &[f32]) -> Result<Read> {
        let input = ArrayView4::from_shape((1, 3, 48, 320), tensor).context("Build OCR tensor")?;
        let input = TensorRef::from_array_view(input)?;
        let session = self
            .gpu
            .as_mut()
            .filter(|_| self.backend == "gpu")
            .unwrap_or(&mut self.cpu);
        let outputs = session.run(ort::inputs![self.input_name.as_str()=>input])?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
        if shape.len() != 3 || shape[0] != 1 {
            bail!("Unexpected OCR output tensor shape: {shape:?}");
        }
        logic::decode_ctc(values, shape[1] as usize, shape[2] as usize, &self.chars)
    }
    pub fn read_raw(&mut self, crop: &Frame) -> Result<Read> {
        self.read_logits(&imaging::prep(crop, false))
    }

    pub(crate) fn read_verified_number(&mut self, crop: &Frame) -> Result<Option<i64>> {
        let raw = self.read_raw(crop)?;
        let binary = self.read_logits(&imaging::prep(crop, true))?;
        if raw.value == binary.value {
            return Ok(raw.value);
        }
        // Gold fill and village scenery can become part of a digit in Otsu's
        // monochrome view. Isolate the neutral white lettering on a dark pad.
        let mut glyphs = Frame::solid(crop.width + 8, crop.height + 8, [0; 3]);
        for (i, &[b, g, r]) in crop.bgr.as_chunks::<3>().0.iter().enumerate() {
            let low = b.min(g).min(r);
            if low > 160 && b.max(g).max(r) - low < 45 {
                let j = ((i / crop.width + 4) * glyphs.width + i % crop.width + 4) * 3;
                glyphs.bgr[j..j + 3].fill(low.saturating_sub(160).saturating_mul(3));
            }
        }
        let text = self.read_raw(&glyphs)?;
        if text.value.is_some() && text.confidence >= 0.85 {
            for other in [&raw, &binary] {
                if other.value == text.value && other.confidence >= 0.85 {
                    return Ok(text.value);
                }
            }
        }
        // Preserve the clear color reading when both alternative views are weak.
        Ok((raw.confidence >= 0.92
            && binary.confidence < 0.75
            && (text.confidence < 0.85 || text.value == raw.value))
            .then_some(raw.value)
            .flatten())
    }
    pub fn read_one(&mut self, crop: &Frame, kind: &str, narrow: Option<&Frame>) -> Result<Read> {
        let color = imaging::color_mask(crop, kind);
        let mut runs = vec![
            (
                "raw".to_string(),
                self.read_logits(&imaging::prep(crop, false))?,
            ),
            (
                "otsu".to_string(),
                self.read_logits(&imaging::prep(crop, true))?,
            ),
            (
                "color".to_string(),
                self.read_logits(&imaging::prep(&color, false))?,
            ),
        ];
        if let Some(n) = narrow {
            runs.push((
                "narrow".to_string(),
                self.read_logits(&imaging::prep(n, false))?,
            ));
        }
        Ok(logic::vote(&runs))
    }
    pub fn read_pair(
        &mut self,
        wide: &[Frame; 2],
        narrow: &[Frame; 2],
    ) -> Result<Option<[i64; 2]>> {
        let gold = self.read_one(&wide[0], "gold", Some(&narrow[0]))?.value;
        let elixir = self.read_one(&wide[1], "elixir", Some(&narrow[1]))?.value;
        Ok(match (gold, elixir) {
            (Some(g), Some(e)) => Some([g, e]),
            _ => None,
        })
    }
    pub fn inspect(&mut self, frame: &Frame) -> Result<serde_json::Value> {
        let normalized = frame.normalize();
        let crops = imaging::loot_crops(&normalized)?;
        let (pair, boxes) = if let Some((wide, narrow)) = crops {
            let pair = self.read_pair(&wide, &narrow)?;
            (pair, imaging::loot_boxes(&normalized))
        } else {
            (None, None)
        };
        #[cfg(windows)]
        let rewards = crate::home::attack::rewards::read(&normalized, |crop| {
            self.read_verified_number(crop)
        })?;
        #[cfg(not(windows))]
        let rewards: Option<[i64; 3]> = None;
        let progress = imaging::progress_scores(&normalized);
        Ok(
            serde_json::json!({"battle_rewards":rewards,"width":normalized.width,"height":normalized.height,"boxes":boxes,"gold":pair.map(|v|v[0]),"elixir":pair.map(|v|v[1]),"progress":{"hit":progress.hit(),"cluster":progress.cluster,"blobs":progress.blobs,"group":progress.group,"wall_grid":progress.wall_grid,"reason":progress.reason()}}),
        )
    }
    pub fn benchmark_selected(&mut self, runs: usize) -> Result<f64> {
        let x = imaging::prep(&sample_crop()?, false);
        let session = self
            .gpu
            .as_mut()
            .filter(|_| self.backend == "gpu")
            .unwrap_or(&mut self.cpu);
        benchmark(session, &self.input_name, &x, runs)
    }
    pub fn benchmark_backends(&mut self, runs: usize) -> Result<Vec<(&'static str, f64)>> {
        let tensor = imaging::prep(&sample_crop()?, false);
        let mut timings = vec![(
            "cpu",
            benchmark(&mut self.cpu, &self.input_name, &tensor, runs)?,
        )];
        if let Some(gpu) = &mut self.gpu {
            timings.push(("gpu", benchmark(gpu, &self.input_name, &tensor, runs)?));
        }
        Ok(timings)
    }
}
impl Drop for OcrEngine {
    fn drop(&mut self) {
        if self.profile_enabled {
            for session in std::iter::once(&mut self.cpu).chain(&mut self.gpu) {
                match session.end_profiling() {
                    Ok(path) => eprintln!("[ocr] native profile={path}"),
                    Err(error) => eprintln!("[ocr] profile finalization failed: {error}"),
                }
            }
        }
    }
}
fn metadata(session: &Session) -> Result<(Vec<String>, String)> {
    let input = session
        .inputs()
        .first()
        .ok_or_else(|| anyhow!("OCR model has no input"))?
        .name()
        .to_owned();
    let metadata = session.metadata()?;
    let chars = metadata
        .custom("character")
        .ok_or_else(|| anyhow!("OCR model metadata is missing the 'character' dictionary"))?;
    Ok((
        chars
            .lines()
            .map(str::to_owned)
            .chain(std::iter::once(" ".to_owned()))
            .collect(),
        input,
    ))
}
fn benchmark(session: &mut Session, input_name: &str, tensor: &[f32], runs: usize) -> Result<f64> {
    anyhow::ensure!(runs > 0, "Benchmark needs at least one timed run");
    let input = ArrayView4::from_shape((1, 3, 48, 320), tensor)?;
    let input = TensorRef::from_array_view(input)?;
    let _ = session.run(ort::inputs![input_name=>input.view()])?;
    let start = Instant::now();
    for _ in 0..runs {
        let _ = session.run(ort::inputs![input_name=>input.view()])?;
    }
    Ok(start.elapsed().as_secs_f64() * 1000.0 / runs as f64)
}
fn sample_crop() -> Result<Frame> {
    let rgb =
        image::load_from_memory(include_bytes!("../assets/selftest/sample_1650000.png"))?.to_rgb8();
    let (width, height) = rgb.dimensions();
    let mut bgr = rgb.into_raw();
    for pixel in bgr.as_chunks_mut::<3>().0 {
        pixel.swap(0, 2);
    }
    Frame::new(width as usize, height as usize, bgr)
}

pub fn select_backend(
    backend: Backend,
    dml_available: bool,
    cpu_ms: f64,
    gpu_ms: Option<f64>,
) -> Result<&'static str> {
    match backend {
        Backend::Cpu => Ok("cpu"),
        Backend::Gpu if dml_available => Ok("gpu"),
        Backend::Gpu => bail!("GPU backend requested but DirectML is unavailable"),
        Backend::Auto if dml_available && gpu_ms.is_some_and(|ms| ms < cpu_ms) => Ok("gpu"),
        Backend::Auto => Ok("cpu"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backend_fallback_policy() -> anyhow::Result<()> {
        assert_eq!(select_backend(Backend::Auto, false, 1., None)?, "cpu");
        assert_eq!(select_backend(Backend::Auto, true, 4., Some(3.))?, "gpu");
        assert_eq!(select_backend(Backend::Auto, true, 3., Some(4.))?, "cpu");
        assert!(select_backend(Backend::Gpu, false, 1., None).is_err());
        assert_eq!(select_backend(Backend::Cpu, true, 4., Some(1.))?, "cpu");
        Ok(())
    }
}
