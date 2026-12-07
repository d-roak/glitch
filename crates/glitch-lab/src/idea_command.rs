use std::{error::Error, fs, path::PathBuf, time::SystemTime};

use glitch_canon::Strict;
use glitch_lab::{evidence::Idea, gate, study::StudyDeclaration, viewer::Viewer};
use glitch_store::Registry;

pub const USAGE: &str = "glitch-lab ideas write <idea.json> <declaration.toml> <registry.sqlite3>
       glitch-lab ideas funnel <registry.sqlite3>";

pub fn run(args: &[PathBuf]) -> Result<String, Box<dyn Error>> {
    match args {
        [operation, idea, declaration, registry] if operation.as_os_str() == "write" => {
            let study = StudyDeclaration::from_toml(&fs::read_to_string(declaration)?)?;
            let idea: Idea = Strict::decode(&fs::read(idea)?)?;
            gate::holdout_window(&study)?;
            let now = i64::try_from(
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)?
                    .as_millis(),
            )?;
            idea.write(&study, &mut Registry::open_rw(registry)?, now)?;
            Ok(study.sha256().to_owned())
        }
        [operation, registry] if operation.as_os_str() == "funnel" => {
            Ok(Viewer::open(registry, None, None)?.funnel_html().to_owned())
        }
        _ => Err(USAGE.into()),
    }
}
