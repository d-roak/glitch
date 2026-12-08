use std::{error::Error, fs, path::PathBuf};

use glitch_lab::{declaration, study::StudyDeclaration};
use glitch_store::ArtifactStore;

pub const USAGE: &str = "glitch-lab declare <study.toml> <registry.sqlite3> <artifact-dir>";

pub fn run(args: &[PathBuf]) -> Result<String, Box<dyn Error>> {
    let [path, registry, artifact_dir] = args else {
        return Err(USAGE.into());
    };
    let study = StudyDeclaration::from_toml(&fs::read_to_string(path)?)?;
    declaration::publish_now(registry, &ArtifactStore::new(artifact_dir), &study)?;
    Ok(format!(
        "{} = {}\nn_declared = {}\nsha256 = {}",
        study.trial_arithmetic(),
        study.declared_trial_count(),
        study.declared_trial_count(),
        study.sha256(),
    ))
}
