#!/usr/bin/env bash
# Runs the account adoption migrations on copies of the pre-adoption databases and checks the
# MANIFEST facts (`account_adoption_tests::seeded`).
#
#   YGG_SEED_DIR=/path/to/ygg-pre-adoption-db \
#   crates/aster_yggdrasil_migration/scripts/check-seeded-account-adoption.sh [sqlite|postgres|mysql|all]
#
# YGG_SEED_DIR holds `sqlite/`, `postgres/dump.sql` and `mysql/dump.sql`; it is only read. Extra
# arguments for `cargo nextest run` (for example `--config <patch.toml>`) go in YGG_CARGO_ARGS.
# PostgreSQL and MySQL run in containers named `aster-test-ygg-seeded-<pid>-*`, removed with
# their volumes at exit. PostgreSQL also gets a collision case built from the dump (the MySQL
# legacy collation cannot hold one).
set -euo pipefail

backend="${1:-all}"
seed="${YGG_SEED_DIR:?set YGG_SEED_DIR to the pre-adoption database directory}"
work="$(mktemp -d)"
prefix="aster-test-ygg-seeded-$$"
containers=()

cleanup() {
    for name in "${containers[@]+"${containers[@]}"}"; do
        docker rm -f -v "$name" >/dev/null 2>&1 || true
    done
    rm -rf "$work"
}
trap cleanup EXIT

run_test() {
    local url="$1" name="$2"
    echo "== $name on ${url%%:*}"
    # shellcheck disable=SC2086
    YGG_SEEDED_DATABASE_URL="$url" cargo nextest run ${YGG_CARGO_ARGS:-} --profile ci \
        -p aster_yggdrasil_migration --run-ignored only \
        -E "test(=account_adoption_tests::seeded::$name)"
}

port_of() {
    docker port "$1" "$2" | head -n 1 | sed 's/.*://'
}

check_sqlite() {
    mkdir -p "$work/sqlite"
    for database in ygg ygg-username-collision; do
        for suffix in "" -wal -shm; do
            if [[ -f "$seed/sqlite/$database.db$suffix" ]]; then
                cp "$seed/sqlite/$database.db$suffix" "$work/sqlite/"
            fi
        done
    done
    run_test "sqlite://$work/sqlite/ygg.db?mode=rw" seeded_database_adopts_every_manifest_fact
    run_test "sqlite://$work/sqlite/ygg-username-collision.db?mode=rw" \
        seeded_collision_database_is_refused_and_unchanged
}

check_postgres() {
    local name="$prefix-pg"
    containers+=("$name")
    docker run -d --name "$name" -e POSTGRES_PASSWORD=seeded -p 127.0.0.1::5432 postgres:16 >/dev/null
    until docker exec "$name" pg_isready -U postgres -q 2>/dev/null; do sleep 1; done
    # The image restarts the server once after its init scripts.
    sleep 2
    until docker exec "$name" psql -U postgres -c 'SELECT 1' >/dev/null 2>&1; do sleep 1; done
    for database in ygg ygg_collision; do
        docker exec "$name" createdb -U postgres "$database"
        docker exec -i "$name" psql -q -v ON_ERROR_STOP=1 -U postgres -d "$database" \
            <"$seed/postgres/dump.sql" >/dev/null
    done
    # MANIFEST §15 on PostgreSQL: two case-only variants of existing names.
    docker exec -i "$name" psql -q -v ON_ERROR_STOP=1 -U postgres -d ygg_collision <<'SQL'
INSERT INTO users (id, public_uuid, username, email, password_hash, role, status,
    session_version, email_verified_at, created_at, updated_at, must_change_password)
SELECT 17, md5('seeded-17'), 'bobbuilder', 'bob.lowercase@example.org', password_hash, role,
    status, session_version, email_verified_at, created_at, updated_at, must_change_password
FROM users WHERE id = 2;
INSERT INTO users (id, public_uuid, username, email, password_hash, role, status,
    session_version, email_verified_at, created_at, updated_at, must_change_password)
SELECT 18, md5('seeded-18'), 'Nina_caps', 'nina.mixedcase@example.org', password_hash, role,
    status, session_version, email_verified_at, created_at, updated_at, must_change_password
FROM users WHERE id = 5;
SQL
    local port
    port="$(port_of "$name" 5432)"
    run_test "postgres://postgres:seeded@127.0.0.1:$port/ygg" \
        seeded_database_adopts_every_manifest_fact
    run_test "postgres://postgres:seeded@127.0.0.1:$port/ygg_collision" \
        seeded_collision_database_is_refused_and_unchanged
}

check_mysql() {
    local name="$prefix-mysql"
    containers+=("$name")
    docker run -d --name "$name" -e MYSQL_ROOT_PASSWORD=seeded -e MYSQL_DATABASE=ygg \
        -p 127.0.0.1::3306 mysql:8.4 >/dev/null
    # The image starts a temporary server for its init and then the real one: wait for the
    # database it creates to answer over TCP.
    until docker exec "$name" mysql -h 127.0.0.1 -uroot -pseeded -e 'SELECT 1 FROM DUAL' ygg \
        >/dev/null 2>&1; do sleep 2; done
    docker exec -i "$name" mysql -uroot -pseeded ygg <"$seed/mysql/dump.sql" 2>/dev/null
    local port
    port="$(port_of "$name" 3306)"
    run_test "mysql://root:seeded@127.0.0.1:$port/ygg" seeded_database_adopts_every_manifest_fact
}

case "$backend" in
    sqlite) check_sqlite ;;
    postgres) check_postgres ;;
    mysql) check_mysql ;;
    all)
        check_sqlite
        check_postgres
        check_mysql
        ;;
    *)
        echo "usage: $0 [sqlite|postgres|mysql|all]" >&2
        exit 2
        ;;
esac
echo "seeded account adoption: $backend passed"
