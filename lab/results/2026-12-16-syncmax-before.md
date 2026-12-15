# Sync bench results, 2026-12-16

Machine: Windows 11, AMD64 Family 25 Model 33 Stepping 0, AuthenticAMD. Dataset: DatasetSpec(small_files=2000, folders=20, min_size=1024, max_size=32768, big_file_mib=64, seed=42).

## syncmax (syncmax 0.2.0)

Two daemons, default settings (30-day history, mass-change guard on), iroh with relays and address lookup off. Scans start from the file watcher.

| Scenario | Seconds | Wire bytes | Converged | Correct | Detail |
|---|---|---|---|---|---|
| 1 first sync | 10.08 | 0 | yes | yes | 2001 files, 96.1 MiB of data. The tool itself counted 104,201,736 bytes. Window opened before the change; 0.01 s of it was harness work, during which the tool already ran |
| 2 small edit in big file | 5.8 | 0 | yes | yes | 4 KiB changed in a 64 MiB file. The tool itself counted 41,663 bytes. Window opened before the change; 4.61 s of it was harness work, during which the tool already ran |
| 3 rename folder | 2.42 | 0 | yes | yes | folder holding the 64 MiB file renamed. The tool itself counted 429 bytes. Window opened before the change; 1.41 s of it was harness work, during which the tool already ran |
| 4 delete files | 2.31 | 0 | yes | yes | 100/100 deleted files still recoverable with default settings. The tool itself counted 14,905 bytes. Window opened before the change; 1.34 s of it was harness work, during which the tool already ran |
| 5 conflicting edits | 1.51 | 1,200 | yes | yes | both devices edited file00040.dat while apart. Versions on a: ['a', 'b'], on b: ['a', 'b']. Files on a: ['file00040 (conflict, a, 2026-12-15 2109).dat', 'file00040.dat']. The tool itself counted 50,525 bytes |
| 6 offline device returns | 3.47 | 2,400 | yes | yes | a added 100 and edited 10 files, b edited 5 and deleted 5 while apart. The tool itself counted 505,788 bytes |
