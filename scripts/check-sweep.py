"""Check the entire generated input set and every failure against v0.10.1."""
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import sys
import tempfile

MANIFESTS = {
    "old": "2ec8df46e2244051029fe7cf12d112fa4234406fcf5b2f5f3c86981e4d3296d3",
    "modern": "a4b72a031b93e6fa0936c9ba60834a6044df3e3d1de52492cd256c2d0f4bc849",
}
BASELINE = Path(__file__).resolve().parents[1] / "core/tests/fixtures/sweep-v0.10.1.txt"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check(dictionary, binary, temp):
    reference = dict(line.split(" ", 1) for line in BASELINE.read_text().splitlines())
    for mode, style, bs in itertools.product(("standard", "strict", "loose"), MANIFESTS, range(3)):
        name = f"{mode}-{style}-{bs}"
        manifest = temp / f"{name}.tsv"
        out = temp / f"{name}.jsonl"
        cmd = [binary, dictionary, "--out", out, "--mode", mode,
               "--backspace", str(bs), "--manifest", manifest]
        if style == "modern":
            cmd.append("--modern")
        result = subprocess.run(cmd, capture_output=True, text=True)
        if result.returncode:
            sys.exit(result.stderr)
        stats = json.loads(result.stdout)
        if sha(manifest) != MANIFESTS[style]:
            sys.exit(f"{name}: input set changed. Inspect sweep --manifest before release.")
        observed = " ".join(map(str, (stats["words"], stats["variants"], stats["failures"],
                                      stats.get("backspace_skipped", 0), sha(out))))
        print(name, observed, flush=True)
        if observed != reference[name]:
            sys.exit(f"{name}: review changed failures. Expected {reference[name]}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        check(sys.argv[1], sys.argv[2], Path(folder))
