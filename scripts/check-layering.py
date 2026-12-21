#!/usr/bin/env python3
"""Enforce the AGENTS.md layering directions on `crate::` references under src/.

The directions (AGENTS.md "项目结构"):

* `src/db/**` must not reference `crate::runtime`                 [db-runtime]
* `src/config/**` must not reference `crate::services`            [config-services]
* `src/api/**` must not reference `crate::db`                     [api-db]
* `src/api/**` must not reference the `sea_orm` crate             [api-sea-orm]
* `src/services/**` may reference `crate::api` only as
  `crate::api::error_code`                                        [services-api]

A grouped `use crate::api::{...}` from services is a services-api violation: split it so the
import names error_code directly. Aliasing or re-exporting a forbidden path can evade a
lexical check; code review remains the last line of defense.

The api-sea-orm rule is lexical over the crate name, not a `crate::` path: api handlers must
reach the database through services, so any mention of `sea_orm` in `src/api/**` code (a use,
a path, a trait bound) means a direct SeaORM dependency. Comments and string literals are
ignored (the lexer blanks them); legitimate names that merely contain "Entity" or similar
(`AuditEntityType`, `TaskKind`) never name the crate and cannot trigger it. The rule does not
try to detect builder chains (`.find()`/`.filter()`) or aliases of the crate: an api handler
cannot use SeaORM without naming it, and chasing contrived bypasses is review's job.

Declared exemptions (each list only shrinks: a stale entry fails the guard):

* BASELINE — production offenders named with their tracking issue; the entry goes away with
  the change that fixes the file.
* TEST_RUNTIME_ALLOW — files whose `#[cfg(test)]` modules read runtime test support
  (fixtures need the runtime state). The exemption covers test modules only: a production
  db-runtime reference in a listed file still fails.

    python3 scripts/check-layering.py [--root <repository>] [--self-test]
"""

import bisect
import pathlib
import re
import subprocess
import sys
import unittest

ROOT_DIR_NAMES = ("src",)

# Production offenders at guard-introduction time. Each entry names the tracking issue that
# removes it; the entry goes away with the change that fixes the file. Empty when every
# direction already holds.
BASELINE = {}

# Files whose `#[cfg(test)]` modules read runtime test support (connect_in_memory,
# setup_state, secret_keys, system_clock): fixtures legitimately need the runtime state.
TEST_RUNTIME_ALLOW = {
    "src/db/texture_search.rs": "cfg(test) fixture connects through runtime test support",
    "src/db/runtime.rs": "cfg(test) migration fixtures read the runtime clock and secret keys",
    "src/db/repository/minecraft_texture_repo/tests.rs": "cfg(test) fixtures build runtime AppState",
    "src/db/repository/minecraft_profile_texture_repo.rs": "cfg(test) fixtures build runtime AppState",
}

RAW_STRING_START = re.compile(r'(?:br|cr|r)(#*)"')
QUOTED_STRING_START = re.compile(r'(?:b|c)?"')


def _skip_block_comment(source, index):
    """Return the index after a (possibly nested) block comment at `index`."""
    depth = 0
    length = len(source)
    while index < length:
        if source.startswith("/*", index):
            depth += 1
            index += 2
        elif source.startswith("*/", index):
            depth -= 1
            index += 2
            if depth == 0:
                return index
        else:
            index += 1
    return length


def _skip_quoted(source, index, quote):
    """Return the index after a quoted literal whose opening quote is at `index`."""
    index += 1
    length = len(source)
    while index < length:
        ch = source[index]
        if ch == "\\":
            index += 2
        elif ch == quote:
            return index + 1
        else:
            index += 1
    return length


def _char_literal_end(source, index):
    """Return the end of a char literal whose opening quote is at `index`, or None for a
    lifetime or loop label (they share the opening quote with char literals)."""
    if index + 1 >= len(source):
        return None
    if source[index + 1] == "\\":
        return _skip_quoted(source, index, "'")
    if index + 2 < len(source) and source[index + 2] == "'":
        return index + 3
    return None


def lex(source):
    """Rust source with comments, string literals and char literals replaced by spaces of
    the same length, so offsets in the lexed text map back onto the original lines."""
    out = []
    index = 0
    length = len(source)
    while index < length:
        ch = source[index]
        prev_is_ident = index > 0 and (source[index - 1].isalnum() or source[index - 1] == "_")
        consumed = None
        if source.startswith("//", index):
            end = source.find("\n", index)
            consumed = (length if end == -1 else end) - index
        elif source.startswith("/*", index):
            consumed = _skip_block_comment(source, index) - index
        elif not prev_is_ident:
            raw = RAW_STRING_START.match(source, index)
            if raw:
                terminator = '"' + raw.group(1)
                end = source.find(terminator, raw.end())
                consumed = ((length if end == -1 else end + len(terminator)) - index) if end != -1 else length - index
                # An unterminated raw string swallows the rest of the file.
            else:
                quoted = QUOTED_STRING_START.match(source, index)
                if quoted:
                    consumed = _skip_quoted(source, quoted.end() - 1, '"') - index
                elif source.startswith("b'", index):
                    end = _char_literal_end(source, index + 1)
                    if end is not None:
                        consumed = end - index
                elif ch == "'":
                    end = _char_literal_end(source, index)
                    if end is not None:
                        consumed = end - index
        if consumed is None:
            out.append(ch)
            index += 1
        else:
            out.append(" " * consumed)
            index += consumed
    return "".join(out)


def line_starts(text):
    """The offset at which each line starts, for offset-to-line conversion."""
    starts = [0]
    for match in re.finditer("\n", text):
        starts.append(match.end())
    return starts


def line_of(starts, offset):
    """The 1-based line number containing `offset`."""
    return bisect.bisect_right(starts, offset)


def test_module_spans(code):
    """The (start, end) spans of `#[cfg(test)]`-annotated modules, by brace matching on
    already-lexed code (comments and literals cannot hide a brace)."""
    spans = []
    for attribute in re.finditer(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]", code):
        declaration = re.compile(r"\bmod\s+[A-Za-z_][A-Za-z0-9_]*\s*").search(code, attribute.end())
        if not declaration:
            continue
        brace = code.find("{", declaration.end())
        if brace == -1 or brace - declaration.end() > 64:
            continue
        depth = 0
        index = brace
        while index < len(code):
            if code[index] == "{":
                depth += 1
            elif code[index] == "}":
                depth -= 1
                if depth == 0:
                    break
            index += 1
        spans.append((attribute.start(), min(index + 1, len(code))))
    return spans


def _in_spans(spans, offset):
    return any(start <= offset < end for start, end in spans)


CRATE_PATH = re.compile(r"\bcrate::([A-Za-z_][A-Za-z0-9_]*)")


def violations_in(code, name, denied):
    """The (offset, detail) of every `crate::` reference the rule rejects.

    A reference to `crate::<path>` counts when path is in denied_paths — except
    services-api, which is expressed as a lookahead instead: from services, `crate::api` is
    legal only when `::error_code` follows.
    """
    found = []
    if name == "services-api":
        for match in CRATE_PATH.finditer(code):
            if match.group(1) != "api":
                continue
            rest = code[match.end() :]
            rest = rest.lstrip()
            if rest.startswith("::"):
                after = rest[2:].lstrip()
                if after.startswith("error_code"):
                    continue
            found.append((match.start(), "only crate::api::error_code may cross from services"))
        return found
    for path in denied:
        pattern = re.compile(r"\bcrate::" + re.escape(path) + r"\b")
        for match in pattern.finditer(code):
            found.append((match.start(), f"crate::{path}"))
    return found


RULES = {
    "db-runtime": ("db", ("runtime",)),
    "config-services": ("config", ("services",)),
    "api-db": ("api", ("db",)),
    "services-api": ("services", ("api",)),
}

# External-crate rules: (directory, forbidden crate names). Unlike RULES these are not
# `crate::` paths — an external crate is named directly (`use sea_orm::…`), so the lexical
# check matches the crate name anywhere in lexed code.
FORBIDDEN_EXTERNAL_CRATES = {
    "api-sea-orm": ("api", ("sea_orm",)),
}


def external_crate_violations(code, crates):
    """The (offset, detail) of every mention of a forbidden external crate."""
    found = []
    for crate in crates:
        pattern = re.compile(r"\b" + re.escape(crate) + r"\b")
        for match in pattern.finditer(code):
            found.append((match.start(), f"the {crate} crate"))
    return found


def scan_file(relative, source, baseline=BASELINE, test_allow=TEST_RUNTIME_ALLOW):
    """The problems for one file: every rule violation not covered by the declared
    exemptions, plus stale exemption entries (they fail so the lists only shrink)."""
    code = lex(source)
    starts = line_starts(source)
    test_spans = test_module_spans(code)
    problems = []
    seen_rules = set()

    directory = relative.split("/")[1] if relative.startswith("src/") else None
    if directory is not None:
        for name, (rule_dir, denied) in RULES.items():
            if directory != rule_dir:
                continue
            for offset, detail in violations_in(code, name, denied):
                seen_rules.add(name)
                if name == "db-runtime" and _in_spans(test_spans, offset):
                    if relative in test_allow:
                        continue  # test-only, declared in TEST_RUNTIME_ALLOW
                    detail += (
                        " (test module: declare the file in TEST_RUNTIME_ALLOW"
                        " or inline the fixture)"
                    )
                if (relative, name) in baseline:
                    continue
                problems.append(
                    f"{relative}:{line_of(starts, offset)}: {name} violation: {detail}"
                )
        for name, (rule_dir, crates) in FORBIDDEN_EXTERNAL_CRATES.items():
            if directory != rule_dir:
                continue
            for offset, detail in external_crate_violations(code, crates):
                seen_rules.add(name)
                problems.append(
                    f"{relative}:{line_of(starts, offset)}: {name} violation: {detail}"
                )

    if relative.startswith("src/db/") and "db-runtime" not in seen_rules:
        if relative in test_allow:
            problems.append(
                f"stale TEST_RUNTIME_ALLOW entry for {relative}: no cfg(test) runtime reference; drop it"
            )
    if (relative, "services-api") in baseline and "services-api" not in seen_rules:
        problems.append(
            f"stale BASELINE entry for {relative}: the services-api violation is gone; drop it"
        )
    return problems


def tracked_sources(root):
    """Every tracked `.rs` file under src/ and its text."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", "src/", "*.rs"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    for name in sorted(filter(None, listed)):
        path = root / name
        if name.startswith("src/") and name.endswith(".rs") and path.is_file():
            yield name, path.read_text(encoding="utf-8", errors="replace")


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
    problems = []
    for relative, source in tracked_sources(root):
        problems.extend(scan_file(relative, source))
    for relative, reason in TEST_RUNTIME_ALLOW.items():
        if not (root / relative).is_file():
            problems.append(f"stale TEST_RUNTIME_ALLOW entry for {relative}: the file is gone; drop it ({reason})")
    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    if problems:
        print(f"{len(problems)} layering problem(s)", file=sys.stderr)
        return 1
    print("layering: every direction holds")
    return 0


class Lexer(unittest.TestCase):
    def test_lexed_text_preserves_offsets(self):
        source = "a /* c\nb */ \"x\\\"y\" 'z' r#\"raw\"#\ncrate::db\n"
        code = lex(source)
        self.assertEqual(len(code), len(source))
        self.assertIn("crate::db", code)
        self.assertNotIn('"x', code)
        self.assertNotIn("/* c", code)

    def test_lifetime_is_not_a_char_literal(self):
        self.assertEqual(lex("fn f<'a>(x: &'a u8) -> char { 'c' }"), lex("fn f<'a>(x: &'a u8) -> char {     }"))

    def test_string_contents_do_not_create_references(self):
        code = lex('let s = "crate::db"; // crate::db\n')
        self.assertNotIn("crate::db", code)


class ServicesApi(unittest.TestCase):
    def test_error_code_import_passes(self):
        self.assertEqual(scan_file("src/services/x.rs", "use crate::api::error_code::AsterErrorCode;\n"), [])

    def test_error_code_group_passes(self):
        self.assertEqual(scan_file("src/services/x.rs", "use crate::api::error_code::{A, B};\n"), [])

    def test_dto_import_is_reported(self):
        problems = scan_file("src/services/other.rs", "use crate::api::dto::validation::f;\n")
        self.assertEqual(len(problems), 1)
        self.assertIn("services-api violation", problems[0])

    def test_grouped_import_is_reported(self):
        problems = scan_file("src/services/x.rs", "use crate::api::{error_code, dto};\n")
        self.assertEqual(len(problems), 1)
        self.assertIn("only crate::api::error_code", problems[0])

    def test_baseline_covers_the_known_offender_and_reports_stale_when_fixed(self):
        offender = "src/services/covered.rs"
        baseline = {(offender, "services-api"): "known offender (#247)"}
        source = "fn f() { crate::api::dto::validation::validate(uuid); }\n"
        self.assertEqual(scan_file(offender, source, baseline=baseline), [])
        clean = scan_file(offender, "fn g() { crate::api::error_code::AsterErrorCode::X; }\n", baseline=baseline)
        self.assertEqual([p for p in clean if "stale BASELINE entry" in p], clean)

    def test_rule_only_applies_to_services(self):
        self.assertEqual(scan_file("src/api/routes/x.rs", "use crate::api::dto::Thing;\n"), [])


class ApiSeaOrm(unittest.TestCase):
    def test_sea_orm_use_in_api_is_reported(self):
        problems = scan_file("src/api/routes/x.rs", "use sea_orm::EntityTrait;\n")
        self.assertEqual(len(problems), 1)
        self.assertIn("api-sea-orm violation", problems[0])

    def test_sea_orm_path_reference_in_api_is_reported(self):
        problems = scan_file(
            "src/api/dto/x.rs", "fn f() -> Option<sea_orm::Value> { None }\n"
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("api-sea-orm violation", problems[0])

    def test_rule_only_applies_to_api(self):
        source = "use sea_orm::EntityTrait;\n"
        self.assertEqual(scan_file("src/services/yggdrasil/x.rs", source), [])
        self.assertEqual(scan_file("src/db/repository/x.rs", source), [])

    def test_comments_and_strings_do_not_trigger(self):
        source = '// sea_orm::EntityTrait mention\nfn f() { let s = "sea_orm"; }\n'
        self.assertEqual(scan_file("src/api/routes/x.rs", source), [])

    def test_entity_named_types_do_not_trigger(self):
        source = (
            "use crate::services::AuditEntityType;\n"
            "fn f(t: AuditEntityType) { let n = t.len(); }\n"
        )
        self.assertEqual(scan_file("src/api/routes/x.rs", source), [])


class DbRuntime(unittest.TestCase):
    def test_production_reference_fails_even_when_test_allow_listed(self):
        source = "use crate::runtime::AppState;\n\n#[cfg(test)]\nmod t {\n    fn f() {}\n}\n"
        problems = scan_file("src/db/texture_search.rs", source)
        self.assertEqual(len(problems), 1)
        self.assertIn("db-runtime violation", problems[0])

    def test_test_module_reference_is_exempt_when_listed(self):
        source = "#[cfg(test)]\nmod t {\n    use crate::runtime::test_support::connect_in_memory;\n}\n"
        self.assertEqual(scan_file("src/db/texture_search.rs", source), [])

    def test_test_module_reference_fails_when_not_listed(self):
        source = "#[cfg(test)]\nmod t {\n    use crate::runtime::test_support::connect_in_memory;\n}\n"
        problems = scan_file("src/db/other.rs", source)
        self.assertEqual(len(problems), 1)
        self.assertIn("db-runtime violation", problems[0])

    def test_stale_test_allow_entry_fails(self):
        problems = scan_file("src/db/runtime.rs", "fn f() {}\n")
        self.assertEqual([p for p in problems if "stale TEST_RUNTIME_ALLOW" in p], problems)

    def test_rules_apply_only_to_their_directory(self):
        self.assertEqual(scan_file("src/api/routes/x.rs", "use crate::runtime::AppState;\n"), [])


class DirectionRules(unittest.TestCase):
    """The two remaining one-way bans (#255): a violating reference is reported
    inside its own directory, and the same reference is legal elsewhere."""

    def test_config_cannot_reach_services(self):
        problems = scan_file(
            "src/config/site_url.rs", "use crate::services::user::account::AccountUser;\n"
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("config-services violation", problems[0])

    def test_config_rule_only_applies_to_config(self):
        self.assertEqual(
            scan_file("src/api/routes/x.rs", "use crate::services::user::account::AccountUser;\n"),
            [],
        )

    def test_api_cannot_reach_db(self):
        problems = scan_file(
            "src/api/dto/mod.rs", "use crate::db::repository::texture_blob_repo;\n"
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("api-db violation", problems[0])

    def test_api_rule_only_applies_to_api(self):
        self.assertEqual(
            scan_file("src/services/mod.rs", "use crate::db::repository::texture_blob_repo;\n"),
            [],
        )


class TestSpans(unittest.TestCase):
    def test_cfg_test_module_is_found_by_brace_matching(self):
        code = lex("#[cfg(test)]\nmod tests {\n    fn f() { let x = '}'; }\n}\nfn after() {}\n")
        spans = test_module_spans(code)
        self.assertEqual(len(spans), 1)
        start, end = spans[0]
        self.assertIn("fn f", code[start:end])
        self.assertNotIn("fn after", code[start:end])

    def test_attribute_without_a_module_finds_nothing(self):
        self.assertEqual(test_module_spans(lex("#[cfg(test)]\nfn f() {}\n")), [])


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
