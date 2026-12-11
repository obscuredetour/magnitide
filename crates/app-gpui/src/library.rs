//! Opening a library, the way the Tauri app's `open_library` does: a
//! Magnitide library through core (which takes its single-writer lock), or a
//! calibre library read-only.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use magnitide_catalog::Catalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Magnitide,
    Calibre,
}

pub struct Loaded {
    pub root: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub catalog: Arc<Catalog>,
    /// Opening the library and loading its catalog.
    pub took: Duration,
    /// Holds a Magnitide library's lock for as long as the trial has it open,
    /// so the Tauri app can't open it at the same time.
    _native: Option<magnitide_core::Library>,
}

/// Open the library at `path`. `repeat` above 1 copies its books that many
/// times in memory (new ids, same files), to try the views at 50k books with
/// a smaller library.
pub fn load(path: &Path, repeat: usize) -> Result<Loaded> {
    let mut loaded = open(path)?;
    if repeat > 1 {
        let c = &loaded.catalog;
        let step = c.books.iter().map(|b| b.id).max().unwrap_or(0) + 1;
        let books = (0..repeat as i64)
            .flat_map(|n| c.books.iter().map(move |b| magnitide_catalog::Book { id: b.id + n * step, ..b.clone() }))
            .collect();
        let catalog = Catalog::new(c.library_uuid.clone(), c.custom_columns.clone(), books, c.warnings.clone());
        loaded.catalog = Arc::new(catalog);
    }
    Ok(loaded)
}

fn open(path: &Path) -> Result<Loaded> {
    let t = Instant::now();
    if magnitide_core::Library::exists_at(path) {
        let lib = magnitide_core::Library::open(path)?;
        let (name, catalog) = (lib.info()?.name, lib.load_catalog()?);
        Ok(Loaded {
            root: lib.root().to_path_buf(),
            name,
            kind: Kind::Magnitide,
            catalog: Arc::new(catalog),
            took: t.elapsed(),
            _native: Some(lib),
        })
    } else {
        let lib = calibre_compat::Library::open(path)?;
        let root = lib.root().to_path_buf();
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let catalog = lib.load()?;
        Ok(Loaded { root, name, kind: Kind::Calibre, catalog: Arc::new(catalog), took: t.elapsed(), _native: None })
    }
}
