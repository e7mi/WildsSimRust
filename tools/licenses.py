# Writes THIRD-PARTY-LICENSES.txt: the license files of every crate linked into the exe.
# Run it again after changing dependencies.
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
NOTICE = re.compile(
    r"licen[cs]e|copying|notice|copyright|unlicense|ofl|ufl", re.IGNORECASE
)
CODE = {".rs", ".py", ".toml", ".html", ".json"}


def cargo(*args):
    result = subprocess.run(["cargo", *args], cwd=ROOT, check=True, capture_output=True)
    return result.stdout.decode("utf-8")


def notices(folder):
    for path in sorted(folder.rglob("*")):
        name = path.relative_to(folder)
        # Fonts keep their license next to them, under the name of the font.
        wanted = NOTICE.search(path.name) or (
            name.parts[0] == "fonts" and path.suffix == ".txt"
        )
        if path.is_file() and wanted and path.suffix not in CODE:
            yield (
                path.read_text(encoding="utf-8", errors="replace")
                .replace("\r\n", "\n")
                .strip()
            )


def main():
    tree = cargo(
        "tree",
        "--locked",
        "-p",
        "wildssim",
        "-e",
        "normal",
        "--target",
        TARGET,
        "--prefix",
        "none",
        "-f",
        "{p}",
    )
    linked = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = json.loads(cargo("metadata", "--locked", "--format-version", "1"))[
        "packages"
    ]
    users, missing = {}, []
    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if (
            package["source"] is None
            or (package["name"], "v" + package["version"]) not in linked
        ):
            continue
        label = f"{package['name']} {package['version']} ({package['license']})"
        texts = set(notices(Path(package["manifest_path"]).parent))
        if not texts:
            missing.append(
                f"{label}\n  {package['repository']}\n  {', '.join(package['authors'])}"
            )
        for text in texts:
            users.setdefault(text, []).append(label)
    parts = ["Software and fonts included in wildssim.exe, and their licenses."]
    if missing:
        parts.append(
            "These packages ship no license file. Their license is named in brackets,\nand its full text appears below.\n\n"
            + "\n".join(missing)
        )
    for text, labels in sorted(users.items(), key=lambda item: item[1]):
        parts.append("\n".join(labels) + "\n\n" + text)
    out = ("\n\n" + "=" * 80 + "\n\n").join(parts) + "\n"
    (ROOT / "THIRD-PARTY-LICENSES.txt").write_text(out, encoding="utf-8", newline="\n")
    print(f"{len(linked)} crates, {len(users)} texts, {len(missing)} without a file")
    sys.stdout.write("\n".join(missing) + "\n")


main()
