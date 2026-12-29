"""Check that run and serve save and export the same edit without a display."""

import json
import sys
import tempfile
import threading
import urllib.request
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "openaec" / "check"))
from check_tool import TIMEOUT, Tool


def run(cli, *args):
    code, stdout, stderr = cli.run("run", *args)
    if code != 0:
        raise RuntimeError(f"pointcloud-cli run failed ({code}): {stderr}")
    return [json.loads(line) for line in stdout.splitlines()]


def serve(cli, folder, commands):
    with cli.start("serve", "--headless", "--read-root", folder, "--write-root", folder) as server:
        timer = threading.Timer(TIMEOUT, server.kill)
        timer.start()
        try:
            address = json.loads(server.stdout.readline())
            for command, params in commands:
                request = urllib.request.Request(
                    f"{address['url']}/v1/tools/{command}",
                    data=json.dumps(params).encode(),
                    headers={
                        "Authorization": f"Bearer {address['key']}",
                        "Content-Type": "application/json",
                    },
                )
                with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
                    json.load(response)
        finally:
            timer.cancel()
            server.kill()


def check(cli, folder):
    source = folder / "survey.xyz"
    original = b"0 0 0\n1 0 0\n0 2 0\n0 0 3\n"
    source.write_bytes(original)
    offset = [5, 7, 9]
    expected = [(5, 7, 9), (6, 7, 9), (5, 9, 9), (5, 7, 12)]
    for route in ("run", "serve"):
        project = folder / f"{route}.ifcx"
        exported = folder / f"{route}.xyz"
        commands = [
            ("scan.open", {"path": str(source)}),
            ("scan.translate", {"offset": offset}),
            ("file.save", {"path": str(project)}),
            ("scan.export", {"path": str(exported)}),
        ]
        if route == "serve":
            serve(cli, folder, commands)
        else:
            args = []
            for command, params in commands:
                args.extend(["--cmd", f"{command}={json.dumps(params)}"])
            run(cli, *args)

        points = [tuple(map(float, row.split())) for row in exported.read_text().splitlines()]
        assert sorted(points) == sorted(expected), (route, points)
        state, = run(cli, "--in", project, "--cmd", "document.inspect")
        scan, = state["scans"]
        assert Path(scan["path"]) == source, (route, scan)
        assert scan["points"] == len(expected) and scan["transform"]["offset"] == offset, (route, scan)
        assert source.read_bytes() == original, f"{route} changed the source scan"


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        check(Tool(Path(sys.argv[1]).absolute(), root), root)
    print("Both headless routes preserved the source, saved the edit and exported the translated points.")
