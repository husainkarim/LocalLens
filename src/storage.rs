use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tracing::{info, warn};

use crate::error::{Error, Result};

/// Root directory of the content-addressable store.
pub const STORE_DIR: &str = "data/store";

/// Staging directory; must live on the same filesystem as [`STORE_DIR`].
pub const TMP_DIR: &str = "data/tmp";

/// Staging files older than this are considered abandoned.
pub const ORPHAN_MAX_AGE: Duration = Duration::from_secs(60 * 60);

/// Creates the storage directories and runs the boot-time sanity checks.
///
/// Ordering: layout → same-filesystem check → hard-link probe → orphan sweep.
pub fn prepare_storage() -> Result<()> {
    fs::create_dir_all(STORE_DIR)?;
    fs::create_dir_all(TMP_DIR)?;

    check_same_filesystem()?;
    probe_hard_link()?;

    let swept = sweep_orphans(ORPHAN_MAX_AGE)?;
    if swept > 0 {
        info!("swept {swept} abandoned staging file(s)");
    }

    Ok(())
}

#[cfg(unix)]
fn check_same_filesystem() -> Result<()> {
    use std::os::unix::fs::MetadataExt;

    let store_dev = fs::metadata(STORE_DIR)?.dev();
    let tmp_dev = fs::metadata(TMP_DIR)?.dev();

    if store_dev != tmp_dev {
        return Err(Error::Boot(format!(
            "{TMP_DIR} and {STORE_DIR} must be on the same filesystem \
             (tmp dev {tmp_dev} != store dev {store_dev}); hard-link claims would fail"
        )));
    }

    Ok(())
}

#[cfg(not(unix))]
fn check_same_filesystem() -> Result<()> {
    Ok(())
}

/// Verifies hard links can be created in the staging directory.
///
/// Missing support is only a warning: uploads still work, but identical
/// blobs may not deduplicate.
fn probe_hard_link() -> Result<()> {
    let probe = Path::new(TMP_DIR).join("probe");
    let link = Path::new(TMP_DIR).join("probe_link");

    let result = (|| -> Result<()> {
        fs::write(&probe, b"probe")?;
        fs::hard_link(&probe, &link)?;
        Ok(())
    })();

    let _ = fs::remove_file(&probe);
    let _ = fs::remove_file(&link);

    match result {
        Ok(()) => Ok(()),
        Err(Error::Io(err))
            if matches!(
                err.kind(),
                ErrorKind::PermissionDenied | ErrorKind::Unsupported
            ) =>
        {
            warn!("hard links unsupported in {TMP_DIR}: {err}; deduplication may fail");
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn sweep_orphans(max_age: Duration) -> Result<usize> {
    sweep_orphans_in(Path::new(TMP_DIR), max_age)
}

fn sweep_orphans_in(dir: &Path, max_age: Duration) -> Result<usize> {
    let now = SystemTime::now();
    let mut removed = 0;

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };

        if !(name.starts_with("canonical_") || name.starts_with("raw_")) {
            continue;
        }

        let modified = entry.metadata()?.modified()?;
        if now.duration_since(modified).unwrap_or_default() <= max_age {
            continue;
        }

        match fs::remove_file(entry.path()) {
            Ok(()) => removed += 1,
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => warn!("failed to remove abandoned staging file {name}: {err}"),
        }
    }

    Ok(removed)
}

/// Verifies a staging file can be written and removed (readiness probe).
pub fn probe_writable() -> Result<()> {
    let probe = Path::new(TMP_DIR).join(format!("probe_{}", uuid::Uuid::new_v4()));
    fs::write(&probe, b"")?;
    fs::remove_file(&probe)?;
    Ok(())
}

/// Derives the on-disk path of a blob: `store/{ab}/{cd}/{hash}`.
pub fn store_path(store_dir: &Path, hash: &str) -> PathBuf {
    store_dir.join(&hash[0..2]).join(&hash[2..4]).join(hash)
}

/// Outcome of attempting to claim a blob into the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// The blob was linked into the store for the first time.
    Created,
    /// The blob already existed; this was a deduplication hit.
    AlreadyExists,
}

/// Writes canonical bytes to a staging file, durably claims them into the
/// store, and removes the staging file.
///
/// Ordering matters: the temp file is fsynced before linking, and the store
/// directory is fsynced before returning, so a committed row always has
/// durable bytes behind it.
pub fn write_and_claim(hash: &str, canonical: &[u8]) -> Result<ClaimOutcome> {
    fs::create_dir_all(TMP_DIR)?;

    let tmp_path = Path::new(TMP_DIR).join(format!("canonical_{}", uuid::Uuid::new_v4()));
    fs::write(&tmp_path, canonical)?;

    // The file must be durable before the directory entry is linked, so a
    // crash can never leave a committed blob row pointing at missing bytes.
    match fsync_file(&tmp_path) {
        Ok(()) => {}
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    }

    let final_path = store_path(Path::new(STORE_DIR), hash);
    let outcome = claim_blob(&tmp_path, &final_path);
    let _ = fs::remove_file(&tmp_path);

    let outcome = outcome?;
    if let Some(parent) = final_path.parent() {
        fsync_dir(parent)?;
    }

    Ok(outcome)
}

/// Atomically claims `tmp_path` as the blob at `final_path` via `hard_link`.
///
/// Concurrent identical uploads race to link the same path; `AlreadyExists`
/// is treated as success so exactly one file is ever written.
pub fn claim_blob(tmp_path: &Path, final_path: &Path) -> Result<ClaimOutcome> {
    if let Some(parent) = final_path.parent() {
        fs::create_dir_all(parent)?;
    }

    match fs::hard_link(tmp_path, final_path) {
        Ok(()) => Ok(ClaimOutcome::Created),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(ClaimOutcome::AlreadyExists),
        Err(e) => Err(e.into()),
    }
}

/// Flushes a file's contents and metadata to durable storage.
pub fn fsync_file(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

/// Flushes a directory entry to durable storage.
///
/// Required after `hard_link` so the new directory entry survives a crash.
pub fn fsync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("locallens-storage-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn store_path_is_sharded_by_hash_prefix() {
        let hash = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let path = store_path(Path::new("store"), hash);
        assert_eq!(path, Path::new("store").join("ab").join("cd").join(hash));
    }

    #[test]
    fn claim_blob_reports_created_then_deduplicated() {
        let dir = temp_dir();
        let tmp = dir.join("canonical");
        let final_path = store_path(&dir.join("store"), &"a".repeat(64));
        fs::write(&tmp, b"pixels").unwrap();

        assert_eq!(
            claim_blob(&tmp, &final_path).unwrap(),
            ClaimOutcome::Created
        );
        assert_eq!(
            claim_blob(&tmp, &final_path).unwrap(),
            ClaimOutcome::AlreadyExists
        );
        assert_eq!(fs::read(&final_path).unwrap(), b"pixels");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sweep_removes_old_staging_files_only() {
        let dir = temp_dir();
        let canonical = dir.join("canonical_old");
        let raw = dir.join("raw_old");
        let keep = dir.join("keep.txt");
        fs::write(&canonical, b"x").unwrap();
        fs::write(&raw, b"x").unwrap();
        fs::write(&keep, b"x").unwrap();

        std::thread::sleep(Duration::from_millis(2));
        let removed = sweep_orphans_in(&dir, Duration::ZERO).unwrap();

        assert_eq!(removed, 2);
        assert!(!canonical.exists());
        assert!(!raw.exists());
        assert!(keep.exists());

        fs::remove_dir_all(&dir).unwrap();
    }
}
