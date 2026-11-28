#!/usr/bin/env python3
"""CI gate and packager for the skill zip, dist/ux-extract.zip.

The zip is a committed release asset (uploaded by release.yml and shipped
with SHA256SUMS). A contributor who edits the skill source and forgets to
repackage would otherwise publish stale skill content under the new version.

    python .github/scripts/check_skill_zip.py          # verify (CI)
    python .github/scripts/check_skill_zip.py --write  # rebuild, then verify

Verification extracts the zip in memory and compares it file-for-file (names
and sha256) with .agents/skills/ux-extract/. --write is deterministic (sorted
names, fixed timestamps, mode 0644), so running it twice on unchanged sources
leaves the committed zip byte-identical.

Run standalone (no shell quoting, no third-party deps) under bash and pwsh.
"""

import hashlib
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / ".agents" / "skills" / "ux-extract"
ZIP = ROOT / "dist" / "ux-extract.zip"
# The zip stores entries under this prefix.
PREFIX = "ux-extract/"
# Fixed timestamp: keeps --write reproducible.
STAMP = (2026, 1, 1, 0, 0, 0)


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def source_files() -> dict:
    files = {}
    for path in SOURCE.rglob("*"):
        if not path.is_file():
            continue
        # Bytecode is not shipped: running the bundled scripts must not make the
        # zip look stale.
        if "__pycache__" in path.parts or path.suffix == ".pyc":
            continue
        rel = path.relative_to(SOURCE).as_posix()
        files[rel] = path.read_bytes()
    return files


def write_zip():
    """Rebuild dist/ux-extract.zip from the source tree, deterministically."""
    files = source_files()
    temporary = ZIP.with_suffix(".zip.tmp")
    ZIP.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(temporary, "w", zipfile.ZIP_DEFLATED) as archive:
        for rel in sorted(files):
            info = zipfile.ZipInfo(PREFIX + rel, date_time=STAMP)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16  # regular file, rw-r--r--
            archive.writestr(info, files[rel])
    temporary.replace(ZIP)
    return len(files)


def zip_files() -> dict:
    files = {}
    with zipfile.ZipFile(ZIP) as archive:
        for name in archive.namelist():
            # Skip directory entries (trailing `/`).
            if name.endswith("/"):
                continue
            if not name.startswith(PREFIX):
                return {"__error__": f"unexpected zip entry `{name}`"}
            rel = name[len(PREFIX):]
            files[rel] = sha256(archive.read(name))
    return files


def main():
    argv = sys.argv[1:]
    write = argv == ["--write"]
    if argv and not write:
        print("usage: check_skill_zip.py [--write]")
        return 2
    if not SOURCE.is_dir():
        print("missing .agents/skills/ux-extract/")
        return 1

    if write:
        count = write_zip()
        print(f"rebuilt {ZIP.relative_to(ROOT).as_posix()} from {count} source files")
    elif not ZIP.is_file():
        print("missing dist/ux-extract.zip")
        print("hint: python .github/scripts/check_skill_zip.py --write")
        return 1

    sources = {rel: sha256(data) for rel, data in source_files().items()}
    zipped = zip_files()
    if "__error__" in zipped:
        print(f"skill zip check failed: {zipped['__error__']}")
        return 1

    errors = []
    if sources.keys() != zipped.keys():
        errors.append(
            f"file set mismatch: zip has {sorted(zipped)} vs source {sorted(sources)}"
        )
    for rel in sources.keys() & zipped.keys():
        if sources[rel] != zipped[rel]:
            errors.append(f"content drift in `{rel}`")

    if errors:
        for error in errors:
            print(f"skill zip drift: {error}")
        print("hint: python .github/scripts/check_skill_zip.py --write")
        return 1

    print(f"skill zip OK: {len(sources)} files match .agents/skills/ux-extract/")
    return 0


if __name__ == "__main__":
    sys.exit(main())
