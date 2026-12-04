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
