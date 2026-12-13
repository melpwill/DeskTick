use std::path::{Path, PathBuf};

use desktick_core::config::CONFIG_NAME;

#[derive(Debug, Clone)]
pub(crate) struct Paths {
    pub(crate) exe: Option<PathBuf>,
    pub(crate) config: PathBuf,
}

impl Paths {
    pub(crate) fn resolve() -> Self {
        if cfg!(debug_assertions) {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
            return Self {
                exe: None,
                config: root.join(CONFIG_NAME),
            };
        }
        let exe = std::env::current_exe().ok();
        let dir = exe
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        Self {
            config: dir.join(CONFIG_NAME),
            exe,
        }
    }
}
