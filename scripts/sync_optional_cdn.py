#!/usr/bin/env python3
"""
Sync optional clothing AssetBundles (optionalclothres/282) from laiffserver.com
into server/cdn_cache/android/optional/optionalclothres/282/ WITHOUT touching
system codepatch/ or config/ bundles of OB37 (1.94.1).

Usage:
  python3 scripts/sync_optional_cdn.py --init
  python3 scripts/sync_optional_cdn.py --sync-cloth [--limit 20]
"""

import argparse
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CDN_CACHE = ROOT / "server" / "cdn_cache"
DEFAULT_BASE_URL = "https://laiffserver.com/live/guild-update/v2/laiff926/"
OPTIONAL_REL = "android/optional/optionalclothres/282"
TARGET_VERSION = "1.94.1"


def encode_hash_ext(b64_hash: str) -> str:
    return b64_hash.replace("/", "~2F").replace("+", "~2B").replace("=", "~3D")


def write_versioninfo(cache_dir: Path, version: str = TARGET_VERSION) -> None:
    android_dir = cache_dir / "android"
    android_dir.mkdir(parents=True, exist_ok=True)
    (android_dir / "versioninfo").write_text(f"{version}\n0\n", encoding="utf-8")
    if not (android_dir / "fileinfo").exists():
        (android_dir / "fileinfo").write_text("", encoding="utf-8")


def sync_optional_cloth(base_url: str, cache_dir: Path, limit: int | None) -> None:
    write_versioninfo(cache_dir)
    opt_dir = cache_dir / OPTIONAL_REL
    bundles_dir = opt_dir / "gameassetbundles"
    bundles_dir.mkdir(parents=True, exist_ok=True)

    manifest_path = opt_dir / "fileinfo"
    manifest_url = f"{base_url.rstrip('/')}/{OPTIONAL_REL}/fileinfo"
    if not manifest_path.exists() or manifest_path.stat().st_size == 0:
        print(f"[fetch] {manifest_url}")
        req = urllib.request.Request(manifest_url, headers={"User-Agent": "BermudaEmu-CDNSync/1.0"})
        with urllib.request.urlopen(req, timeout=30) as resp:
            manifest_path.write_bytes(resp.read())

    lines = [l.strip() for l in manifest_path.read_text(encoding="utf-8", errors="ignore").splitlines() if l.strip()]
    print(f"[info] {len(lines)} optionalclothres entries in {manifest_path}")

    downloaded = 0
    cached = 0
    failed = 0

    for line in lines:
        parts = line.split(",")
        if len(parts) < 8:
            continue
        full_name, raw_hash, _raw_size, _state, zip_hash, _zip_size, is_comp, ftype = parts[:8]
        if ftype != "1":
            continue

        ext = encode_hash_ext(zip_hash if is_comp.lower() == "true" else raw_hash)
        rel_file = f"{OPTIONAL_REL}/gameassetbundles/{full_name}.{ext}"
        dest = cache_dir / rel_file
        dest.parent.mkdir(parents=True, exist_ok=True)

        if dest.exists() and dest.stat().st_size > 0:
            cached += 1
            continue

        if limit is not None and downloaded >= limit:
            break

        url = f"{base_url.rstrip('/')}/{rel_file}"
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "BermudaEmu-CDNSync/1.0"})
            with urllib.request.urlopen(req, timeout=60) as r:
                dest.write_bytes(r.read())
            downloaded += 1
            print(f"  [{downloaded}] {full_name} ({dest.stat().st_size} bytes)")
        except (urllib.error.URLError, TimeoutError) as e:
            failed += 1
            print(f"  [warn] failed {full_name}: {e}", file=sys.stderr)

    print(f"[done] downloaded={downloaded}, already_cached={cached}, failed={failed}")


def main() -> None:
    parser = argparse.ArgumentParser(description="Sync optionalclothres/282 CDN cache for Bermuda-Emu 1.94.1")
    parser.add_argument("--init", action="store_true", help="Write 1.94.1 versioninfo and empty compulsory fileinfo")
    parser.add_argument("--sync-cloth", action="store_true", help="Download optionalclothres/282 manifest and bundles")
    parser.add_argument("--base-url", type=str, default=DEFAULT_BASE_URL, help="Remote CDN base URL")
    parser.add_argument("--limit", type=int, default=None, help="Max number of new bundles to download in this run")
    args = parser.parse_args()

    CDN_CACHE.mkdir(parents=True, exist_ok=True)
    if args.sync_cloth:
        sync_optional_cloth(args.base_url, CDN_CACHE, args.limit)
    elif args.init:
        write_versioninfo(CDN_CACHE)
    else:
        parser.print_help()


if __name__ == "__main__":
    main()
