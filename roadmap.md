# LocalLens — Implementation Plan

A privacy-first local image server: content-addressable storage (SHA-256 deduplication), surgical EXIF stripping, SQLite metadata, and an optional variant pipeline.

---

## Technical Overview

| Aspect | Choice |
|---|---|
| Language | Rust (2021 edition) |
| Web framework | Axum on `tokio` |
| Database | SQLite via `sqlx`, PRAGMAs applied through `SqliteConnectOptions` |
| Storage model | Content-addressable, SHA-256 keyed, atomic hard-link writes |
| Privacy model | Surgical EXIF strip on ingestion — sensitive metadata never persists; canonical bytes are the CAS identity |
| Auth | Optional `API_KEY` bearer middleware (v1.0) |
| Architecture strategy | Single-binary MVP (v1.0) → variant/GC pipeline (v2.0) |

---

## Locked Architectural Decisions

These are settled. They are recorded here so future contributors understand *why* the code does what it does, not just *what* it does.

1. **EXIF strip on ingestion (option a).** The CAS identity is the hash of canonical (stripped) bytes. This keeps deduplication true byte-for-byte — two identical photos taken on different devices, with different metadata, produce the same hash. Sensitive metadata never reaches persistent storage.

2. **Surgical strip, never re-encode.** JPEG metadata is removed via `img-parts` (segment-level surgery on APP1/APP2/etc.); PNG metadata via chunk removal (`eXIf`, `tEXt`, `zTXt`, `iTXt`). Pixels are untouched. Re-encoding would introduce generation loss and destabilize hashes.

3. **Orientation tag preserved.** Stripping the whole EXIF block would rotate phone photos sideways everywhere. A minimal APP1 segment carrying only `Orientation` (and optionally width/height) is re-injected after strip.

4. **Hash canonical bytes, not raw bytes.** The CAS key is SHA-256 over what lands in `data/store/`. Any other choice silently breaks dedupe the first time a user re-uploads a photo with GPS tags added.

5. **Atomic hard-link claim.** Concurrent identical uploads race to `hard_link` the same path; `AlreadyExists` is treated as success. No locking, no double-write.

6. **Durability invariant.** A committed `blobs` row implies a durable file on disk. Enforced by two `fsync`s per new blob:
   - `fsync` the canonical temp **file** before `hard_link`.
   - `fsync` the **parent directory** after `hard_link`, before `COMMIT`.
   Both are load-bearing. Skipping the directory fsync is the subtler failure: the file bytes are durable but the directory entry isn't, so the blob can vanish after a crash while the row survives.

7. **No materialized `ref_count`, no stored `file_path`.** Reference counts are derived (`SELECT COUNT(*) FROM images WHERE hash = ?`); file paths are derived from the hash. Both eliminate entire classes of drift bugs.

8. **PRAGMAs live in `SqliteConnectOptions`, never in migrations.** `journal_mode`, `synchronous`, `busy_timeout`, `foreign_keys` are per-connection. A migration runs once on one connection; the rest of the pool would silently inherit SQLite defaults.

9. **`STRICT` + `WITHOUT ROWID` are safe.** `sqlx` bundles a modern SQLite (well past 3.37), so `STRICT` works regardless of the host's system library — including older macOS and enterprise Linux. `WITHOUT ROWID` on `blobs` is appropriate given the natural hash PK.

10. **API key auth is v1.0, not v2.0.** Docker instructions bind to `0.0.0.0`, which means an instance can be reachable from a LAN or a cloud VPS without the user intending it. A ~20-line optional `Authorization: Bearer $API_KEY` middleware is cheap insurance against accidental exposure.

---

## Phase 1: Version 1.0 — Core MVP

### Step 1.1: Environment & Project Setup

- [ ] `cargo new local-lens`
- [ ] Add dependencies to `Cargo.toml`:
  - `axum`, `tokio` (`full`), `tower`, `tower-http` (trace, limit)
  - `sqlx` (`runtime-tokio-rustls`, `sqlite`, `migrate`)
  - `serde`, `serde_json`
  - `sha2`
  - `uuid` (`v4`)
  - `chrono` (for `Utc::now().timestamp_millis()`)
  - `img-parts` (surgical strip — no decode/re-encode)
  - `kamadak-exif` (read + re-inject minimal Orientation tag)
  - `infer` (MIME from magic bytes)
  - `image` (dimensions only; not on strip path)
  - `tokio-util` (`io` feature, for `ReaderStream`)
  - `tracing`, `tracing-subscriber`
  - `anyhow` (boot errors), `thiserror` (`AppError`)
- [ ] Create project layout:
  ```text
  LocalLens/
  ├── Cargo.toml
  ├── docker-compose.yml
  ├── migrations/
  │   └── 20261116000000_init.sql
  ├── data/
  │   ├── db/                # SQLite file (WAL sidecars here)
  │   ├── store/             # CAS blobs: store/ab/cd/<hash>
  │   └── tmp/               # staging — MUST be same filesystem as store/
  └── src/
      ├── main.rs            # boot: pool → migrate → checks → sweep → serve
      ├── db.rs              # SqliteConnectOptions + pool
      ├── models.rs
      ├── storage.rs         # CAS paths, fsync, hard_link claim
      ├── ingest.rs          # strip → hash → sniff → dims (spawn_blocking)
      ├── auth.rs            # optional API_KEY bearer middleware
      ├── error.rs           # AppError → StatusCode
      └── routes/
          ├── mod.rs
          ├── upload.rs
          └── fetch.rs
  ```

### Step 1.2: Database Configuration & Migrations

- [x] PRAGMAs go in `SqliteConnectOptions` so every pooled connection inherits them:
  ```rust
  SqliteConnectOptions::new()
      .filename("data/db/local.db")
      .create_if_missing(true)
      .journal_mode(SqliteJournalMode::Wal)
      .synchronous(SqliteSynchronous::Normal)
      .busy_timeout(Duration::from_secs(5))
      .foreign_keys(true);
  ```
- [x] Migration file `migrations/20261116000000_init.sql`:
  ```sql
  CREATE TABLE blobs (
    hash        TEXT PRIMARY KEY
                CHECK(length(hash) = 64 AND hash NOT GLOB '*[^0-9a-f]*'),
    size_bytes  INTEGER NOT NULL CHECK(size_bytes >= 0),
    created_at  INTEGER NOT NULL
  ) WITHOUT ROWID, STRICT;

  CREATE TABLE images (
    id            TEXT PRIMARY KEY CHECK(length(id) = 36),
    hash          TEXT NOT NULL
                  CHECK(length(hash) = 64 AND hash NOT GLOB '*[^0-9a-f]*')
                  REFERENCES blobs(hash),
    original_name TEXT NOT NULL,
    mime_type     TEXT NOT NULL,
    width         INTEGER,
    height        INTEGER,
    created_at    INTEGER NOT NULL
  ) STRICT;

  CREATE INDEX idx_images_hash ON images(hash);
  ```
- [x] `ref_count` and `file_path` intentionally absent — derive on read.
- [x] Wire `sqlx::migrate!("./migrations").run(&pool).await?` in `main.rs` **after** pool construction, **before** `axum::serve`.
- [x] Reminder: `sqlx::migrate!` refuses to boot if a previously-applied migration was edited. During v0.1 schema iteration, delete `data/db/local.db` rather than editing applied migrations.

### Step 1.3: Storage Layer (CAS + Atomic Writes)

- [x] `storage.rs`:
  - `store_path(store_dir, hash) -> PathBuf` → `store/{hash[0..2]}/{hash[2..4]}/{hash}`
  - `claim_blob(tmp_path, final_path) -> Result<ClaimOutcome>` — `hard_link`; `AlreadyExists` → success (dedupe hit); `EXDEV` should be impossible after the boot check; anything else → error.
  - `fsync_file(path)` and `fsync_dir(path)` helpers (explicit `sync_all()`, directory opened as a `File`).

### Step 1.4: Ingestion Pipeline

- [x] `routes/upload.rs` — `POST /upload` with `DefaultBodyLimit::max(25 * 1024 * 1024)`.
  - [x] Read the file field into memory (no raw temp file — bytes move directly into `spawn_blocking`).
  - [x] **Sanitize filename** at the trust boundary (strip quotes, CR/LF, path separators; truncate to 255).
  - [x] `tokio::task::spawn_blocking`:
    - [x] `infer` on raw bytes → reject non-image early.
    - [x] Dimension bounds check (e.g. reject > 8192×8192) **before** decode.
    - [x] Surgical strip: JPEG via `img-parts`, PNG via chunk removal. **No re-encode.**
    - [x] Preserve Orientation: re-inject minimal APP1 containing `Orientation` if the original had it.
    - [x] Extract width/height.
    - [x] SHA-256 over **canonical** bytes → `hash_hex`.
  - [x] Write canonical bytes to `data/tmp/canonical_{uuid}`.
  - [x] `fsync_file(canonical_tmp)` ← before hard-link.
  - [x] `claim_blob` → `hard_link` into `data/store/ab/cd/{hash}`; on `AlreadyExists` treat as success.
  - [x] `fsync_dir(store_subdir)` ← after hard-link, before transaction.
  - [x] Remove temp file.
  - [x] `BEGIN`; `INSERT OR IGNORE INTO blobs`; capture `rows_affected()`; `INSERT INTO images`; `COMMIT`.
  - [x] Status: `rows_affected == 1` → **201 Created**; `== 0` → **200 OK** (dedupe hit).
  - [x] Response body includes `"deduplicated": bool` and `"hash"`.
  - [x] Response includes `ETag: "<hash>"`.
  - [x] Every 500 path logs `tracing::error!` with the underlying error (`EDQUOT`, `EROFS`, etc. must be diagnosable).

### Step 1.5: Fetch Handler

- [x] `routes/fetch.rs` — `GET /images/{id}`:
  - [x] `SELECT i.*, b.size_bytes FROM images i JOIN blobs b ON b.hash = i.hash WHERE i.id = ?`
  - [x] `If-None-Match` check → `304 Not Modified` when matched.
  - [x] Headers:
    - `ETag: "<hash>"`
    - `Cache-Control: public, max-age=31536000, immutable`
    - `Content-Type: <stored mime_type>` (sniffed at ingest, not client-provided)
    - `Content-Disposition: inline; filename*=UTF-8''<pct-encoded>`
  - [x] Stream via `tokio_util::io::ReaderStream` — never load file into memory.

### Step 1.6: Boot Sequence (`main.rs`)

In order, all before `axum::serve`:
- [x] Build pool with `SqliteConnectOptions`.
- [x] `sqlx::migrate!("./migrations").run(&pool).await?`
- [x] **Same-filesystem check**: `data/tmp` and `data/store` must share `MetadataExt::dev()` on Unix. Fail loudly.
- [x] **Hard-link probe**: create + link + unlink a probe file in `data/tmp`; warn if `EPERM`/`ENOTSUP` (catches Windows-without-NTFS, restrictive network mounts).
- [x] **Orphan sweep**: `readdir(data/tmp)`, delete entries matching `canonical_*`/`raw_*` older than 1 hour.
- [x] Register `tracing-subscriber`.
- [x] Serve.

### Step 1.7: Server Wiring & Auth

- [x] Routes: `POST /upload`, `GET /images/{id}`, `GET /healthz`, `GET /readyz`.
- [x] `/healthz` — process alive.
- [x] `/readyz` — DB reachable, store writable.
- [x] **API key middleware (`auth.rs`):**
  - [x] Reads `API_KEY` from environment at boot. Unset → middleware is a no-op (auth disabled, log a `warn!` once so the user knows).
  - [x] Set → requires `Authorization: Bearer <key>` on every route except `/healthz` and `/readyz`.
  - [x] Comparison uses constant-time equality (`subtle` crate, or hand-rolled `timing_safe_eq`).
  - [x] Applied as an `axum::middleware::from_fn` layer wrapping the protected router.
- [x] `AppError` (`thiserror`) with `IntoResponse` mapping to `StatusCode`.
- [x] Bind address from env (`BIND_ADDR`, default `0.0.0.0:8080`).

---

## Phase 2: Version 2.0 — Variants, GC, Production

### Step 2.1: Variant Pipeline

- [ ] `variants` table (new migration):
  ```sql
  CREATE TABLE variants (
    image_id  TEXT NOT NULL REFERENCES images(id) ON DELETE CASCADE,
    kind      TEXT NOT NULL,             -- 'thumb_256', 'webp'
    hash      TEXT NOT NULL REFERENCES blobs(hash),
    PRIMARY KEY (image_id, kind)
  ) WITHOUT ROWID, STRICT;
  ```
- [ ] Worker via `tokio::sync::mpsc` (in-process; revisit a `jobs` table only if crash-resumability becomes a real requirement).
- [ ] Jobs: thumbnail generation, WebP conversion. Each produces a **new canonical blob → new hash → normal `claim_blob` path.** Never mutate existing blobs.
- [ ] `worker.rs` remains a stub in v1.0; wired in v2.0.

### Step 2.2: Deletion & Garbage Collection

- [ ] `DELETE /images/:id` — `DELETE FROM images WHERE id = ?`. The `NO ACTION` FK means deletion is allowed; child `variants` rows cascade.
- [ ] Background GC job:
  ```sql
  SELECT hash FROM blobs
  WHERE hash NOT IN (SELECT DISTINCT hash FROM images)
    AND created_at < ?   -- now_ms - 3_600_000 (1-hour grace)
  ```
- [ ] Grace window protects the race where a blob was inserted but a referencing image row is mid-transaction — a concurrent GC snapshot would otherwise see it as orphaned.
- [ ] For each candidate: delete file first, then row (matches write-path crash ordering — never a file-less committed row).
- [ ] Run on a periodic timer inside the worker loop.

### Step 2.3: Production Hardening

- [ ] `Dockerfile` (distroless or `debian-slim`), `docker-compose.yml` mounting `./data`.
- [ ] Compose must place `tmp` and `store` on the **same volume** — the boot check enforces this at runtime.
- [ ] `API_KEY` documented in `.env.example` and compose file with a comment explaining the exposure risk on `0.0.0.0`.
- [ ] Graceful shutdown draining the worker queue and closing SQLite.
- [ ] `tracing` spans on the request path.

---

## Verification & Testing Checklist

**Deduplication**
- [ ] Upload the same file twice → 2 `images`, 1 `blobs`, 1 file on disk. First returns `201`, second returns `200` with `"deduplicated": true`.

**Strip correctness (fixture test)**
- [ ] JPEG with `Orientation: 6` + GPS tag → after ingest: GPS gone, Orientation preserved (or pixels rotated), hash stable across two ingestions of the identical source.
- [ ] Byte-stability: strip twice → identical canonical bytes → identical hash. Confirms no re-encode.

**Concurrency**
- [ ] `xargs -P 8` two identical uploads simultaneously → exactly one file, one `blobs` row, eight `images` rows, all `201` or `200` (never `500`).

**Crash durability**
- [ ] Kill `-9` between `fsync_dir` and `COMMIT`; restart; confirm no `blobs` row without a file.
- [ ] Kill `-9` between `fsync_file` and `hard_link`; confirm orphan in `tmp/` is cleaned by the boot sweep.

**Fetch contract**
- [ ] `curl -I` shows ETag + immutable cache-control + sanitized `Content-Disposition`.
- [ ] Second request with `If-None-Match` → `304` with no body.

**Filename injection**
- [ ] Upload with `filename="foo\"\r\nSet-Cookie: x=y.jpg"` → sanitized in DB and in `Content-Disposition`.

**Auth**
- [ ] `API_KEY` unset → all routes open (warning logged once at boot).
- [ ] `API_KEY` set → `/upload` and `/images/:id` return `401` without bearer; `/healthz` and `/readyz` remain open.
- [ ] Timing-safe comparison verified (no early-exit on first mismatched byte).

**Deletion (v2.0)**
- [ ] Upload duplicates, delete one → file remains. Delete the last → file removed only after the 1-hour grace window elapses.

**Boot misconfig**
- [ ] Run with `data/tmp` and `data/store` on different mounts → server refuses to start with a clear message.

---

## Open Items

None blocking v1.0. Candidates for v2.0+:

- Crash-resumable job queue (a `jobs` table) if variant generation becomes expensive enough to warrant it.
- Range requests (`Range: bytes=`) on the fetch handler — deferred; blobs are small and clients rarely need it for images.
- Content negotiation for variants (`Accept: image/webp` → serve the variant blob) — falls out naturally once `variants` exists.