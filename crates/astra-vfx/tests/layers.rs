//! The crates only know the ones below them, so that the core works without the window, and
//! solvers stay apart from each other. `docs/architecture.md` has the picture.
use std::path::Path;

/// Each crate, with everything of ours that it may use. Crates are made in the step that
/// fills them, so some are not there yet; the borders are.
const LAYERS: [(&str, &[&str]); 8] = [
    ("vfx-model", &[]),
    ("vfx-plan", &["vfx-model"]),
    ("vfx-gpu", &[]),
    ("vfx-spark", &["vfx-model", "vfx-plan", "vfx-gpu"]),
    ("vfx-flow", &["vfx-model", "vfx-plan", "vfx-gpu"]),
    ("vfx-draw", &["vfx-model", "vfx-plan", "vfx-gpu"]),
    (
        "vfx-export",
        &["vfx-model", "vfx-plan", "vfx-gpu", "vfx-draw"],
    ),
    (
        "astra-vfx",
        &[
            "vfx-model",
            "vfx-plan",
            "vfx-gpu",
            "vfx-spark",
            "vfx-flow",
            "vfx-draw",
            "vfx-export",
        ],
    ),
];
/// The crates that compute or draw on the graphics card.
const GPU: [&str; 5] = ["vfx-gpu", "vfx-spark", "vfx-flow", "vfx-draw", "vfx-export"];

#[test]
fn crates_only_use_the_ones_below() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut seen = 0;
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        let Ok(manifest) = std::fs::read_to_string(entry.path().join("Cargo.toml")) else {
            continue;
        };
        let name = entry.file_name().into_string().unwrap();
        let (_, may) = LAYERS
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} is missing from the table"));
        for line in manifest.lines() {
            let used = line.split(['=', '.', ' ']).next().unwrap_or_default();
            let fine = match used {
                "astra" => name == "astra-vfx",
                "wgpu" => GPU.contains(&name.as_str()),
                _ => !used.starts_with("vfx-") || may.contains(&used),
            };
            assert!(fine, "{name} must not use {used}");
        }
        seen += 1;
    }
    assert!(seen >= 2, "found only {seen} crates");
}
