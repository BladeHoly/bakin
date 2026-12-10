//! «Copia de seguridad» in the native app (PLAN-1.0 α7 P3): `bakin_core::backup` with this
//! binary's version and data folder. Only where this binary writes the user's data (a test
//! copy, or the native app as the one in use: the real library, β B3).

use std::path::{Path, PathBuf};

use bakin_core::backup;
use bakin_ui::main_window::settings_backup::BackupOps;
use serde_json::Value;

pub struct AppBackups {
    pub data_dir: PathBuf,
}

impl BackupOps for AppBackups {
    fn export(&self, dest: &Path) -> Result<Value, String> {
        backup::export(&self.data_dir, dest, crate::update::VERSION).map(|e| e.to_json()).map_err(|e| e.0)
    }

    fn inspect(&self, zip: &Path) -> Result<Value, String> {
        backup::inspect(zip, &self.data_dir, crate::update::VERSION).map_err(|e| e.0)
    }

    fn import(&self, zip: &Path) -> Result<Value, String> {
        backup::import(zip, &self.data_dir, crate::update::VERSION).map_err(|e| e.0)
    }

    fn last(&self) -> Option<Value> {
        backup::last_import(&self.data_dir)
    }

    fn undo_check(&self) -> Result<Vec<String>, String> {
        backup::undo_check(&self.data_dir).map_err(|e| e.0)
    }

    fn undo(&self) -> Result<Value, String> {
        backup::undo(&self.data_dir).map_err(|e| e.0)
    }
}
