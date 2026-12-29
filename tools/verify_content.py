"""Verify sample sources and relative documentation links before packaging."""
from hashlib import sha256
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "projects" / "Stillwater" / "assets"


def verify(root=ROOT):
    folder = root / ASSETS.relative_to(ROOT)
    records = json.loads((folder / "sources.json").read_bytes())
    count = 0
    for key, row in records.items():
        if not row["artists"] or row["license"] != "CC0-1.0":
            raise ValueError(f"Missing provenance for {key}")
        for name, info in row["files"].items():
            path = (folder / name).resolve()
            if not path.is_relative_to(folder.resolve()) or not path.is_file():
                raise ValueError(f"Missing asset {name}")
            if path.stat().st_size != info["size"] or sha256(path.read_bytes()).hexdigest() != info["sha256"]:
                raise ValueError(f"Source hash differs for {name}")
            count += 1
    print(f"Verified {count} files from {len(records)} Poly Haven assets")


def links():
    for doc in [ROOT / "README.md", *(ROOT / "docs").glob("*.md")]:
        for link in re.findall(r"\]\(([^)]+)\)", doc.read_text(encoding="utf8")):
            if link.startswith(("https://", "#")):
                continue
            path = (doc.parent / link.partition("#")[0]).resolve()
            if not path.is_relative_to(ROOT) or not path.exists():
                raise ValueError(f"Broken link in {doc.name} to {link}")
    print("Verified local documentation links")


if __name__ == "__main__":
    verify()
    links()
