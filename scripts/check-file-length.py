#!/usr/bin/env python3
"""Limit every tracked Rust file to 1000 lines, counting the whole file.

A long file is hard to review, and clippy has no per-file limit (`too_many_lines` counts per
function), so the rule is a CI guard. Once a source file goes over the limit, its inline
`#[cfg(test)] mod tests` moves to a sibling test file; production code over the limit on its
own is split into private submodules by responsibility, re-exported from the parent so public
paths stay; an integration test file is split into submodules of the same target (`tests/foo.rs`
declares `#[path = "foo/group.rs"] mod group;`: a test target's root resolves `mod group;` next
to itself, not in `tests/foo/`).

Every file over the limit fails, except the files in BASELINE: the known offenders named with
their tracking issue, removed one by one as their splits land. A baseline entry whose file is
at or under the limit is stale and fails the guard, so the baseline only shrinks.

    python3 scripts/check-file-length.py [--root <repository>] [--self-test]
"""

import pathlib
import subprocess
import sys
import unittest

LIMIT = 1000
HOW = "split it"

# Known offenders at guard-introduction time (internal review 2026-12-20). Each entry names
# the tracking issue that removes it; the entry goes away with the split that fixes the file.
BASELINE = {
    # Exempt (decided in #246): a frozen released migration entry (beta.3). One frozen module
    # per Migration impl is the convention; splitting shipped history aids nothing.
    "crates/aster_yggdrasil_migration/src/m20260606_000001_foundation_schema.rs": (
        "1234 lines; frozen released migration entry, exempted with rationale in #246"
    ),
}


def line_count(text):
    """The lines in a file as an editor numbers them: each LF ends one, and a last line
    without a final LF counts too. Other characters `str.splitlines` would split at (form
    feed, NEL, ...) can sit inside a Rust literal and start no line."""
    return text.count("\n") + (1 if text and not text.endswith("\n") else 0)


def tracked_lengths(root):
    """Every tracked `.rs` file and its line count."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", "*.rs"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    return {
        name: line_count((root / name).read_text(encoding="utf-8", errors="replace"))
        for name in sorted(filter(None, listed))
        if (root / name).is_file()
    }


def errors(lengths, baseline=BASELINE):
    """One error per problem: a file over the limit without a baseline entry, or a stale
    baseline entry (the file is gone, or back at or under the limit)."""
    problems = []
    for name, lines in sorted(lengths.items()):
        if lines > LIMIT and name not in baseline:
            problems.append(f"{name}: {lines} lines, over the {LIMIT}-line limit; {HOW}")
    for name, reason in sorted(baseline.items()):
        lines = lengths.get(name)
        if lines is None:
            problems.append(f"stale baseline entry for {name}: the file is gone; drop the entry ({reason})")
        elif lines <= LIMIT:
            problems.append(
                f"stale baseline entry for {name}: {lines} lines, within the {LIMIT}-line limit; "
                f"drop the entry ({reason})"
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
    lengths = tracked_lengths(root)
    problems = errors(lengths)
    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    if problems:
        print(
            f"{len(problems)} file length problem(s); the limit is {LIMIT} lines",
            file=sys.stderr,
        )
        return 1
    offenders = [name for name, lines in lengths.items() if lines > LIMIT]
    if offenders:
        print(
            f"file length: {len(offenders)} known offender(s) under baseline: "
            + ", ".join(sorted(offenders))
        )
    else:
        print(f"file length: every tracked Rust file within {LIMIT} lines")
    return 0


class LineCount(unittest.TestCase):
    def test_empty_file_has_zero_lines(self):
        self.assertEqual(line_count(""), 0)

    def test_final_newline_does_not_start_a_line(self):
        self.assertEqual(line_count("a\n"), 1)
        self.assertEqual(line_count("a\nb\n"), 2)

    def test_missing_final_newline_still_counts(self):
        self.assertEqual(line_count("a"), 1)
        self.assertEqual(line_count("a\nb"), 2)

    def test_split_characters_inside_a_literal_start_no_line(self):
        # Form feed, NEL and the Unicode line/paragraph separators sit inside a Rust
        # string literal; an editor counts none of them as a line break.
        self.assertEqual(line_count('let s = "a\x0cb\x85c d";\n'), 1)


class Errors(unittest.TestCase):
    def test_file_at_the_limit_passes_and_one_line_more_fails(self):
        self.assertEqual(errors({"a.rs": LIMIT}, baseline={}), [])
        (error,) = errors({"a.rs": LIMIT + 1}, baseline={})
        self.assertTrue(error.startswith(f"a.rs: {LIMIT + 1} lines, over the {LIMIT}-line limit"))

    def test_baseline_entry_covers_the_known_offender(self):
        name = "tests/test_yggdrasil.rs"
        self.assertEqual(errors({name: 9413}, {name: "known offender (#246)"}), [])

    def test_baseline_does_not_cover_another_offender(self):
        lengths = {"tests/other.rs": LIMIT + 1, "tests/test_yggdrasil.rs": 9413}
        problems = errors(lengths, baseline={"tests/test_yggdrasil.rs": "known (#246)"})
        self.assertEqual([p for p in problems if "tests/other.rs" in p], problems)

    def test_stale_baseline_entry_when_the_file_shrunk(self):
        name = "tests/split.rs"
        (error,) = errors({name: LIMIT}, {name: "known (#246)"})
        self.assertIn(f"stale baseline entry for {name}", error)
        self.assertIn("drop the entry", error)

    def test_stale_baseline_entry_when_the_file_is_gone(self):
        (error,) = errors({}, {"tests/gone.rs": "known (#246)"})
        self.assertIn("stale baseline entry for tests/gone.rs", error)


class Root(unittest.TestCase):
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
