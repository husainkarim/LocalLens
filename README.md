# LocalLens

A privacy-first, self-hosted image server built in Rust. LocalLens strips sensitive metadata on ingest, stores pixels by content address, and serves images with strong HTTP caching — deduplicating identical files automatically.

```
JPEG / PNG  ──►  infer ──►  surgical EXIF strip ──►  SHA-256  ──►  CAS store
                                   │                                  │
                                   └──── minimal Orientation tag ◄────┘
```

## Why LocalLens

Photos carry more than pixels: GPS coordinates, device serials, timestamps, edit history, and thumbnails. LocalLens removes that metadata at the trust boundary, before anything is written to disk, while keeping images visually identical and upright.

Because the content-addressable store key is the SHA-256 of the *canonical* (stripped) bytes, two uploads that differ only in metadata resolve to the same blob. Deduplication is true byte-for-byte, and re-uploading the same photo never writes a second copy.

## Features

- **Surgical metadata stripping** — JPEG segments and PNG chunks are removed without decoding or re-encoding pixels.
- **Orientation preserved** — a minimal EXIF block containing only `Orientation` is re-injected, so phone photos stay upright.
- **Content-addressable storage** — SHA-256 keys, two-level fan-out (`store/ab/cd/<hash>`), atomic hard-link claims.
- **Crash-conscious durability** — file and directory `fsync` ordering keeps committed rows backed by durable bytes.
- **Metadata-aware deduplication** — identical stripped bytes collapse to one blob, one file on disk.
- **Strong HTTP semantics** — `ETag`, immutable `Cache-Control`, `304 Not Modified`, streamed responses.
- **Optional bearer auth** — constant-time `API_KEY` middleware with open health/readiness probes.
- **Boot-time safety checks** — same-filesystem validation, hard-link probe, and abandoned staging-file sweep.

Supported formats: **JPEG** and **PNG**. Maximum upload size: **25 MiB**. Maximum dimensions: **8192 × 8192**.

## Quick Start

### Prerequisites

- Rust 1.85+ (edition 2024)
- `cargo`

### Run

```bash
git clone <repository-url> LocalLens
cd LocalLens
cargo run
```

The server creates `data/db`, `data/store`, and `data/tmp` on first boot, applies migrations, runs startup checks, then listens on the address from `config.toml`.

```bash
# release build
cargo build --release
./target/release/LocalLens
```

## Configuration

`config.toml` provides the default bind address:

```toml
[server]
host = "0.0.0.0"
port = 8080
```

Environment variables override or extend the defaults:

| Variable    | Default            | Purpose                                                        |
|-------------|--------------------|----------------------------------------------------------------|
| `BIND_ADDR` | `host:port` config | Full listen address, e.g. `127.0.0.1:8080`.                    |
| `API_KEY`   | unset              | When set, protected routes require `Authorization: Bearer …`.  |
| `RUST_LOG`  | `info`             | `tracing` filter, e.g. `debug`.                                |

> **Security note:** the default bind is `0.0.0.0`, which is reachable from your LAN. If you expose LocalLens beyond localhost, set `API_KEY`.

## API

### `POST /upload`

Upload an image as a `multipart/form-data` body with two fields:

| Field      | Type   | Description       |
|------------|--------|-------------------|
| `img_name` | text   | Original filename (sanitized server-side). |
| `img_file` | file   | JPEG or PNG bytes. |

```bash
curl -X POST http://localhost:8080/upload \
  -H "Authorization: Bearer $API_KEY" \
  -F img_name=photo.jpg \
  -F img_file=@photo.jpg
```

Response:

```json
{
  "id": "2ef4c75e-95b0-47cf-a183-7cf2350549d6",
  "hash": "ac96c82d839a68ffd236281654e120302550c17bc3c3b2162cba12908d079f90",
  "deduplicated": false
}
```

| Status | Meaning                                            |
|--------|----------------------------------------------------|
| `201`  | New blob created.                                  |
| `200`  | Deduplicated: the canonical bytes already existed. |
| `400`  | Malformed multipart body, invalid image, or bad filename. |
| `413`  | Upload exceeds 25 MiB or dimension limits.         |
| `415`  | Unsupported media type.                            |
| `401`  | Missing or incorrect bearer token (if enabled).    |

The response includes an `ETag` header (`"<hash>"`). Use the returned `id` for fetch requests.

### `GET /images/{id}`

Streams the stored image for a given image id.

```bash
curl -o image.jpg http://localhost:8080/images/<image-id>
```

Response headers:

```
ETag: "<hash>"
Cache-Control: public, max-age=31536000, immutable
Content-Type: <sniffed mime type>
Content-Disposition: inline; filename*=UTF-8''<pct-encoded-filename>
```

Send `If-None-Match: "<hash>"` to receive `304 Not Modified`. Returns `404` for unknown ids.

### `GET /healthz`

Liveness probe. Returns `200 OK` while the process is serving.

### `GET /readyz`

Readiness probe. Returns `200 OK` when SQLite is reachable and the staging directory is writable; otherwise `503 Service Unavailable`.

Health and readiness endpoints never require authentication.

## Data Layout

```text
data/
├── db/
│   └── local.db          # SQLite (WAL mode)
├── store/
│   └── ab/cd/<hash>      # canonical blobs, content-addressed
└── tmp/
    └── canonical_*       # staging; swept when older than 1 hour
```

`data/tmp` and `data/store` **must reside on the same filesystem**: blobs are claimed with `hard_link`, and the server refuses to boot otherwise. The entire `data/` directory is git-ignored.

## Design Notes

- **Canonical bytes are the identity.** Hashing stripped bytes keeps deduplication stable across devices and metadata differences.
- **No re-encoding.** Re-encoding causes generation loss and unstable hashes; LocalLens edits JPEG/PNG containers only.
- **Color segments are retained.** JPEG `APP0` (JFIF), `APP2` (ICC), and `APP14` (Adobe) are kept to avoid color shifts; EXIF/XMP (`APP1`), IPTC/Photoshop (`APP13`), and comments are removed.
- **Atomic writes.** A temp file is fsynced, hard-linked into the store, and the parent directory is fsynced before the database transaction commits. Concurrent identical uploads race safely; `AlreadyExists` is a dedupe hit.
- **Derived state over stored state.** Reference counts and file paths are computed rather than persisted, eliminating drift.

## Development

```bash
make dev_run     # cargo-watch; recompile and restart on src changes
make dev_test    # cargo-watch; run the quick_dev integration test
```

### Tests

```bash
cargo test --bin LocalLens          # unit tests (ingest, storage, auth, handlers)
```

Integration test targets a running server:

```bash
cargo run                               # terminal 1
cargo test -q quick_dev -- --nocapture  # health, upload, fetch, 304, 404
```

Set `LOCALLENS_URL` to test a different instance and `API_KEY` when auth is enabled. The tester builds its own tiny PNG fixture (no external assets) and prints the status, headers, and body of every request.

## Project Structure

```text
src/
├── main.rs              # boot: config → db → storage checks → serve
├── db.rs                # SqliteConnectOptions, pool, migrations
├── ingest.rs            # metadata strip, dimensions, SHA-256
├── storage.rs           # CAS paths, fsync, hard-link claims, sweep
├── auth.rs              # optional constant-time bearer middleware
├── error.rs             # thiserror → HTTP status mapping
├── config/              # TOML configuration loader
└── routes/
    ├── upload.rs        # POST /upload
    ├── fetch.rs         # GET /images/{id}
    └── health.rs        # GET /healthz, GET /readyz
```

## Roadmap

**v1.0 — implemented**
- Content-addressable storage with deduplication
- Surgical JPEG/PNG metadata stripping with orientation preservation
- SQLite metadata and migrations
- Streaming fetch with caching and conditional requests
- Optional API-key auth, health/readiness probes, boot checks

**v2.0 — planned**
- Variant pipeline (thumbnails, WebP) producing new canonical blobs
- Deletion and background garbage collection with a grace window
- Docker / Compose packaging and graceful shutdown
- Range requests and variant content negotiation

See [roadmap.md](roadmap.md) for the detailed implementation plan and locked architectural decisions.

## License

MIT — see [LICENSE](LICENSE).
