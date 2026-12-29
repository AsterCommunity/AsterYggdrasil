#!/usr/bin/env python3
"""Keep the request-result logging contract and forbid hand-written request logs.

Product policy (`developer-docs/{en,zh-CN}/architecture/logging.md`) requires:

* every `/api/*` request produces exactly one `debug` completion event from the unified
  middleware (`RequestResultLog`), never a handler-written request-entry/completion line;
* the middleware is wrapped in `product_app` inside Forge's `RequestIdMiddleware`, so the
  event lives in the request span and carries its request id;
* the event fields are the controlled set (`request_id`, `method`, `route`, `status`,
  `duration_ms`, `user_id`, `error_code`) and the logged path prefix is `/api/`.

This guard is lexical and static on purpose: it catches the realistic drift (a new handler
copying the old `request received` / `request completed` logging, or the wrapper being moved
or dropped from `product_app`). Runtime coverage of each route tree is asserted by the
integration tests in `tests/test_request_log.rs`. Contrived evasions (building the phrase at
runtime, aliasing `App`) are review's job.

Checks:

* no string literal under `src/` contains `request received` or `request completed`
  (comments are ignored; a message assembled from pieces is not chased);
* `src/api/middleware/request_log.rs` declares `LOGGED_PATH_PREFIX = "/api/"` and emits one
  `debug` event named `request finished` with the controlled fields;
* `src/api/http.rs`'s `product_app` wraps `RequestResultLog` inside `RequestIdMiddleware`
  and never wraps actix's `Logger`.

    python3 scripts/check-log-events.py [--root <repository>] [--self-test]
"""

import argparse
import pathlib
import re
import sys
import unittest

FORBIDDEN_PHRASES = ("request received", "request completed")
MIDDLEWARE_PATH = "src/api/middleware/request_log.rs"
APP_PATH = "src/api/http.rs"
REQUIRED_MIDDLEWARE_SNIPPETS = (
    'LOGGED_PATH_PREFIX: &str = "/api/";',
    "tracing::debug!(",
    '"request finished"',
    "request_id = self.request_id",
    "method = self.method",
    "route = self.route",
    "status = self.status",
    "duration_ms = self.duration_ms",
    "user_id = self.user_id",
    "error_code = self.error_code",
)
CORS_WRAP = ".wrap(crate::api::middleware::cors::RuntimeCors)"
REQUEST_LOG_WRAP = ".wrap(crate::api::middleware::request_log::RequestResultLog)"
REQUEST_ID_WRAP = ".wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)"
FORBIDDEN_WRAP = ".wrap(middleware::Logger"
FORBIDDEN_WRAP_TURBOFISH = ".wrap(actix_web::middleware::Logger"


def _string_literals(source):
    """Yield the decoded contents of every string literal in `source`, skipping comments."""
    i = 0
    length = len(source)
    while i < length:
        ch = source[i]
        if source.startswith("//", i):
            newline = source.find("\n", i)
            i = length if newline == -1 else newline + 1
            continue
        if source.startswith("/*", i):
            depth = 0
            while i < length:
                if source.startswith("/*", i):
                    depth += 1
                    i += 2
                elif source.startswith("*/", i):
                    depth -= 1
                    i += 2
                    if depth == 0:
                        break
                else:
                    i += 1
            continue
        if ch == "'":
            # Char literal vs lifetime: `'"'` or `'\''` is a literal and must not open a
            # string at its inner quote; `'static` stays ordinary code.
            if i + 1 < length and source[i + 1] == "\\":
                end = source.find("'", i + 2)
                if end != -1 and end - i <= 8:
                    i = end + 1
                    continue
            elif i + 2 < length and source[i + 2] == "'":
                i += 3
                continue
            i += 1
            continue
        if ch == '"':
            i += 1
            chunks = []
            while i < length:
                if source[i] == "\\":
                    chunks.append(source[i : i + 2])
                    i += 2
                elif source[i] == '"':
                    i += 1
                    break
                else:
                    chunks.append(source[i])
                    i += 1
            yield "".join(chunks)
            continue
        if ch == "r":
            match = re.match(r'r(#*)"', source[i:])
            if match and (i == 0 or not (source[i - 1].isalnum() or source[i - 1] == "_")):
                hashes = match.group(1)
                start = i + len(match.group(0))
                terminator = '"' + hashes
                end = source.find(terminator, start)
                if end == -1:
                    return
                yield source[start:end]
                i = end + len(terminator)
                continue
        i += 1


def _function_body(source, signature):
    """The body of the function whose signature starts with `signature`, braces included."""
    start = source.find(signature)
    if start == -1:
        return None
    open_brace = source.find("{", start)
    if open_brace == -1:
        return None
    depth = 0
    i = open_brace
    while i < len(source):
        ch = source[i]
        if ch == '"':
            i += 1
            while i < len(source):
                if source[i] == "\\":
                    i += 2
                elif source[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            continue
        if source.startswith("//", i):
            newline = source.find("\n", i)
            i = len(source) if newline == -1 else newline
            continue
        if source.startswith("/*", i):
            end = source.find("*/", i + 2)
            i = len(source) if end == -1 else end + 2
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
        i += 1
    return None


def analyze_sources(sources):
    """Problems in the given `{relative_path: source_text}` map."""
    problems = []
    for path, text in sorted(sources.items()):
        if not path.startswith("src/") or not path.endswith(".rs"):
            continue
        for literal in _string_literals(text):
            for phrase in FORBIDDEN_PHRASES:
                if phrase in literal:
                    problems.append(
                        f"{path}: hand-written request log literal containing '{phrase}'; "
                        "handlers emit domain events only"
                    )

    middleware = sources.get(MIDDLEWARE_PATH)
    if middleware is None:
        problems.append(f"{MIDDLEWARE_PATH}: unified request-result middleware is missing")
    else:
        for snippet in REQUIRED_MIDDLEWARE_SNIPPETS:
            if snippet not in middleware:
                problems.append(
                    f"{MIDDLEWARE_PATH}: request-result contract drifted; missing {snippet!r}"
                )

    app = sources.get(APP_PATH)
    if app is None:
        problems.append(f"{APP_PATH}: product app source is missing")
    else:
        body = _function_body(app, "pub fn product_app(")
        if body is None:
            problems.append(f"{APP_PATH}: product_app is missing")
        else:
            if FORBIDDEN_WRAP in body or FORBIDDEN_WRAP_TURBOFISH in body:
                problems.append(f"{APP_PATH}: product_app must not wrap actix's Logger")
            cors_at = body.find(CORS_WRAP)
            log_at = body.find(REQUEST_LOG_WRAP)
            id_at = body.find(REQUEST_ID_WRAP)
            if cors_at == -1:
                problems.append(f"{APP_PATH}: product_app does not wrap RuntimeCors")
            if log_at == -1:
                problems.append(
                    f"{APP_PATH}: product_app does not wrap RequestResultLog; "
                    "no /api/* request would emit a completion event"
                )
            if id_at == -1:
                problems.append(
                    f"{APP_PATH}: product_app does not wrap Forge's RequestIdMiddleware"
                )
            if log_at != -1 and cors_at != -1:
                if cors_at > log_at:
                    problems.append(
                        f"{APP_PATH}: RequestResultLog must be wrapped before (outside) "
                        "RuntimeCors so preflight and CORS-refused /api/* requests are logged"
                    )
            if log_at != -1 and id_at != -1 and log_at > id_at:
                problems.append(
                    f"{APP_PATH}: RequestResultLog must be wrapped before (inside) "
                    "RequestIdMiddleware so the event carries the request span"
                )
    return problems


def collect_sources(root):
    sources = {}
    src = root / "src"
    if not src.is_dir():
        return sources
    for path in sorted(src.rglob("*.rs")):
        sources[path.relative_to(root).as_posix()] = path.read_text(encoding="utf-8")
    return sources


CLEAN_MIDDLEWARE = """
pub(crate) const LOGGED_PATH_PREFIX: &str = "/api/";
impl Completion<'_> {
    fn emit(&self) {
        tracing::debug!(
            request_id = self.request_id,
            method = self.method,
            route = self.route,
            status = self.status,
            duration_ms = self.duration_ms,
            user_id = self.user_id,
            error_code = self.error_code,
            "request finished"
        );
    }
}
"""

CLEAN_APP = """
pub fn product_app() -> App<()> {
    App::new()
        .wrap(crate::api::middleware::cors::RuntimeCors)
        .wrap(crate::api::middleware::request_log::RequestResultLog)
        .wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)
}
"""


def clean_sources():
    return {
        MIDDLEWARE_PATH: CLEAN_MIDDLEWARE,
        APP_PATH: CLEAN_APP,
        "src/api/routes/demo.rs": 'tracing::debug!(user_id, "domain event");',
    }


class LogEventGuard(unittest.TestCase):
    def test_clean_fixture_passes(self):
        self.assertEqual(analyze_sources(clean_sources()), [])

    def test_hand_written_request_received_fails(self):
        sources = clean_sources()
        sources["src/api/routes/demo.rs"] = 'tracing::debug!("demo request received");'
        (problem,) = analyze_sources(sources)
        self.assertIn("request received", problem)

    def test_hand_written_request_completed_fails(self):
        sources = clean_sources()
        sources["src/api/routes/demo.rs"] = 'tracing::debug!("demo request completed");'
        (problem,) = analyze_sources(sources)
        self.assertIn("request completed", problem)

    def test_phrase_in_comment_is_ignored(self):
        sources = clean_sources()
        sources["src/api/routes/demo.rs"] = (
            '// the old "request received" line is gone\n'
            '/* "request completed" was removed too */\n'
            'tracing::debug!("domain event");'
        )
        self.assertEqual(analyze_sources(sources), [])

    def test_missing_wrapper_fails(self):
        sources = clean_sources()
        sources[APP_PATH] = """
pub fn product_app() -> App<()> {
    App::new()
        .wrap(crate::api::middleware::cors::RuntimeCors)
        .wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)
}
"""
        problems = analyze_sources(sources)
        self.assertTrue(any("does not wrap RequestResultLog" in p for p in problems), problems)

    def test_wrapper_outside_request_id_span_fails(self):
        sources = clean_sources()
        sources[APP_PATH] = """
pub fn product_app() -> App<()> {
    App::new()
        .wrap(crate::api::middleware::cors::RuntimeCors)
        .wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)
        .wrap(crate::api::middleware::request_log::RequestResultLog)
}
"""
        (problem,) = analyze_sources(sources)
        self.assertIn("must be wrapped before (inside) RequestIdMiddleware", problem)

    def test_wrapper_inside_cors_fails(self):
        sources = clean_sources()
        sources[APP_PATH] = """
pub fn product_app() -> App<()> {
    App::new()
        .wrap(crate::api::middleware::request_log::RequestResultLog)
        .wrap(crate::api::middleware::cors::RuntimeCors)
        .wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)
}
"""
        problems = analyze_sources(sources)
        self.assertTrue(
            any("before (outside) RuntimeCors" in p for p in problems), problems
        )

    def test_actix_logger_wrap_fails(self):
        sources = clean_sources()
        sources[APP_PATH] = """
pub fn product_app() -> App<()> {
    App::new()
        .wrap(middleware::Logger::default())
        .wrap(crate::api::middleware::cors::RuntimeCors)
        .wrap(crate::api::middleware::request_log::RequestResultLog)
        .wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)
}
"""
        problems = analyze_sources(sources)
        self.assertTrue(any("must not wrap actix's Logger" in p for p in problems), problems)

    def test_drifted_event_fields_fail(self):
        for field in (
            "request_id = self.request_id",
            "method = self.method",
            "route = self.route",
            "status = self.status",
            "duration_ms = self.duration_ms",
            "user_id = self.user_id",
            "error_code = self.error_code",
        ):
            sources = clean_sources()
            sources[MIDDLEWARE_PATH] = CLEAN_MIDDLEWARE.replace(field, "")
            problems = analyze_sources(sources)
            self.assertTrue(any(field in p for p in problems), (field, problems))

    def test_wrong_event_level_fails(self):
        sources = clean_sources()
        sources[MIDDLEWARE_PATH] = CLEAN_MIDDLEWARE.replace("tracing::debug!(", "tracing::info!(")
        (problem,) = analyze_sources(sources)
        self.assertIn("tracing::debug!(", problem)

    def test_wrong_logged_prefix_fails(self):
        sources = clean_sources()
        sources[MIDDLEWARE_PATH] = CLEAN_MIDDLEWARE.replace('"/api/"', '"/"')
        problems = analyze_sources(sources)
        self.assertTrue(any("LOGGED_PATH_PREFIX" in p for p in problems), problems)

    def test_char_literal_quote_does_not_hide_a_forbidden_string(self):
        sources = clean_sources()
        sources["src/api/routes/demo.rs"] = (
            "let _quote = '\"';\ntracing::debug!(\"request received\");"
        )
        (problem,) = analyze_sources(sources)
        self.assertIn("request received", problem)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=".", help="repository root (default: current directory)")
    parser.add_argument("--self-test", action="store_true", help="run the guard's own tests")
    args = parser.parse_args()
    if args.self_test:
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(LogEventGuard)
        result = unittest.TextTestRunner(verbosity=2).run(suite)
        return 0 if result.wasSuccessful() else 1
    root = pathlib.Path(args.root).resolve()
    problems = analyze_sources(collect_sources(root))
    if problems:
        for problem in problems:
            print(f"log-event guard: {problem}", file=sys.stderr)
        return 1
    print("log-event guard: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
