# Implementation Plan: Local Image Server (Rust + Axum + SQLite)

A step-by-step roadmap for building a high-performance, open-source local image server featuring content-addressable storage (SHA-256 deduplication), SQLite metadata management, and asynchronous processing.

---

## Technical Overview

* **Language:** Rust (2021 Edition)
* **Web Framework:** Axum (`tokio` async runtime)
* **Database:** SQLite (`sqlx` or `rusqlite` with WAL mode)
* **Storage Model:** Content-Addressable Storage (CAS) via SHA-256 binary hashing
* **Architecture Strategy:** Incremental development starting from a clean single-binary MVP (v1.0) scaling up to an asynchronous processing pipeline (v2.0).

---

## Phase 1: Version 1.0 — Core MVP (Simple & Functional)

The focus of v1.0 is establishing the baseline REST API, database schema, and deduplication logic without extra background channels or heavy image transformations.

### Step 1.1: Environment & Project Setup
- [ ] Initialize Rust binary project using Cargo (`cargo new local-image-server`).
- [ ] Add primary dependencies to `Cargo.toml`:
  - `axum` (Web framework)
  - `tokio` (Async runtime with `full` features)
  - `serde` & `serde_json` (Data serialization)
  - `sqlx` (SQLite connection pool with `sqlite`, `runtime-tokio-native-tls`, `uuid`, and `chrono`)
  - `sha2` (Cryptographic hashing)
  - `uuid` (Unique image ID generation)
- [ ] Create the project folder structure:
  ```text
  LocalLen/
  ├── Cargo.toml
  ├── data/
  │   ├── db/          # Persistent SQLite database location
  │   └── store/       # Content-addressable binary blobs
  └── src/
      ├── main.rs
      ├── db.rs
      ├── models.rs
      ├── storage.rs
      └── routes/
          ├── mod.rs
          ├── upload.rs
          └── fetch.rs
  ```

### Step 1.2: Database Initialization & Schema
- [ ] Create SQLite initialization script with **Write-Ahead Logging (WAL)** enabled (`PRAGMA journal_mode=WAL;`).
- [ ] Define database tables in `src/db.rs`:
  ```sql
  -- Unique physical storage files
  CREATE TABLE IF NOT EXISTS blobs (
      hash TEXT PRIMARY KEY,
      file_path TEXT NOT NULL,
      size_bytes INTEGER NOT NULL,
      ref_count INTEGER DEFAULT 1,
      created_at DATETIME DEFAULT CURRENT_TIMESTAMP
  );

  -- Uploaded image records referenced by apps
  CREATE TABLE IF NOT EXISTS images (
      id TEXT PRIMARY KEY,
      original_name TEXT NOT NULL,
      mime_type TEXT NOT NULL,
      blob_hash TEXT NOT NULL,
      created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
      FOREIGN KEY (blob_hash) REFERENCES blobs(hash)
  );
  ```

### Step 1.3: Content-Addressable Hashing & Storage Layer
- [ ] Implement `src/storage.rs`:
  - Compute SHA-256 hash of incoming file bytes in memory or via streaming.
  - Structure target paths on disk using hash prefixes to prevent directory slowdowns (e.g., `./data/store/a1/b2/a1b2c3d4...`).
  - Write file to disk only if the target blob hash path does not already exist.

### Step 1.4: REST API Handlers (v1.0 Sync Flow)
- [ ] Implement `POST /upload` (`multipart/form-data`):
  1. Receive uploaded stream and compute SHA-256 hash.
  2. Check SQLite for existing `blobs.hash`.
  3. **If exists:** Increment `ref_count` by 1.
  4. **If new:** Save raw bytes to `./data/store/...` and insert row into `blobs`.
  5. Create a new `images` record mapped to `blob_hash` with a unique UUID.
  6. Return `201 Created` with JSON response containing the image `id`.
- [ ] Implement `GET /images/:id`:
  1. Query `images` joined with `blobs` by image ID.
  2. Stream binary file directly from disk using Axum's `ServeFile` or `Body`.
  3. Include appropriate `Content-Type` headers.

---

## Phase 2: Version 2.0 — Production & High Performance

After verifying v1.0, upgrade the architecture to handle concurrent traffic, background processing, and storage cleanup.

### Step 2.1: Asynchronous Worker Queue (Tokio Channels)
- [ ] Integrate `tokio::sync::mpsc` channel into application state.
- [ ] Build a background task consumer loop spawned inside `main.rs`.
- [ ] Move CPU-heavy operations off the main HTTP thread:
  - Image metadata extraction (width, height, format).
  - WebP format conversion and quality optimization (using the `image` or `webp` Rust crate).
  - EXIF metadata removal for user privacy.
- [ ] Update SQLite record status to `ready` when background optimization finishes.

### Step 2.2: Garbage Collection & Reference Counting
- [ ] Implement `DELETE /images/:id`:
  1. Fetch `blob_hash` associated with target image.
  2. Delete row from `images` table.
  3. Decrement `ref_count` in `blobs` table.
  4. If `ref_count == 0`, delete the physical file from `./data/store/` and remove the `blobs` record.

### Step 2.3: Production Hardening & Caching
- [ ] Configure `Cache-Control` headers for immutable static assets (`Cache-Control: public, max-age=31536000, immutable`).
- [ ] Implement robust error handling with custom `AppError` mapping to HTTP status codes.
- [ ] Create single-command container deployment via `Dockerfile` and `docker-compose.yml`.

---

## Verification & Testing Checklist

- [ ] **Deduplication Check:** Upload identical images twice via `POST /upload`. Confirm database creates 2 `images` entries, 1 `blobs` entry, and only 1 file on disk.
- [ ] **Retrieval Test:** Fetch images by ID using `curl` or browser and verify headers and binary rendering.
- [ ] **Deletion Test:** Upload duplicate images, delete one, and verify the physical blob file remains until the final referencing image is deleted.
