#!/usr/bin/env python3
"""Reject imports/calls of asset deletion primitives outside their owner."""

import pathlib
import re
import sys
import unittest

ALLOWED = {
    "src/db/repository/minecraft_texture_repo.rs",
    "src/services/texture/asset/deletion.rs",
}
# Match the identifier itself, not path or line layout: grouped imports,
# renaming with `as`, and multiline paths retain this token at the import.
DESTRUCTIVE = re.compile(r"\bdelete_by_id_admin\b")
COMMENTS_AND_STRINGS = re.compile(
    r'//[^\n]*|/\*.*?\*/|r(?P<hashes>#{0,255})".*?"(?P=hashes)|"(?:\\.|[^"\\])*"',
    re.DOTALL,
)


def forbidden(source):
    return bool(DESTRUCTIVE.search(COMMENTS_AND_STRINGS.sub(" ", source)))


class GatewayTests(unittest.TestCase):
    def test_import_and_call_forms(self):
        for source in [
            "minecraft_texture_repo::delete_by_id_admin(db, id).await",
            "use crate::db::repository::minecraft_texture_repo::{delete_by_id_admin};",
            "use crate::db::repository::minecraft_texture_repo::\n delete_by_id_admin;",
            "use crate::db::repository::minecraft_texture_repo::{delete_by_id_admin as remove};",
            "use crate::db::repository::minecraft_texture_repo::delete_by_id_admin as remove;",
        ]:
            with self.subTest(source=source):
                self.assertTrue(forbidden(source))

    def test_comments_strings_and_other_domains(self):
        for source in [
            "// delete_by_id_admin\nlet safe = 1;",
            'let description = "delete_by_id_admin";',
            'let raw = r##"delete_by_id_admin"##;',
            "user_repo::delete_by_id(db, id).await",
        ]:
            self.assertFalse(forbidden(source))


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        unittest.main(argv=[sys.argv[0]])
    else:
        root = pathlib.Path(__file__).resolve().parents[1]
        violations = [
            path.relative_to(root).as_posix()
            for path in (root / "src").rglob("*.rs")
            if path.relative_to(root).as_posix() not in ALLOWED
            and forbidden(path.read_text())
        ]
        if violations:
            sys.exit("Texture deletion bypasses asset/deletion.rs:\n" + "\n".join(violations))
