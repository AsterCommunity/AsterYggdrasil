#!/usr/bin/env python3
"""Keep version references on the Rust workspace release.

`Cargo.toml` `[workspace.package].version` is the release source of truth. The
panel has its own manifest, `frontend-panel/package.json`, which drifted behind
it in v0.1.0-beta.5 (it was left on 0.1.0-beta.3). Individually versioned
publishable crates (`aster_yggdrasil_protocol`, `aster_yggdrasil_render`) and
the floating `:edge` image tag are independent of the workspace version.

    python3 scripts/check-release-versions.py [--root <repository>] [--self-test]
"""

import argparse
import json
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FRONTEND_MANIFEST = "frontend-panel/package.json"


def version_references(root):
    workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    expected = workspace["workspace"]["package"]["version"]
    frontend = json.loads((root / FRONTEND_MANIFEST).read_text(encoding="utf-8"))
    return expected, {f"{FRONTEND_MANIFEST}: version": frontend.get("version")}


def mismatches(expected, versions):
    return [
        f"{field}: found {actual!r}, expected {expected!r} from Cargo.toml"
        for field, actual in versions.items()
        if actual != expected
    ]


def check(root):
    expected, versions = version_references(root)
    return expected, versions, mismatches(expected, versions)


def run(root):
    expected, versions, problems = check(root)
    if problems:
        print("Release versions are out of sync:\n" + "\n".join(problems), file=sys.stderr)
        return 1
    count = len(versions)
    print(f"Release versions match Cargo.toml: {expected} ({count} reference{'s' if count != 1 else ''})")
    return 0


def fixture(tmp, workspace, frontend):
    root = Path(tmp)
    (root / "frontend-panel").mkdir()
    (root / "Cargo.toml").write_text(
        f'[workspace.package]\nversion = "{workspace}"\n', encoding="utf-8"
    )
    (root / FRONTEND_MANIFEST).write_text(
        json.dumps({"version": frontend}), encoding="utf-8"
    )
    return root


class ReleaseVersionGuard(unittest.TestCase):
    def test_matching_frontend_version_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            _expected, _versions, problems = check(fixture(tmp, "0.1.0-beta.5", "0.1.0-beta.5"))
            self.assertEqual(problems, [])

    def test_stale_frontend_version_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            _expected, _versions, problems = check(fixture(tmp, "0.1.0-beta.5", "0.1.0-beta.3"))
            self.assertEqual(
                problems,
                [
                    "frontend-panel/package.json: version: found '0.1.0-beta.3', "
                    "expected '0.1.0-beta.5' from Cargo.toml"
                ],
            )

    def test_missing_frontend_version_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "frontend-panel").mkdir()
            (root / "Cargo.toml").write_text(
                '[workspace.package]\nversion = "0.1.0-beta.5"\n', encoding="utf-8"
            )
            (root / FRONTEND_MANIFEST).write_text("{}", encoding="utf-8")
            _expected, _versions, problems = check(root)
            self.assertEqual(
                problems,
                [
                    "frontend-panel/package.json: version: found None, "
                    "expected '0.1.0-beta.5' from Cargo.toml"
                ],
            )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, help="repository root (defaults to this checkout)")
    parser.add_argument("--self-test", action="store_true", help="run the script's own tests")
    args = parser.parse_args(argv)
    if args.self_test:
        result = unittest.TextTestRunner().run(
            unittest.defaultTestLoader.loadTestsFromTestCase(ReleaseVersionGuard)
        )
        return 0 if result.wasSuccessful() else 1
    return run((args.root or ROOT).resolve())


if __name__ == "__main__":
    sys.exit(main())
