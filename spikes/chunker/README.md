# Spike M1 (b): chunker

Measures FastCDC chunking with keyed BLAKE3 chunk ids on the bench dataset:
throughput, chunk counts, and the bytes a 4 KiB edit costs at average chunk
sizes of 16, 32 and 64 KiB, against fixed 128 KiB blocks. Throwaway code: the
real chunker will live in `syncmax-chunker` (see docs/ARCHITECTURE.md).

Generate the dataset (the bench's defaults, seed 42), from the repo root in
PowerShell:

```powershell
cd lab; uv run python -c "from pathlib import Path; from syncbench.tree import make_dataset, DatasetSpec; make_dataset(Path('.work/chunker-dataset'), DatasetSpec())"
```

Run it (writes `<prefix>.json` and `<prefix>.md`), from the repo root:

```powershell
cargo run --release --manifest-path spikes/chunker/Cargo.toml -- lab/.work/chunker-dataset lab/results/YYYY-MM-DD-chunker YYYY-MM-DD "machine description"
```

Test:

```powershell
cargo test --manifest-path spikes/chunker/Cargo.toml
```
