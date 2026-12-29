#!/usr/bin/env python3
"""Keep hardcoded colors out of the panel frontend's Tailwind classes.

The panel has one theme system: semantic tokens declared in
`frontend-panel/src/index.css` (light + dark, following the
`frontend-uiux-guidelines.md` palette). Three class shapes bypass it:

1. arbitrary color values: `bg-[#102118]`, `text-[#fff]`,
   `shadow-[...rgba(...)]`, `[caret-color:#102118]`, ... — any Tailwind
   arbitrary bracket value that carries a literal hex/rgb/hsl/oklch color;
2. raw Tailwind palette utilities (`text-slate-700`, `bg-amber-500/10`,
   `text-emerald-700`, ...) — the pre-redesign palette that collides with the
   semantic brand/status tokens;
3. raw `white` / `black` color utilities (`bg-white`, `border-white/10`,
   `text-black`, `shadow-black/25`, ...) — fixed colors that do not follow the
   light/dark theme tokens.

The scan covers every tracked `.ts`/`.tsx` file under `frontend-panel/src/`
(except the generated OpenAPI SDK, which carries no styles). Every file's
current match count is compared with a shrink-only BASELINE table:

- a file with more matches than its baseline (or no baseline entry) fails;
- a baseline entry that is stale (file gone, or count no longer equals the
  entry) fails so the ratchet can only move down; lower or drop it in the
  same change that removes the matches.

The guard states its scope honestly: it is a lexical scan of TS/TSX source.
Colors computed dynamically (`"text-" + color`) or declared in a non-source
file are not caught; code review remains the last line of defense.

    python3 scripts/check-frontend-design-tokens.py [--root <repository>] [--self-test]
"""

import pathlib
import re
import subprocess
import sys
import unittest

SCAN_ROOT = "frontend-panel/src"
GENERATED_SDK = "frontend-panel/src/services/api.generated.ts"

# Any Tailwind arbitrary bracket value carrying a literal color.
ARBITRARY_COLOR = re.compile(
    r"\[[^\]]*(?:#[0-9a-fA-F]{3,8}\b|rgba?\(\s*\d|hsla?\(\s*\d|\boklch\(\s*[\d.]|\boklab\(\s*[\d.])[^\]]*\]"
)
# Raw Tailwind palette utilities (old palette colors, not semantic tokens).
RAW_PALETTE = re.compile(
    r"\b(?:bg|text|border|ring|from|via|to|fill|stroke|caret|outline|decoration|"
    r"shadow|accent|divide|placeholder|selection)-"
    r"(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|"
    r"teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}(?:/\d+)?\b"
)
# Raw fixed white/black utilities bypass the theme's semantic surface/foreground.
RAW_FIXED = re.compile(
    r"(?<![\w-])(?:bg|text|border|ring|from|via|to|fill|stroke|caret|outline|decoration|"
    r"shadow|accent|divide|placeholder|selection)-(?:white|black)(?:/\d+)?\b"
)
PATTERNS = (
    ("arbitrary literal color", ARBITRARY_COLOR),
    ("raw palette utility", RAW_PALETTE),
    ("raw fixed color utility", RAW_FIXED),
)

# Shrink-only baseline: repo-relative file -> number of matches. Seeded at guard
# introduction time (2026-12-29; 127 matches across 44 files after the shell and
# account overview pass), then expanded the same day to cover every raw Tailwind
# palette scale plus raw white/black utilities (176 matches across 57 files).
# These are legacy debt from the green-era design and the admin/public/auth
# surfaces scheduled for later passes; the account workspace and shell refactor
# removes its entries. Never raise an entry after this expansion.
BASELINE = {
    "frontend-panel/src/components/admin/admin-overview-page/OverviewTrendChartContent.tsx": 5,
    "frontend-panel/src/components/admin/admin-tasks-page/AdminTaskTable.tsx": 6,
    "frontend-panel/src/components/admin/admin-users-page/OperatorScopeSelector.tsx": 4,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailAccountSection.tsx": 1,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailBanSection.tsx": 9,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailFooterActions.tsx": 1,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailMinecraftSection.tsx": 2,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailPanel.tsx": 2,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailSecuritySection.tsx": 3,
    "frontend-panel/src/components/admin/admin-users-page/UserDetailSidebar.tsx": 2,
    "frontend-panel/src/components/admin/admin-users-page/UserDialog.tsx": 1,
    "frontend-panel/src/components/admin/admin-users-page/UserInvitationsTable.tsx": 3,
    "frontend-panel/src/components/admin/admin-users-page/UsersTable.tsx": 5,
    "frontend-panel/src/components/auth/InitEntryFooter.tsx": 5,
    "frontend-panel/src/components/auth/InitFormCard.tsx": 3,
    "frontend-panel/src/components/auth/InitHero.tsx": 4,
    "frontend-panel/src/components/auth/PasswordStrengthMeter.test.tsx": 13,
    "frontend-panel/src/components/auth/PasswordStrengthMeter.tsx": 8,
    "frontend-panel/src/components/common/AuthUserMenu.tsx": 1,
    "frontend-panel/src/components/common/LanguageMenu.tsx": 1,
    "frontend-panel/src/components/common/SessionPlatformIcon.tsx": 14,
    "frontend-panel/src/components/common/StatusIndicator.tsx": 3,
    "frontend-panel/src/components/layout/AdminPageHeader.tsx": 1,
    "frontend-panel/src/components/layout/AdminSurface.tsx": 1,
    "frontend-panel/src/components/layout/ThemeToggleButton.tsx": 1,
    "frontend-panel/src/components/settings/LoginDevicesSection.tsx": 1,
    "frontend-panel/src/components/shell/ShellSidebar.tsx": 2,
    "frontend-panel/src/components/ui/dialog.tsx": 1,
    "frontend-panel/src/components/ui/popover.tsx": 1,
    "frontend-panel/src/components/ui/select.tsx": 1,
    "frontend-panel/src/components/yggdrasil/TextureLibraryTextureAvatar.tsx": 1,
    "frontend-panel/src/lib/audit.ts": 4,
    "frontend-panel/src/lib/tasks.ts": 4,
    "frontend-panel/src/pages/AccessReviewPage.tsx": 1,
    "frontend-panel/src/pages/ExternalAuthLinkPage.tsx": 3,
    "frontend-panel/src/pages/ForcePasswordChangePage.tsx": 1,
    "frontend-panel/src/pages/InvitePage.tsx": 3,
    "frontend-panel/src/pages/ResetPasswordPage.tsx": 3,
    "frontend-panel/src/pages/account/minecraft-profiles-page/profileListSection.tsx": 2,
    "frontend-panel/src/pages/account/texture-wardrobe-page/WardrobeTextureCard.tsx": 1,
    "frontend-panel/src/pages/account/texture-wardrobe-page/WardrobeTextureSummary.tsx": 1,
    "frontend-panel/src/pages/admin/AdminMinecraftProfilePage.tsx": 3,
    "frontend-panel/src/pages/admin/AdminOverviewPage.tsx": 16,
    "frontend-panel/src/pages/admin/AdminUserDetailPage.tsx": 2,
    "frontend-panel/src/pages/admin/admin-external-auth-page/ExternalAuthProviderFormPanels.tsx": 2,
    "frontend-panel/src/pages/admin/admin-external-auth-page/ExternalAuthProvidersTable.tsx": 1,
    "frontend-panel/src/pages/admin/admin-settings-page/SettingControls.tsx": 5,
    "frontend-panel/src/pages/admin/admin-settings-page/SettingsCategoryContent.tsx": 2,
    "frontend-panel/src/pages/admin/admin-settings-page/SettingsCategoryNav.tsx": 2,
    "frontend-panel/src/pages/admin/admin-settings-page/SettingsSaveBar.tsx": 1,
    "frontend-panel/src/pages/admin/admin-texture-library-textures-page/AdminTextureDetailContent.tsx": 2,
    "frontend-panel/src/pages/admin/admin-texture-library-textures-page/TextureReviewDialog.tsx": 1,
    "frontend-panel/src/pages/admin/admin-texture-library-textures-page/libraryTextureView.tsx": 1,
    "frontend-panel/src/pages/admin/admin-yggdrasil-forwarding-page/ForwardServerTable.tsx": 4,
    "frontend-panel/src/pages/auth/register-page/RegisterPage.test.tsx": 3,
    "frontend-panel/src/router/Loading.tsx": 1,
}

# Patterns that may legitimately appear in the generated SDK (none expected,
# but the file is excluded like in the protocol-route guard).
EXEMPT = {GENERATED_SDK}


def tracked_files(root):
    """Every tracked file under the scan root, as repo-relative POSIX paths."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", f"{SCAN_ROOT}"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    return sorted(
        name
        for name in filter(None, listed)
        if (root / name).is_file()
        and name.endswith((".ts", ".tsx"))
        and name not in EXEMPT
    )


def scan_text(text):
    """[(line_number, pattern_label, snippet)] for each matching line."""
    hits = []
    for number, line in enumerate(text.splitlines(), start=1):
        for label, pattern in PATTERNS:
            if pattern.search(line):
                hits.append((number, label, line.strip()[:160]))
    return hits


def scan_file(path):
    return scan_text(path.read_text(encoding="utf-8", errors="replace"))


def errors(hits_by_file, baseline=BASELINE):
    """Pure comparison: hits_by_file maps repo-relative path -> hit list."""
    problems = []
    for name, hits in sorted(hits_by_file.items()):
        if not hits:
            continue
        allowed = baseline.get(name, 0)
        if len(hits) > allowed:
            new_count = len(hits) - allowed
            for number, label, snippet in hits[: max(3, new_count)]:
                problems.append(
                    f"{name}:{number}: {label} bypasses theme tokens: {snippet}"
                )
            problems.append(
                f"{name}: {len(hits)} hardcoded color match(es), baseline allows {allowed}; "
                "use a semantic token from index.css instead"
            )
    for name, allowed in sorted(baseline.items()):
        hits = hits_by_file.get(name)
        if hits is None:
            problems.append(
                f"stale baseline entry for {name}: the file is gone; drop the entry"
            )
        elif len(hits) < allowed:
            hint = (
                "drop the entry"
                if len(hits) == 0
                else f"lower the entry to {len(hits)}"
            )
            problems.append(
                f"stale baseline entry for {name}: baseline is {allowed} but the file "
                f"now has {len(hits)} match(es); {hint}"
            )
    return problems


def parse_root(argv):
    """Repository root from `--root <path>`, or the script's own repo."""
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
    hits_by_file = {name: scan_file(root / name) for name in tracked_files(root)}
    problems = errors(hits_by_file)
    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    if problems:
        print(
            f"{len(problems)} design-token problem(s); use tokens from index.css",
            file=sys.stderr,
        )
        return 1
    remaining = sum(len(hits) for hits in hits_by_file.values())
    files = sum(1 for hits in hits_by_file.values() if hits)
    if remaining:
        print(
            f"panel design tokens: clean; {remaining} legacy match(es) in "
            f"{files} file(s) under shrink-only baseline"
        )
    else:
        print("panel design tokens: clean; baseline is empty")
    return 0


class Errors(unittest.TestCase):
    def test_new_violation_in_unlisted_file_fails(self):
        problems = errors(
            {"frontend-panel/src/pages/a.tsx": [(1, "arbitrary literal color", "x")]},
            baseline={},
        )
        self.assertTrue(
            problems[0].startswith("frontend-panel/src/pages/a.tsx:1:"), problems
        )
        self.assertTrue(any("baseline allows 0" in p for p in problems), problems)

    def test_file_within_baseline_count_passes(self):
        hits = [(1, "raw emerald utility", "x"), (2, "raw emerald utility", "y")]
        self.assertEqual(
            errors(
                {"frontend-panel/src/a.tsx": hits},
                baseline={"frontend-panel/src/a.tsx": 2},
            ),
            [],
        )

    def test_more_matches_than_baseline_fails(self):
        hits = [(n, "raw emerald utility", "x") for n in (1, 2, 3)]
        problems = errors(
            {"frontend-panel/src/a.tsx": hits},
            baseline={"frontend-panel/src/a.tsx": 2},
        )
        self.assertTrue(any("baseline allows 2" in p for p in problems), problems)

    def test_fewer_matches_than_baseline_fails_as_stale(self):
        problems = errors(
            {"frontend-panel/src/a.tsx": [(1, "raw emerald utility", "x")]},
            baseline={"frontend-panel/src/a.tsx": 2},
        )
        (problem,) = problems
        self.assertIn("lower the entry to 1", problem)

    def test_zero_matches_left_fails_as_stale_drop(self):
        problems = errors(
            {"frontend-panel/src/a.tsx": []},
            baseline={"frontend-panel/src/a.tsx": 1},
        )
        (problem,) = problems
        self.assertIn("drop the entry", problem)

    def test_missing_file_fails_as_stale(self):
        (problem,) = errors({}, baseline={"frontend-panel/src/gone.ts": 1})
        self.assertIn("the file is gone", problem)

    def test_clean_tree_passes(self):
        self.assertEqual(errors({"frontend-panel/src/a.tsx": []}, baseline={}), [])

    def test_scanner_flags_arbitrary_literal_colors_but_not_tokens(self):
        hits = scan_text(
            'const bad = "bg-[#102118] text-[rgb(1,2,3)] shadow-[0_0_2px_rgba(0,0,0,0.2)]";\n'
            'const ok = "bg-card text-foreground bg-[linear-gradient(90deg,var(--card),transparent)]";\n'
            'const prop = "[caret-color:#102118]";\n'
        )
        self.assertEqual([hit[0] for hit in hits], [1, 3])

    def test_scanner_flags_raw_emerald_utilities(self):
        hits = scan_text(
            'const bad = "text-emerald-700 dark:bg-emerald-400/12";\n'
            'const ok = "text-primary bg-primary-soft text-destructive";\n'
        )
        self.assertEqual([hit[0] for hit in hits], [1])

    def test_scanner_uses_line_numbers_of_the_real_file_path(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "d.tsx"
            path.write_text(
                "const a = 'border-[#fff]';\nconst ok = 1;\nconst b = 'text-emerald-500';\n",
                encoding="utf-8",
            )
            self.assertEqual([hit[0] for hit in scan_file(path)], [1, 3])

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
