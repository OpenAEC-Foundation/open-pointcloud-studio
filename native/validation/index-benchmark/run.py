"""Check and time the Linux Studio CLI on pinned PCD and E57 field scans."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
import time
from urllib.request import urlopen

PCL = "https://raw.githubusercontent.com/PointCloudLibrary/data/084fa0e260580cc765ded83de4ec3f495f1d6f1e/tutorials"
PYE57 = "https://raw.githubusercontent.com/davidcaron/pye57/a4b66d7787fa80dfc1980350f62f4a05a4c4eeac/tests/test_data"
# Expected finite point counts from the reference files in native/TEST_DATA.md.
SCANS = (
    (PCL, "room_scan1.pcd", "52c373a67d8beaa318b5e8c024f06e219f14acc1db28fa7333ff5dc73840428b", 112586),
    (PYE57, "test.e57", "9d5ab50157b27cb3eb501b7e3ff8223c1dad03a90d149d7b709b87d5de683bb8", 160838),
    (PYE57, "testSpherical.e57", "268b42e69bbbad85703933f24626b97736ec703b0a7c34550dcb6ed0830317e3", 155201),
)


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def read_field_scan(directory, offline, url, name, expected):
    if offline is None:
        path = directory / name
        with urlopen(url, timeout=60) as response, path.open("wb") as target:
            shutil.copyfileobj(response, target)
    else:
        path = offline / name
    if sha256(path) != expected:
        raise ValueError(f"{name}: unexpected SHA-256")
    return path.resolve()


def index_payloads(cache):
    files = {}
    for path in cache.rglob("*.bin"):
        if path.is_file():
            stat = path.stat()
            files[path.relative_to(cache)] = (stat.st_ino, stat.st_size, stat.st_mtime_ns)
    return files


def trial(binary, scan, expected_points, scratch):
    cache = scratch / "cache"
    env = {**os.environ, "XDG_CACHE_HOME": str(cache), "XDG_CONFIG_HOME": str(scratch / "config"),
           "OPS_INDEX_DIR": str(cache / "open-pointcloud-studio" / "indexes")}
    peak = scratch / "peak-kib"
    command = ["/usr/bin/time", "-f", "%M", "-o", peak, binary, "--index", scan]
    result = {}
    for stage in ("build", "reopen"):
        started = time.perf_counter()
        output = subprocess.check_output(command, text=True, env=env)
        elapsed = time.perf_counter() - started
        match = re.search(r"^Index ready: (\d+) points, (\d+) nodes \((\d+) leaves,", output, re.MULTILINE)
        if not match or int(match[1]) != expected_points:
            raise ValueError(f"{scan.name}: unexpected index summary: {output.strip()}")
        files = index_payloads(cache)
        leaves = [stat for path, stat in files.items() if re.fullmatch(r"r[0-7]*\.bin", path.name)]
        if len(leaves) != int(match[3]) or sum(stat[1] for stat in leaves) != expected_points * 40:
            raise ValueError(f"{scan.name}: leaf files disagree with the expected point count")
        if stage == "build":
            original = files
        elif files != original:
            raise ValueError(f"{scan.name}: reopening changed the binary index payloads")
        result[stage] = {"wall_seconds": elapsed, "peak_rss_kib": int(peak.read_text().strip()),
                         "nodes": int(match[2]), "leaves": len(leaves)}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--inputs", type=Path, help="use an existing directory with the three pinned files")
    parser.add_argument("--storage", required=True, help="describe source and cache storage, e.g. local NVMe SSD")
    parser.add_argument("--repetitions", type=int, default=3)
    args = parser.parse_args()
    if args.repetitions < 1:
        parser.error("--repetitions must be positive")
    binary = args.binary.resolve()
    cpu = subprocess.check_output(["lscpu"], text=True, env={**os.environ, "LC_ALL": "C"})
    cpu_fields = dict(line.strip().split(":", 1) for line in cpu.splitlines() if ":" in line)
    report = {
        "system": platform.platform(), "architecture": platform.machine(),
        "cpu": cpu_fields.get("Model name", platform.machine()).strip(),
        "available_logical_cpus": len(os.sched_getaffinity(0)),
        "system_ram_bytes": os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE"),
        "storage": args.storage, "rayon_threads": os.environ.get("RAYON_NUM_THREADS", "automatic"),
        "version": subprocess.check_output([binary, "--version"], text=True).strip(),
        "binary_sha256": sha256(binary), "scans": [],
    }
    with tempfile.TemporaryDirectory(prefix="studio-index-bench-") as temp:
        root = Path(temp).resolve()
        for base, name, digest, points in SCANS:
            url = f"{base}/{name}"
            source = read_field_scan(root, args.inputs, url, name, digest)
            runs = []
            for _ in range(args.repetitions):
                with tempfile.TemporaryDirectory(dir=root) as work:
                    runs.append(trial(binary, source, points, Path(work)))
            report["scans"].append({"file": name, "source": url, "source_bytes": source.stat().st_size,
                                    "sha256": digest, "points": points, "runs": runs})
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
