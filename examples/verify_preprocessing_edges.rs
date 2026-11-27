use anyhow::{Context, Result, ensure};
use harvester::imaging::{Frame, otsu, prep, resize_cubic};
use serde::Deserialize;
use serde_json::json;
use std::{fs, path::PathBuf};

#[derive(Deserialize)]
struct Reference {
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Case {
    id: String,
    input_image: String,
    preprocessed_image: String,
    resized_image: String,
    expected_tensor: String,
    binarize: bool,
    resized_width: usize,
}
fn different(a: &Frame, b: &Frame) -> Result<usize> {
    ensure!(
        a.width == b.width && a.height == b.height,
        "Image dimensions differ"
    );
    Ok(a.bgr.iter().zip(&b.bgr).filter(|(a, b)| a != b).count())
}
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .context("Expected read-only reference directory")?,
    );
    let out = PathBuf::from(args.next().context("Expected new result directory")?);
    ensure!(
        !out.exists(),
        "Preserve existing result directory; use a new path"
    );
    fs::create_dir_all(&out)?;
    let reference: Reference = serde_json::from_slice(&fs::read(root.join("reference.json"))?)?;
    let mut reports = Vec::new();
    for case in reference.cases {
        let input = Frame::load(&root.join(&case.input_image))?;
        let expected_preprocessed = Frame::load(&root.join(&case.preprocessed_image))?;
        let expected_resized = Frame::load(&root.join(&case.resized_image))?;
        let processed = if case.binarize {
            otsu(&input)
        } else {
            input.clone()
        };
        let preprocessed_channels = different(&processed, &expected_preprocessed)?;
        let resized = resize_cubic(&expected_preprocessed, case.resized_width, 48);
        let resized_channels = different(&resized, &expected_resized)?;
        let expected_tensor = fs::read(root.join(&case.expected_tensor))?;
        let actual_tensor = prep(&input, case.binarize);
        ensure!(
            expected_tensor.len() == actual_tensor.len() * 4,
            "Tensor size differs"
        );
        let tensor_elements = expected_tensor
            .as_chunks::<4>()
            .0
            .iter()
            .zip(&actual_tensor)
            .filter(|(e, a)| **e != a.to_le_bytes())
            .count();
        reports.push(json!({
            "id":case.id, "preprocessed_different_channels":preprocessed_channels,
            "resized_different_channels":resized_channels, "tensor_different_elements":tensor_elements,
            "pass":preprocessed_channels==0 && resized_channels==0 && tensor_elements==0
        }));
    }
    let count = reports.len();
    let passed = reports.iter().filter(|r| r["pass"] == true).count();
    let report = json!({"schema":"coc-production-edge-verification/v1", "reference":root,
        "case_count":count,"passed_cases":passed,
        "preprocessed_exact":reports.iter().filter(|r|r["preprocessed_different_channels"]==0).count(),
        "resized_exact":reports.iter().filter(|r|r["resized_different_channels"]==0).count(),
        "tensors_exact":reports.iter().filter(|r|r["tensor_different_elements"]==0).count(),
        "pass":passed==count,"cases":reports});
    fs::write(out.join("result.json"), serde_json::to_vec_pretty(&report)?)?;
    println!(
        "{}",
        json!({"result":out.join("result.json"),"passed":passed,"total":count,
        "preprocessed_exact":report["preprocessed_exact"],"resized_exact":report["resized_exact"],"tensors_exact":report["tensors_exact"]})
    );
    ensure!(
        passed == count,
        "Exact preprocessing parity failed; expectations unchanged"
    );
    Ok(())
}
