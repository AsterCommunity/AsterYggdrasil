#!/usr/bin/env python3
"""Keep version references on the Rust workspace release.

`Cargo.toml` `[workspace.package].version` is the release source of truth. The
panel manifest (`frontend-panel/package.json`), the Helm chart appVersion and
image tag, and the production Kustomize image tag must follow it. Helm and
Kustomize image tags may carry the Docker `v` prefix used by release images.
Individually versioned publishable crates (`aster_yggdrasil_protocol`,
`aster_yggdrasil_render`) and floating image tags are independent of the
workspace version.

    python3 scripts/check-release-versions.py [--root <repository>] [--self-test]
"""

import argparse
import json
import re
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FRONTEND_MANIFEST = "frontend-panel/package.json"
CHART_FILE = "deploy/helm/asteryggdrasil/Chart.yaml"
VALUES_FILE = "deploy/helm/asteryggdrasil/values.yaml"
PRODUCTION_OVERLAY = "deploy/kubernetes/overlays/production-example/kustomization.yaml"


def normalize_version(value):
    if isinstance(value, str) and value.startswith("v"):
        return value[1:]
    return value


def chart_app_version(text):
    match = re.search(r'^appVersion:\s*["\']?([^"\'\s#]+)["\']?\s*(?:#.*)?$', text, re.M)
    return match.group(1) if match else None


def values_image_tag(text):
    image = re.search(r"^image:\s*\n((?:[ \t]+.*\n?)*)", text, re.M)
    if not image:
        return None
    match = re.search(r'^\s+tag:\s*(?:"([^"]*)"|\'([^\']*)\'|([^\s#]*))', image.group(1), re.M)
    if not match:
        return None
    return next(group for group in match.groups() if group is not None)


def production_image_tag(text):
    match = re.search(r'^\s*(?:-\s*)?newTag:\s*["\']?([^"\'\s#]+)', text, re.M)
    return match.group(1) if match else None


def version_references(root):
    workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    expected = workspace["workspace"]["package"]["version"]
    frontend = json.loads((root / FRONTEND_MANIFEST).read_text(encoding="utf-8"))
    versions = {f"{FRONTEND_MANIFEST}: version": frontend.get("version")}
    for path, extractor in [
        (CHART_FILE, chart_app_version),
        (VALUES_FILE, values_image_tag),
        (PRODUCTION_OVERLAY, production_image_tag),
    ]:
        file = root / path
        value = extractor(file.read_text(encoding="utf-8")) if file.exists() else None
        field = {
            CHART_FILE: "appVersion",
            VALUES_FILE: "image.tag",
            PRODUCTION_OVERLAY: "newTag",
        }[path]
        versions[f"{path}: {field}"] = value
    return expected, versions


def mismatches(expected, versions):
    return [
        f"{field}: found {actual!r}, expected {expected!r} from Cargo.toml"
        for field, actual in versions.items()
        if normalize_version(actual) != expected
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


def fixture(tmp, workspace, frontend, chart=None, image_tag=None, new_tag=None):
    root = Path(tmp)
    (root / "frontend-panel").mkdir()
    (root / "deploy/helm/asteryggdrasil").mkdir(parents=True)
    (root / "deploy/kubernetes/overlays/production-example").mkdir(parents=True)
    (root / "Cargo.toml").write_text(
        f'[workspace.package]\nversion = "{workspace}"\n', encoding="utf-8"
    )
    (root / FRONTEND_MANIFEST).write_text(
        json.dumps({"version": frontend}), encoding="utf-8"
    )
    chart_version = workspace if chart is None else chart
    (root / CHART_FILE).write_text(
        f'apiVersion: v2\nname: asteryggdrasil\nappVersion: "{chart_version}"\n', encoding="utf-8"
    )
    tag = f"v{workspace}" if image_tag is None else image_tag
    (root / VALUES_FILE).write_text(
        f'image:\n  repository: ghcr.io/astercommunity/asteryggdrasil\n  tag: "{tag}"\n', encoding="utf-8"
    )
    overlay_tag = f"v{workspace}" if new_tag is None else new_tag
    (root / PRODUCTION_OVERLAY).write_text(
        f"images:\n  - name: ghcr.io/astercommunity/asteryggdrasil\n    newTag: {overlay_tag}\n",
        encoding="utf-8",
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
            root = fixture(tmp, "0.1.0-beta.5", "0.1.0-beta.5")
            (root / FRONTEND_MANIFEST).write_text("{}", encoding="utf-8")
            _expected, _versions, problems = check(root)
            self.assertEqual(
                problems,
                [
                    "frontend-panel/package.json: version: found None, "
                    "expected '0.1.0-beta.5' from Cargo.toml"
                ],
            )

    def test_stale_helm_and_kustomize_versions_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = fixture(
                tmp,
                "0.1.0-beta.5",
                "0.1.0-beta.5",
                chart="0.1.0-beta.4",
                image_tag="v0.1.0-beta.4",
                new_tag="0.1.0-beta.4",
            )
            _expected, _versions, problems = check(root)
            self.assertEqual(
                problems,
                [
                    "deploy/helm/asteryggdrasil/Chart.yaml: appVersion: found '0.1.0-beta.4', "
                    "expected '0.1.0-beta.5' from Cargo.toml",
                    "deploy/helm/asteryggdrasil/values.yaml: image.tag: found 'v0.1.0-beta.4', "
                    "expected '0.1.0-beta.5' from Cargo.toml",
                    "deploy/kubernetes/overlays/production-example/kustomization.yaml: newTag: "
                    "found '0.1.0-beta.4', expected '0.1.0-beta.5' from Cargo.toml",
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
