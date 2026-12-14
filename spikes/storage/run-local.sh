#!/usr/bin/env bash
# Runs the storage spike against local stand-ins: rclone's WebDAV and S3
# servers on loopback, plus the local filesystem as a control. Needs nothing
# but rclone on PATH. The credentials below exist only for these servers.
#
# Usage, from the repo root in Git Bash:
#   spikes/storage/run-local.sh <output prefix> <run date> <where>
set -euo pipefail

prefix=$1 date=$2 where=$3
work="lab/.work/storage-spike"
rm -rf "$work"
mkdir -p "$work/dav" "$work/s3/spike" "$work/fs"

rclone serve webdav "$work/dav" --addr 127.0.0.1:18080 --user spike --pass local-only \
  >"$work/webdav.log" 2>&1 &
dav_pid=$!
rclone serve s3 "$work/s3" --addr 127.0.0.1:18081 --auth-key spike,local-only-secret \
  >"$work/s3.log" 2>&1 &
s3_pid=$!
trap 'kill $dav_pid $s3_pid 2>/dev/null || true' EXIT

for port in 18080 18081; do
  for _ in $(seq 50); do
    if curl -s -o /dev/null "http://127.0.0.1:$port/"; then break; fi
    sleep 0.2
  done
done

export SPIKE_WEBDAV_SCHEME=webdav
export SPIKE_WEBDAV_ENDPOINT=http://127.0.0.1:18080
export SPIKE_WEBDAV_USERNAME=spike
export SPIKE_WEBDAV_PASSWORD=local-only

export SPIKE_S3_SCHEME=s3
export SPIKE_S3_ENDPOINT=http://127.0.0.1:18081
export SPIKE_S3_BUCKET=spike
export SPIKE_S3_REGION=us-east-1
export SPIKE_S3_ACCESS_KEY_ID=spike
export SPIKE_S3_SECRET_ACCESS_KEY=local-only-secret
export SPIKE_S3_DISABLE_CONFIG_LOAD=true
export SPIKE_S3_DISABLE_EC2_METADATA=true

export SPIKE_FS_SCHEME=fs
SPIKE_FS_ROOT="$(cd "$work/fs" && pwd -W)"
export SPIKE_FS_ROOT

cargo run -q --release --manifest-path spikes/storage/Cargo.toml -- \
  "$prefix" "$date" "$where" fs webdav s3
