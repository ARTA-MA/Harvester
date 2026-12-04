use std::path::PathBuf;

/// The release keeps its assets, runtime libraries and settings beside the executable.
/// Cargo's separate build directory has no such layout.
pub fn package_root() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    (directory.join("RELEASE_MANIFEST.json").is_file() || directory.join("assets").is_dir())
        .then(|| directory.to_owned())
}

pub fn asset_candidates(relative: &str) -> Vec<PathBuf> {
    // Developers can supply private screenshots when running fixture diagnostics.
    if let Some(file) = relative.strip_prefix("tests/fixtures/")
        && let Some(root) = std::env::var_os("HARVESTER_TEST_FIXTURES")
    {
        return vec![PathBuf::from(root).join(file)];
    }
    if let Some(root) = package_root() {
        return vec![root.join(relative)];
    }
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe()
        && let Some(parent) = executable.parent()
    {
        candidates.push(parent.join(relative));
        candidates.push(parent.join("..").join(relative));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(relative));
    }
    #[cfg(debug_assertions)]
    candidates.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative));
    candidates
}
