#!/usr/bin/env python3
"""Reject texture asset deletions outside the deletion gateway.

Two kinds of deletion are guarded:

* the repository primitive `delete_by_id_admin`, which also releases the blob
  reference, matched by identifier so grouped or renamed imports are caught;
* direct SeaORM deletes of the asset entity (`MinecraftTexture::delete*`,
  `minecraft_texture::Entity::delete*`) and raw `DELETE FROM
  minecraft_textures` SQL, which would drop the row without releasing its blob
  reference.

Aliasing the entity under another name evades a lexical check; code review
remains the last line of defense.
"""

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
ENTITY_DELETE = re.compile(
    r"(?:\bMinecraftTexture|\bminecraft_texture\s*::\s*Entity)\s*::\s*delete(?:_by_id|_many)?\b"
)
RAW_SQL_DELETE = re.compile(r"(?i)\bdelete\s+from\s+[`\"]?minecraft_textures\b")
# Test fixtures that deliberately reproduce a half-finished deletion (a worker
# paused between the gateway's statements) may delete the entity directly.
ENTITY_DELETE_TEST_FIXTURES = {
    "src/services/texture/asset/lifecycle_tests.rs",
}
RAW_STRING_START = re.compile(r'(?:br|cr|r)(#*)"')
QUOTED_STRING_START = re.compile(r'(?:b|c)?"')


def _is_ident_char(ch):
    return ch.isalnum() or ch == "_"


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
    """Return the end of a char literal at `index`, or None for a lifetime/label.

    `index` points at the opening `'`. Rust lifetimes (`'a`, `'static`) and
    loop labels share the opening quote with char literals; a char literal
    is either an escape (`'\\''`, `'\\\\'`, `'\\u{1F600}'`) or exactly one
    character followed by a closing quote.
    """
    if index + 1 >= len(source):
        return None
    if source[index + 1] == "\\":
        return _skip_quoted(source, index, "'")
    if index + 2 < len(source) and source[index + 2] == "'":
        return index + 3
    return None


def strip_comments_and_literals(source):
    """Replace comments, string literals and char literals with spaces."""
    out = []
    index = 0
    length = len(source)
    while index < length:
        ch = source[index]
        prev_is_ident = index > 0 and _is_ident_char(source[index - 1])
        if source.startswith("//", index):
            end = source.find("\n", index)
            index = length if end == -1 else end
            out.append(" ")
            continue
        if source.startswith("/*", index):
            index = _skip_block_comment(source, index)
            out.append(" ")
            continue
        if not prev_is_ident:
            raw = RAW_STRING_START.match(source, index)
            if raw:
                terminator = '"' + raw.group(1)
                end = source.find(terminator, raw.end())
                index = length if end == -1 else end + len(terminator)
                out.append(" ")
                continue
            quoted = QUOTED_STRING_START.match(source, index)
            if quoted:
                index = _skip_quoted(source, quoted.end() - 1, '"')
                out.append(" ")
                continue
            if source.startswith("b'", index):
                end = _char_literal_end(source, index + 1)
                if end is not None:
                    index = end
                    out.append(" ")
                    continue
        if ch == "'":
            end = _char_literal_end(source, index)
            if end is not None:
                index = end
                out.append(" ")
                continue
        out.append(ch)
        index += 1
    return "".join(out)


def forbidden(source, *, allow_entity_delete=False):
    code = strip_comments_and_literals(source)
    if DESTRUCTIVE.search(code):
        return True
    if allow_entity_delete:
        return False
    return bool(ENTITY_DELETE.search(code) or RAW_SQL_DELETE.search(source))


class GatewayTests(unittest.TestCase):
    CALL = "minecraft_texture_repo::delete_by_id_admin(db, id).await"

    def test_import_and_call_forms(self):
        for source in [
            self.CALL,
            "use crate::db::repository::minecraft_texture_repo::{delete_by_id_admin};",
            "use crate::db::repository::minecraft_texture_repo::\n delete_by_id_admin;",
            "use crate::db::repository::minecraft_texture_repo::{delete_by_id_admin as remove};",
            "use crate::db::repository::minecraft_texture_repo::delete_by_id_admin as remove;",
            "minecraft_texture_repo::r#delete_by_id_admin(db, id).await",
        ]:
            with self.subTest(source=source):
                self.assertTrue(forbidden(source))

    def test_comments_strings_and_other_domains(self):
        for source in [
            "// delete_by_id_admin\nlet safe = 1;",
            "/* outer /* nested */ delete_by_id_admin */ let safe = 1;",
            'let description = "delete_by_id_admin";',
            'let escaped = "quote \\" delete_by_id_admin";',
            'let raw = r##"delete_by_id_admin"##;',
            'let bytes = b"delete_by_id_admin";',
            'let raw_bytes = br#"delete_by_id_admin"#;',
            'let c_string = c"delete_by_id_admin";',
            "user_repo::delete_by_id(db, id).await",
        ]:
            with self.subTest(source=source):
                self.assertFalse(forbidden(source))

    def test_char_literals_do_not_hide_following_code(self):
        # Each literal contains a quote, slash or backslash that a string-only
        # lexer would treat as opening a string/comment spanning the call.
        for literal in ["'\"'", "b'\"'", "'\\''", "'\\\\'", "'\\u{22}'", "'/'", "'*'"]:
            source = f'let q = {literal};\n{self.CALL};\nlet z = "";'
            with self.subTest(literal=literal):
                self.assertTrue(forbidden(source))

    def test_lifetimes_and_labels_are_code(self):
        for source in [
            f"fn f<'a>(x: &'a str) {{ {self.CALL}; }}",
            f"static S: &'static str = \"\"; fn g() {{ {self.CALL}; }}",
            f"'outer: loop {{ {self.CALL}; break 'outer; }}",
            f"impl<'a, 'b> T<'a, 'b> {{ fn h() {{ {self.CALL}; }} }}",
        ]:
            with self.subTest(source=source):
                self.assertTrue(forbidden(source))

    def test_direct_entity_and_sql_deletes(self):
        for source in [
            "MinecraftTexture::delete_by_id(id).exec(db).await",
            "MinecraftTexture::delete_many().filter(cond).exec(db).await",
            "aster_yggdrasil_model::entities::minecraft_texture::Entity::delete_by_id(id)",
            "minecraft_texture :: Entity :: delete(model)",
            'db.execute_unprepared("DELETE FROM minecraft_textures WHERE id = 1")',
            'let sql = "delete from `minecraft_textures`";',
        ]:
            with self.subTest(source=source):
                self.assertTrue(forbidden(source))
        # Sibling entities and fixtures that may delete directly are allowed.
        for source in [
            "MinecraftTextureTag::delete_many().exec(db).await",
            "minecraft_texture_tag::Entity::delete_by_id(id)",
            "wardrobe_item_repo::delete_for_texture(db, id).await",
            'db.execute_unprepared("CREATE TRIGGER t BEFORE DELETE ON minecraft_textures")',
        ]:
            with self.subTest(source=source):
                self.assertFalse(forbidden(source))
        self.assertFalse(
            forbidden(
                "minecraft_texture::Entity::delete_by_id(id)",
                allow_entity_delete=True,
            )
        )

    def test_lifetime_does_not_swallow_later_char_literal(self):
        source = "fn f<'a>(x: &'a u8) -> char { let c = 'd'; c }\n// delete_by_id_admin"
        self.assertFalse(forbidden(source))


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        unittest.main(argv=[sys.argv[0]])
    else:
        root = pathlib.Path(__file__).resolve().parents[1]
        violations = []
        for path in (root / "src").rglob("*.rs"):
            relative = path.relative_to(root).as_posix()
            if relative in ALLOWED:
                continue
            if forbidden(
                path.read_text(),
                allow_entity_delete=relative in ENTITY_DELETE_TEST_FIXTURES,
            ):
                violations.append(relative)
        if violations:
            sys.exit("Texture deletion bypasses asset/deletion.rs:\n" + "\n".join(violations))
