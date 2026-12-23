"""Scan an APK for secrets before it goes to the public releases repo.

Usage: python -I scripts/scan_apk.py path/to/app.apk

Reads every entry of the APK (dex, native libraries, resources) and looks
at its printable strings. Exits 1 if any secret pattern matches, or if a
path under this PC's home folder is inside: it shows the builder's user
name (scripts/build_apk.sh keeps those out). Other local paths, e-mail-like
strings and URL hosts are listed for a human to read: they are usually
library noise.
"""

import re
import sys
import zipfile
from collections import defaultdict
from pathlib import Path

SECRETS = {
    "private key block": rb"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    "AWS access key": rb"\b(AKIA|ASIA)[0-9A-Z]{16}\b",
    "GitHub token": rb"\b(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36}\b|github_pat_[A-Za-z0-9_]{40,}",
    "Google API key": rb"\bAIza[0-9A-Za-z_\-]{35}\b",
    "Slack token": rb"\bxox[abprs]-[A-Za-z0-9-]{10,}",
    "sk- style API key": rb"\bsk-(ant-)?[A-Za-z0-9_\-]{20,}",
    "Stripe key": rb"\b(sk|rk|pk)_(live|test)_[A-Za-z0-9]{16,}",
    "JWT": rb"\beyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}",
    "password or secret assignment": rb"(?i)\b(password|passwd|pwd|secret|api_?key|access_?token|auth_?token|client_secret)\s*[:=]\s*[\"']?[^\s\"']{6,}",
    "URL with credentials": rb"[a-z][a-z0-9+.\-]*://[^/\s:@]+:[^/\s@]+@[^\s]+",
    "builder's home folder": rb"(?i)[\\/](Users|home)[\\/]+%s\b[^\x00\"' ]{0,60}"
    % re.escape(Path.home().name.encode()),
    "private LAN address": rb"\b(192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(1[6-9]|2\d|3[01])\.\d+\.\d+)\b",
}
REVIEW = {
    "local user path": rb"(?i)(C:[\\/]+Users[\\/]+[A-Za-z0-9_.\-]+|/home/[a-z0-9_\-]+|/Users/[A-Za-z0-9_\-]+)[^\x00\"' ]{0,60}",
    "e-mail-like string": rb"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b",
}
URL_HOST = re.compile(rb"https?://([A-Za-z0-9.\-]+)")


def printable_strings(data, min_len=6):
    """ASCII and UTF-16LE runs, the two encodings dex and .so files use."""
    yield from re.findall(rb"[\x20-\x7e]{%d,}" % min_len, data)
    for run in re.findall(rb"(?:[\x20-\x7e]\x00){%d,}" % min_len, data):
        yield run.replace(b"\x00", b"")


def scan(apk):
    found = {label: defaultdict(set) for label in (*SECRETS, *REVIEW)}
    hosts = defaultdict(set)
    with zipfile.ZipFile(apk) as z:
        for name in z.namelist():
            for s in printable_strings(z.read(name)):
                for label, pattern in (*SECRETS.items(), *REVIEW.items()):
                    for m in re.finditer(pattern, s):
                        found[label][m.group(0)[:120].decode("ascii", "replace")].add(name)
                for m in URL_HOST.finditer(s):
                    hosts[m.group(1).decode().lower()].add(name)
    return found, hosts


def report(found, hosts):
    for label, hits in found.items():
        kind = "SECRET" if label in SECRETS else "review"
        print(f"[{kind}] {label}: {len(hits)}")
        for value, names in sorted(hits.items())[:20]:
            print(f"    {value!r} in {sorted(names)[:3]}")
    print(f"[review] URL hosts: {len(hosts)}")
    for host, names in sorted(hosts.items()):
        print(f"    {host} in {sorted(names)[:3]}")


def main():
    apk = Path(sys.argv[1])
    found, hosts = scan(apk)
    report(found, hosts)
    secrets = sum(len(found[label]) for label in SECRETS)
    print(f"\n{apk.name}: {secrets} secret match(es)")
    return 1 if secrets else 0


if __name__ == "__main__":
    sys.exit(main())
