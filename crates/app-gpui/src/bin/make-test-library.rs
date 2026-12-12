//! Make a large calibre library from a small one, so the GPUI trial and the
//! Tauri app can be compared on the same folder.
//!
//! ```sh
//! cargo run --release --bin make-test-library -- "<source library>" "<new folder>" [copies, default 500]
//! ```
//!
//! Every book is copied `copies` times, each copy with its own id, folder and
//! uuid, into a fresh calibre `metadata.db`. The folders hold links, not
//! files: `cover.jpg` links to a copy of the source's covers made once in
//! `.source-covers/` (so drawing them doesn't wait on a network share), and
//! each format links to the source's own file. Every book still has a cover
//! path of its own, so neither app can reuse one decoded cover for 500 books.
//! Both apps open calibre libraries read-only, so nothing here gets written to.
//!
//! The copies of a book keep its title, so sorted by title they sit together.
//! Each copy takes the cover of a different book (rotating through the
//! source's covers), so a screenful of them shows many covers, not one book
//! 500 times. A copy's cover rarely matches its title; that's expected.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use calibre_compat::write::{WriteOptions, write_library};
use magnitide_catalog::{Book, Catalog};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (source, out, copies) = match args.as_slice() {
        [s, o] => (PathBuf::from(s), PathBuf::from(o), 500),
        [s, o, n] => (PathBuf::from(s), PathBuf::from(o), n.parse().context("copies must be a number")?),
        _ => bail!("usage: make-test-library <source library> <new folder> [copies, default 500]"),
    };
    if copies == 0 {
        bail!("copies must be at least 1");
    }
    if out.exists() && fs::read_dir(&out)?.next().is_some() {
        bail!("{} isn't empty; give a new folder", out.display());
    }

    let t = Instant::now();
    let (source_root, catalog) = load(&source)?;
    // Links need absolute targets: resolve the roots once, not every file.
    let source_root = fs::canonicalize(&source_root)?;
    eprintln!("read {} books from {} in {:?}", catalog.books.len(), source_root.display(), t.elapsed());

    let t = Instant::now();
    fs::create_dir_all(out.join(".source-covers"))?;
    let out = fs::canonicalize(&out)?;
    let covers = out.join(".source-covers");
    for b in &catalog.books {
        if let Some(src) = b.cover_path(&source_root).filter(|p| p.is_file()) {
            fs::copy(&src, covers.join(format!("{}.jpg", b.id)))
                .with_context(|| format!("copying {}", src.display()))?;
        }
    }
    eprintln!("copied covers in {:?}", t.elapsed());

    let t = Instant::now();
    let step = catalog.books.iter().map(|b| b.id).max().unwrap_or(0) + 1;
    // The source books whose covers were copied, to rotate through.
    let with_covers: Vec<i64> =
        catalog.books.iter().map(|b| b.id).filter(|id| covers.join(format!("{id}.jpg")).is_file()).collect();
    let mut books = Vec::with_capacity(catalog.books.len() * copies);
    for n in 0..copies {
        for (i, b) in catalog.books.iter().enumerate() {
            let id = b.id + n as i64 * step;
            // Books without a cover stay without one, so the share of them is the source's.
            let cover = (b.has_cover && !with_covers.is_empty()).then(|| with_covers[(i + n) % with_covers.len()]);
            let copy = Book { id, path: copy_path(&b.path, id), uuid: None, has_cover: cover.is_some(), ..b.clone() };
            link_files(b, &copy, cover, &source_root, &covers, &out)?;
            books.push(copy);
        }
    }
    eprintln!("made {} book folders in {:?}", books.len(), t.elapsed());

    let t = Instant::now();
    // No library uuid, so the apps cache this library's thumbnails apart from the source's.
    let big = Catalog::new(None, catalog.custom_columns.clone(), books, Vec::new());
    write_library(&out, &big, &WriteOptions::default())?;
    eprintln!("wrote {} in {:?}", out.join("metadata.db").display(), t.elapsed());
    println!("{}", out.display());
    Ok(())
}

/// The source library's catalog: a Magnitide library through core (which
/// holds its lock only while reading), otherwise a calibre library, read-only.
fn load(path: &Path) -> Result<(PathBuf, Catalog)> {
    if magnitide_core::Library::exists_at(path) {
        let lib = magnitide_core::Library::open(path)?;
        Ok((lib.root().to_path_buf(), lib.load_catalog()?))
    } else {
        let lib = calibre_compat::Library::open(path)?;
        Ok((lib.root().to_path_buf(), lib.load()?))
    }
}

/// "Ursula K. Le Guin/The Dispossessed (42)" → "Ursula K. Le Guin/The Dispossessed (5242)".
fn copy_path(path: &str, id: i64) -> String {
    let (author, title) = path.rsplit_once('/').unwrap_or(("Unknown", path));
    let title = match title.rsplit_once(" (") {
        Some((t, rest)) if rest.trim_end_matches(')').chars().all(|c| c.is_ascii_digit()) => t,
        _ => title,
    };
    format!("{author}/{title} ({id})")
}

/// Link `copy`'s folder to its files: the cover of source book `cover`, and `source`'s formats.
fn link_files(
    source: &Book,
    copy: &Book,
    cover: Option<i64>,
    source_root: &Path,
    covers: &Path,
    out: &Path,
) -> Result<()> {
    let dir = copy.dir(out);
    fs::create_dir_all(&dir)?;
    if let Some(cover) = cover {
        symlink(&covers.join(format!("{cover}.jpg")), &dir.join("cover.jpg"))?;
    }
    for f in &source.formats {
        symlink(&source.format_path(source_root, f), &copy.format_path(out, f))?;
    }
    Ok(())
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> Result<()> {
    std::os::unix::fs::symlink(target, link).with_context(|| format!("linking {}", link.display()))
}

#[cfg(not(unix))]
fn symlink(_: &Path, _: &Path) -> Result<()> {
    bail!("make-test-library links files, which needs macOS or Linux")
}
