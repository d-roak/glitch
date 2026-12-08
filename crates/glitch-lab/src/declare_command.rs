use std::{error::Error, fs, path::PathBuf, time::SystemTime};

use glitch_canon::FixedClock;
use glitch_lab::{declaration, study::StudyDeclaration};
use glitch_store::ArtifactStore;

pub const USAGE: &str = "glitch-lab declare <study.toml> <registry.sqlite3> <artifact-dir>";

pub fn run(args: &[PathBuf]) -> Result<String, Box<dyn Error>> {
    let [path, registry, artifact_dir] = args else {
        return Err(USAGE.into());
    };
    let study = StudyDeclaration::from_toml(&fs::read_to_string(path)?)?;
    let clock = FixedClock {
        wall_ms: u64::try_from(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_millis(),
        )?,
        monotonic_ms: 0,
    };
    declaration::publish(registry, &ArtifactStore::new(artifact_dir), &study, &clock)?;
    Ok(format!(
        "{} = {}\nn_declared = {}\nsha256 = {}",
        study.trial_arithmetic(),
        study.declared_trial_count(),
        study.declared_trial_count(),
        study.sha256(),
    ))
}
