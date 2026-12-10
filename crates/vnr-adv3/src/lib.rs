//! VNRevival backend for Overflow's ADV3 engine (`OF_ADV3.EXE`), the one of
//! Snow Radish Vacation (2001).
//!
//! Data formats are read through the `overflow-adv3` crate from VNTools-rs,
//! whose `FORMATS.md` documents the engine this backend follows.

pub mod assets;
pub mod ini;
pub mod message;
pub mod text;
pub mod vm;
pub mod window;

use std::path::Path;
use std::sync::Arc;

use overflow_adv3::Pack;
use overflow_adv3::script::Script;

/// Reads every script of `PACK\SCRIPT.DAT`.
pub fn load_library(root: &Path) -> Result<vm::Library, String> {
    let path = root.join("PACK").join("SCRIPT.DAT");
    let mut pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut library = vm::Library::default();
    for entry in pack.entries().to_vec() {
        if !entry.name.to_ascii_lowercase().ends_with(".obj") {
            continue;
        }
        let bytes = pack
            .read(&entry)
            .map_err(|e| format!("{}: {e}", entry.name))?;
        let script = Script::parse(&bytes).map_err(|e| format!("{}: {e}", entry.name))?;
        library.add(&entry.name, script);
    }
    Ok(library)
}

/// [`load_library`] in an `Arc`, as the machine takes it.
pub fn library(root: &Path) -> Result<Arc<vm::Library>, String> {
    load_library(root).map(Arc::new)
}
