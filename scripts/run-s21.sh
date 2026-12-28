#!/usr/bin/env sh

set -eu

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT_DIR"

FOLIOCHEF_HOST=${FOLIOCHEF_HOST:-127.0.0.1}
PORT=${PORT:-3001}
FOLIOCHEF_DATA=${FOLIOCHEF_DATA:-./data}
FOLIOCHEF_DIST=${FOLIOCHEF_DIST:-./client/dist}
FOLIOCHEF_TOKEN=${FOLIOCHEF_TOKEN:-}

export FOLIOCHEF_HOST PORT FOLIOCHEF_DATA FOLIOCHEF_DIST

if [ -n "$FOLIOCHEF_TOKEN" ]; then
  export FOLIOCHEF_TOKEN
fi

BINARY=server-rs/target/release/foliochef-server
if [ ! -x "$BINARY" ]; then
  cargo build --release --manifest-path server-rs/Cargo.toml
fi

if [ ! -f "$FOLIOCHEF_DIST/index.html" ]; then
  echo "Missing $FOLIOCHEF_DIST/index.html. Run: npm --prefix client run build" >&2
  exit 1
fi

exec "./$BINARY"
