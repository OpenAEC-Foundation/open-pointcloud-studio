"""Compare the desktop executable and the running cloud API on the same scan."""

import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.request import Request, urlopen


def compare(desktop, url, version, directory):
    def run(*args):
        return subprocess.check_output([desktop, *args], text=True, timeout=90).strip()

    if run("--version") != f"open-pointcloud-studio {version}":
        raise ValueError("the desktop version differs from the requested release")
    with urlopen(f"{url}/v1/health", timeout=10) as response:
        health = json.load(response)
    if health["status"] != "ok" or health["versie"] != version:
        raise ValueError(f"unexpected API health response: {health}")

    def call(tool, **body):
        req = Request(f"{url}/v1/tools/{tool}", data=json.dumps(body).encode(),
                      headers={"Content-Type": "application/json",
                               "Authorization": "Bearer " + os.environ["API_KEY"]})
        with urlopen(req, timeout=90) as response:
            return json.load(response)

    subprocess.run([sys.executable, "-I", Path(__file__).with_name("make-test-files.py"),
                    directory], check=True)
    source = directory / "room.xyz"
    points = len(source.read_text().splitlines())
    box = {"min": [-0.5, -0.5, 0], "max": [4.5, 3.5, 1.2]}
    bounds = ",".join(str(v) for v in box["min"] + box["max"])
    for ext in ("las", "laz", "e57"):
        scan = source.with_suffix("." + ext)
        run("--export", source, scan)
        upload = {"name": scan.name, "format": ext,
                  "data": base64.b64encode(scan.read_bytes()).decode("ascii")}
        info = call("inspect", input=upload)["report"]
        if info["points"] != points:
            raise ValueError(f"{ext}: expected {points} points, got {info['points']}")
        outputs = directory / ext
        outputs.mkdir()
        for tool, target, args, options in [
            ("convert", "room.ply", ["--export", scan], {"output_format": "ply"}),
            ("section_drawing", "room.dxf", ["--drawing", scan, bounds],
             {"output_format": "dxf", "view": "plan", "box": box}),
        ]:
            path = outputs / target
            run(*args, path)
            answer = call(tool, input=upload, **options)
            result = base64.b64decode(answer["output"]["data"], validate=True)
            if not result or path.read_bytes() != result:
                raise ValueError(f"{ext}: different or empty {target} from the desktop and {tool}")
            digest = hashlib.sha256(result).hexdigest()
            if answer["output"]["sha256"] != digest or answer["output"]["bytes"] != len(result):
                raise ValueError(f"{ext}: inconsistent file metadata from {tool}")
            if tool == "section_drawing" and answer["report"]["drawn_points"] <= 0:
                raise ValueError(f"{ext}: empty section drawing")
            print(f"{ext.upper()} ({points} points) → {target}: {len(result)} equal bytes, SHA-256 {digest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("desktop", type=Path)
    parser.add_argument("url")
    parser.add_argument("version")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        compare(args.desktop.resolve(), args.url.rstrip("/"), args.version, Path(work))
