#!/usr/bin/env python3
"""Keep version references on the Rust workspace release.

`Cargo.toml` `[workspace.package].version` is the release source of truth. The
panel manifest (`frontend-panel/package.json`), the Helm chart appVersion and
image tag, and the production Kustomize image tag must follow it. Helm and
Kustomize image tags may carry the Docker `v` prefix used by release images.
Individually versioned publishable crates (`aster_yggdrasil_protocol`,
`aster_yggdrasil_render`) and floating image tags are independent of the
workspace version.

Requires PyYAML 6.0.3.

    python3 scripts/check-release-versions.py [--root <repository>] [--self-test]
"""

import argparse
import json
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

try:
    import yaml
except ModuleNotFoundError as exc:
    raise SystemExit(
        "PyYAML is required for check-release-versions.py; install PyYAML==6.0.3"
    ) from exc

ROOT = Path(__file__).resolve().parents[1]
FRONTEND_MANIFEST = "frontend-panel/package.json"
CHART_FILE = "deploy/helm/asteryggdrasil/Chart.yaml"
VALUES_FILE = "deploy/helm/asteryggdrasil/values.yaml"
PRODUCTION_OVERLAY = "deploy/kubernetes/overlays/production-example/kustomization.yaml"
IMAGE_REPOSITORY = "ghcr.io/astercommunity/asteryggdrasil"
IMAGE_TAG_FIELDS = {f"{VALUES_FILE}: image.tag", f"{PRODUCTION_OVERLAY}: newTag"}


def normalize_image_tag(value):
    if isinstance(value, str) and value.startswith("v"):
        return value[1:]
    return value


def load_yaml(path):
    if not path.exists():
        return None
    loaded = yaml.safe_load(path.read_text(encoding="utf-8"))
    return loaded if isinstance(loaded, dict) else None


def version_references(root):
    workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    expected = workspace["workspace"]["package"]["version"]
    frontend = json.loads((root / FRONTEND_MANIFEST).read_text(encoding="utf-8"))
    chart = load_yaml(root / CHART_FILE)
    values = load_yaml(root / VALUES_FILE)
    overlay = load_yaml(root / PRODUCTION_OVERLAY)

    image = values.get("image") if values else None
    images = overlay.get("images") if overlay else None
    app_images = [
        entry
        for entry in (images if isinstance(images, list) else [])
        if isinstance(entry, dict) and entry.get("name") == IMAGE_REPOSITORY
    ]
    app_image = app_images[0] if app_images else None

    return expected, {
        f"{FRONTEND_MANIFEST}: version": frontend.get("version"),
        f"{CHART_FILE}: appVersion": chart.get("appVersion") if chart else None,
        f"{VALUES_FILE}: image.tag": image.get("tag") if isinstance(image, dict) else None,
        f"{PRODUCTION_OVERLAY}: newTag": app_image.get("newTag") if isinstance(app_image, dict) else None,
    }


def mismatches(expected, versions):
    problems = []
    for field, actual in versions.items():
        compared = normalize_image_tag(actual) if field in IMAGE_TAG_FIELDS else actual
        if compared != expected:
            problems.append(
                f"{field}: found {actual!r}, expected {expected!r} from Cargo.toml"
            )
    return problems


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


def fixture(tmp, workspace, frontend, chart=None, image_tag=None, new_tag=None, values_text=None, overlay_text=None):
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
        values_text if values_text is not None else
        f'image:\n  repository: {IMAGE_REPOSITORY}\n  tag: "{tag}"\n',
        encoding="utf-8",
    )
    overlay_tag = f"v{workspace}" if new_tag is None else new_tag
    (root / PRODUCTION_OVERLAY).write_text(
        overlay_text if overlay_text is not None else
        f"images:\n  - name: {IMAGE_REPOSITORY}\n    newTag: {overlay_tag}\n",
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

    def test_frontend_version_requires_exact_match(self):
        with tempfile.TemporaryDirectory() as tmp:
            _expected, _versions, problems = check(fixture(tmp, "0.1.0-beta.5", "v0.1.0-beta.5"))
            self.assertEqual(
                problems,
                [
                    "frontend-panel/package.json: version: found 'v0.1.0-beta.5', "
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

    def test_inline_yaml_image_mapping_is_supported(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = fixture(
                tmp,
                "0.1.0-beta.5",
                "0.1.0-beta.5",
                values_text=f'image: {{repository: {IMAGE_REPOSITORY}, tag: "v0.1.0-beta.5"}}\n',
            )
            _expected, _versions, problems = check(root)
            self.assertEqual(problems, [])

    def test_production_tag_is_selected_by_application_image_name(self):
        with tempfile.TemporaryDirectory() as tmp:
            overlay = (
                "images:\n"
                "  - name: registry.example/support-service\n"
                "    newTag: v0.1.0-beta.5\n"
                f"  - name: {IMAGE_REPOSITORY}\n"
                "    newTag: v0.1.0-beta.4\n"
            )
            root = fixture(tmp, "0.1.0-beta.5", "0.1.0-beta.5", overlay_text=overlay)
            _expected, _versions, problems = check(root)
            self.assertEqual(
                problems,
                [
                    "deploy/kubernetes/overlays/production-example/kustomization.yaml: newTag: "
                    "found 'v0.1.0-beta.4', expected '0.1.0-beta.5' from Cargo.toml"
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
