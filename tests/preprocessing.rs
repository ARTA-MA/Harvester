use anyhow::Result;
use harvester::imaging::{Frame, prep};
use std::{fs, path::Path};

#[test]
fn exact_original_preprocessing_tensors() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/preprocessing");
    for dims in ["1x48", "3x100", "8x48", "9x7", "13x5", "100x10", "340x60"] {
        for mode in ["raw", "otsu"] {
            let name = format!("prep_{dims}_{mode}");
            let frame = Frame::load(&root.join(format!("{name}.png")))?;
            let expected = fs::read(root.join(format!("{name}.expected.f32")))?;
            let actual = prep(&frame, mode == "otsu");
            assert_eq!(expected.len(), actual.len() * 4, "{name}");
            let mut mismatches = 0;
            for (bytes, value) in expected.as_chunks::<4>().0.iter().zip(actual) {
                mismatches += usize::from(*bytes != value.to_le_bytes());
            }
            assert_eq!(mismatches, 0, "{name}: exact f32 tensor parity");
        }
    }
    Ok(())
}
