"""Compare two optimized Startpoint executables built with rune/tooling."""

import argparse
import csv
import hashlib
import json
import re
import statistics
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path


def scroll(time, distance):
    return {"t": time, "type": "scroll", "x": 450, "y": 550, "dy": distance, "dur": 0.6}


SCENARIOS = {
    "Library scroll": ("library", [scroll(0.1, 1500), scroll(1.0, -1000)]),
    "Library resize": ("library", [
        {"t": 0.1, "type": "resize", "dw": -320, "dh": -160, "dur": 0.6},
        {"t": 1.0, "type": "resize", "dw": 320, "dh": 160, "dur": 0.6},
    ]),
    "Infinite Wall scroll": ("infinite-wall", [scroll(0.1, 1500), scroll(1.0, -1000)]),
    "Search and reveal": ("commands", [
        {"t": 0.1, "type": "type", "text": "Hike", "every": 0.12},
        {"t": 0.9, "type": "key", "name": "Enter"},
    ]),
    "Journal typing": ("journal", [
        {"t": 0.1, "type": "click", "key": "journal-text/input"},
        {"t": 0.2, "type": "type", "text": "A note about this session.", "every": 0.045},
    ]),
    "Settings navigation": ("settings", [
        {"t": 0.3, "type": "click", "key": "customize"},
        {"t": 0.65, "type": "scroll", "x": 600, "y": 540, "dy": 650, "dur": 0.65},
    ]),
    "Animated effects": ("component-effects", []),
    "Toolbar hover": ("library", [
        {"t": t, "type": "move", "key": key}
        for t, key in [(0.1, "search"), (0.4, "settings"), (0.7, "sidebar-toggle"),
                       (1.0, "search"), (1.3, "settings"), (1.6, "sidebar-toggle")]
    ]),
}


def create_cover(path):
    """Create the same 2160×3240 RGB PNG on both runs without an imaging dependency."""
    width, height = 2160, 3240
    line = bytes(x % 256 for x in range(width * 3))
    pixels = b"".join(b"\0" + line[y % 3:] + line[:y % 3] for y in range(height))

    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    header = struct.pack(">2I5B", width, height, 8, 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(pixels, 1)) + chunk(b"IEND", b""))


def measure(binary, scene, script):
    command = [str(binary), "--scene", scene, "--script", str(script),
               "--size", "1280x840", "--scale", "1", "--fps", "60", "--frames", "120"]
    if sys.platform == "darwin":
        command = ["/usr/bin/time", "-l", *command]
    run = subprocess.run(command, capture_output=True, text=True, timeout=90)
    if run.returncode:
        raise RuntimeError(run.stderr)
    cpu = re.search(r"first frame ([\d.]+) ms, frame cpu mean ([\d.]+) ms p50 ([\d.]+) p95 ([\d.]+) max ([\d.]+)", run.stderr)
    if not cpu:
        raise ValueError(f"No Rune frame summary: {run.stderr}")
    metrics = dict(zip(("first_ms", "mean_ms", "p50_ms", "p95_ms", "max_ms"), map(float, cpu.groups())))
    rss = re.search(r"(\d+)  maximum resident set size", run.stderr)
    if rss:
        metrics["peak_mib"] = int(rss[1]) / 1048576
    return metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--rounds", default=7, type=int)
    parser.add_argument("--scenario", choices=[*SCENARIOS, "Cover import"])
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    binaries = {"before": args.before.resolve(), "after": args.after.resolve()}
    if hashlib.sha256(binaries["before"].read_bytes()).digest() == hashlib.sha256(binaries["after"].read_bytes()).digest():
        parser.error("The two executables are identical")
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    counts = {}
    for build, binary in binaries.items():
        # A headless flag makes Startpoint's diagnostics use a temporary example database.
        result = subprocess.run([binary, "--diagnostics", "--list-scenes"], check=True,
                                capture_output=True, text=True, timeout=60)
        match = re.search(r"^Installed games: (\d+)$", result.stdout, re.MULTILINE)
        if not match:
            parser.error(f"Could not verify the {build} example library size")
        counts[build] = int(match[1])
    if counts["before"] != counts["after"]:
        parser.error(f"Example library sizes differ: {counts}")
    print(f"Verified {counts['before']} example games in both builds.", flush=True)
    with tempfile.TemporaryDirectory() as directory, args.csv.open("w", newline="") as output:
        script = Path(directory) / "input.json"
        cover = Path(directory) / "cover.png"
        create_cover(cover)
        scenarios = {**SCENARIOS, "Cover import": ("artwork", [
            {"t": 0.2, "type": "click", "key": "upload-artwork"},
            {"t": 0.35, "type": "file-dialog", "path": str(cover)},
        ])}
        writer = csv.DictWriter(output, fieldnames=("scenario", "round", "build", "first_ms", "mean_ms", "p50_ms", "p95_ms", "max_ms", "peak_mib"))
        writer.writeheader()
        for scenario, (scene, events) in scenarios.items():
            if args.scenario and scenario != args.scenario:
                continue
            script.write_text(json.dumps(events))
            samples = {"before": [], "after": []}
            for round_number in range(args.rounds + 1):
                order = ("after", "before") if round_number % 2 == 0 else ("before", "after")
                for build in order:
                    metrics = measure(binaries[build], scene, script)
                    if round_number:  # First pair warms the filesystem and shader caches.
                        samples[build].append(metrics["p95_ms"])
                        writer.writerow(dict(scenario=scenario, round=round_number, build=build, **metrics))
            output.flush()
            before, after = (statistics.median(samples[build]) for build in ("before", "after"))
            print(f"{scenario}: {before:.3f} → {after:.3f} ms p95 ({(after / before - 1):+.1%})", flush=True)


if __name__ == "__main__":
    main()
