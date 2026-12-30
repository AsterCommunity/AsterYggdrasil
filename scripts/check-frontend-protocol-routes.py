#!/usr/bin/env python3
"""Keep protocol texture routes out of the panel frontend.

The panel (`frontend-panel/src/`) is a site surface: it must load images and
call APIs through the site-scoped routes (`/api/v1/...`), never through the
launcher protocol pair under `/api/yggdrasil`. Those protocol routes belong to
launchers, and every panel consumer that used to render their URLs now points
at the site routes (#272). The rule is a CI guard because the leak is a
substring in one of hundreds of frontend files: no compiler or clippy lint
sees it.

The scan is the literal substring `api/yggdrasil` over every tracked file
under `frontend-panel/src/`, reported as file:line. Any hit outside
ALLOWLIST fails. An ALLOWLIST entry whose file no longer contains the
substring is stale and fails too, so the allowlist only shrinks. The guard
states its scope honestly: building the prefix dynamically (`"api/" +
"yggdrasil"`) evades a lexical check; code review remains the last line of
defense.

    python3 scripts/check-frontend-protocol-routes.py [--root <repository>] [--self-test]
"""

import pathlib
import subprocess
import sys
import tempfile
import unittest

NEEDLE = "api/yggdrasil"
SCAN_ROOT = "frontend-panel/src"

# Known hits at guard-introduction time. Each entry names why the file is
# exempt; the entry is dropped when the file stops carrying the substring,
# and a stale entry fails the guard.
ALLOWLIST = {
    # Generated from the full OpenAPI document (`bun run generate-api`): it
    # factually describes the whole API surface, protocol routes included.
    # It is a type/paths declaration, not a call the panel makes.
    "frontend-panel/src/services/api.generated.ts": (
        "generated OpenAPI SDK; a factual description of the API surface, not a call"
    ),
    # Assertion around `yggdrasilApiRoot`: the launcher server-address copy
    # flow shows the configured Yggdrasil API root to users, so the test
    # asserts URL building/display from the runtime config, not a request
    # the panel itself sends.
    "frontend-panel/src/services/apiServices.test.ts": (
        "asserts launcher server-address display config (yggdrasilApiRoot), not a fetch"
    ),
    # Fixture value of `public_base_urls` in the public frontend config
    # store test: config display data for the launcher copy flow, never a
    # request target of the panel.
    "frontend-panel/src/stores/frontendConfigStore.test.ts": (
        "public_base_urls fixture for config display, not a request"
    ),
    # Yggdrasil protocol client surface: the launcher protocol methods and
    # server-address root live here; the panel UI itself calls site routes.
    "frontend-panel/src/services/yggdrasilService.ts": (
        "Yggdrasil protocol client and launcher server-address config, not a panel UI request"
    ),
    # Runtime endpoint wiring test asserting yggdrasilApiRoot() config, like
    # apiServices.test.ts above; not a panel fetch.
    "frontend-panel/src/services/httpRuntimeConfig.test.ts": (
        "asserts runtime yggdrasilApiRoot config, not a fetch"
    ),
    # Unit tests for the protocol client's URL construction above; they assert
    # protocol paths, not panel UI requests.
    "frontend-panel/src/services/yggdrasilServiceBranches.test.ts": (
        "tests the Yggdrasil protocol client URL construction, not a fetch"
    ),
}


def tracked_files(root):
    """Every tracked file under the scan root, as repo-relative POSIX paths."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", f"{SCAN_ROOT}"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    return sorted(name for name in filter(None, listed) if (root / name).is_file())


def hit_lines(path):
    """One 1-based line number per line of `path` carrying the needle."""
    return [
        number
        for number, line in enumerate(
            path.read_text(encoding="utf-8", errors="replace").splitlines(), start=1
        )
        if NEEDLE in line
    ]


def errors(hits_by_file, allowlist=ALLOWLIST):
    """One error per problem: a hit without an allowlist entry, or a stale
    allowlist entry (the file is gone, or carries no hit any more).

    `hits_by_file` maps every tracked scan-root file to its hit list, so the
    function is pure: a missing key means the file is gone.
    """
    problems = []
    for name, lines in sorted(hits_by_file.items()):
        if not lines or name in allowlist:
            continue
        for line in lines:
            problems.append(
                f"{name}:{line}: panel source references a protocol route "
                f"('{NEEDLE}'); use a site route (/api/v1/...) instead"
            )
    for name, reason in sorted(allowlist.items()):
        lines = hits_by_file.get(name)
        if lines is None:
            problems.append(
                f"stale allowlist entry for {name}: the file is gone; drop the entry ({reason})"
            )
        elif not lines:
            problems.append(
                f"stale allowlist entry for {name}: no '{NEEDLE}' hit left; drop the entry ({reason})"
            )
    return problems


def parse_root(argv):
    """The repository root from `--root <path>`, or the script's own repo.

    Pure so the self-test can cover both branches without a git checkout. A
    bare `--root` with no following path is a usage error: the caller named a
    tree explicitly, and silently scanning the script's own checkout instead
    would repeat the wrong-tree failure mode the flag exists to prevent.
    """
    for index, argument in enumerate(argv):
        if argument == "--root":
            if index + 1 < len(argv):
                return pathlib.Path(argv[index + 1]).resolve()
            raise SystemExit("usage: --root <repository> (a path must follow --root)")
    return pathlib.Path(__file__).resolve().parents[1]


def main(argv=None):
    arguments = argv if argv is not None else sys.argv[1:]
    if "--self-test" in arguments:
        unittest.main(argv=[pathlib.Path(sys.argv[0]).name])
        return 0
    root = parse_root(arguments)
    hits_by_file = {name: hit_lines(root / name) for name in tracked_files(root)}
    problems = errors(hits_by_file)
    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    if problems:
        print(
            f"{len(problems)} panel protocol-route problem(s); "
            f"the panel must use site routes only",
            file=sys.stderr,
        )
        return 1
    exempt = [name for name in sorted(ALLOWLIST) if (root / name).is_file()]
    if exempt:
        print(
            "panel protocol routes: clean; known exempt file(s) under allowlist: "
            + ", ".join(exempt)
        )
    else:
        print("panel protocol routes: clean; allowlist is empty")
    return 0


class Errors(unittest.TestCase):
    def test_hit_outside_the_allowlist_fails_with_file_and_line(self):
        (error,) = errors(
            {"frontend-panel/src/pages/a.tsx": [1]}, allowlist={}
        )
        self.assertTrue(error.startswith("frontend-panel/src/pages/a.tsx:1:"), error)

    def test_allowlisted_hit_passes(self):
        self.assertEqual(
            errors(
                {"frontend-panel/src/services/api.generated.ts": [2512]},
                allowlist={"frontend-panel/src/services/api.generated.ts": "generated"},
            ),
            [],
        )

    def test_stale_entry_when_the_file_has_no_hit_left(self):
        (error,) = errors(
            {"frontend-panel/src/stores/b.test.ts": []},
            allowlist={"frontend-panel/src/stores/b.test.ts": "old fixture"},
        )
        self.assertIn("stale allowlist entry for frontend-panel/src/stores/b.test.ts", error)
        self.assertIn("drop the entry", error)

    def test_stale_entry_when_the_file_is_gone(self):
        (error,) = errors({}, allowlist={"frontend-panel/src/gone.ts": "known fixture"})
        self.assertIn("stale allowlist entry for frontend-panel/src/gone.ts", error)

    def test_hits_are_reported_per_line(self):
        reported = errors(
            {"frontend-panel/src/pages/c.ts": [1, 3]}, allowlist={}
        )
        self.assertEqual([problem.split(":")[1] for problem in reported], ["1", "3"])

    def test_line_content_is_the_operating_mode_of_main(self):
        # The real scan path: splitlines numbering matches the file:line the
        # guard reports. Exercises hit_lines against a temp file so the
        # string scan itself stays covered by the self-test.
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "d.tsx"
            path.write_text(
                "const a = 'api/yggdrasil';\nconst ok = 1;\nconst b = 'api/yggdrasil';\n",
                encoding="utf-8",
            )
            self.assertEqual(hit_lines(path), [1, 3])

    def test_root_argument_selects_the_given_repository(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(parse_root(["--root", tmp]), pathlib.Path(tmp).resolve())

    def test_root_defaults_to_the_script_repository(self):
        self.assertEqual(parse_root([]), pathlib.Path(__file__).resolve().parents[1])

    def test_a_bare_root_without_a_path_is_a_usage_error(self):
        with self.assertRaises(SystemExit) as caught:
            parse_root(["--root"])
        self.assertNotEqual(caught.exception.code, 0)
        self.assertIn("--root", str(caught.exception.code))


if __name__ == "__main__":
    sys.exit(main())
