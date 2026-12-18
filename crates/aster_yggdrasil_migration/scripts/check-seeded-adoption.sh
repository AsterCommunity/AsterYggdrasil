#!/usr/bin/env bash
# Runs one ignored seeded-adoption test of a workspace crate on copies of the pre-adoption
# databases (tmp/ygg-pre-adoption-db, see its MANIFEST.md).
#
#   YGG_SEED_DIR=/path/to/ygg-pre-adoption-db \
#   crates/aster_yggdrasil_migration/scripts/check-seeded-adoption.sh <test path> \
#       [sqlite|postgres|mysql|all] [seeded|collision]
#
# <test path> is the test's path starting with its crate, e.g.
# aster_yggdrasil_migration::infra_adoption_tests::seeded::seeded_database_imports_the_infrastructure_tables
# (the adoption migrations) or
# aster_yggdrasil::runtime::startup::common::seeded_tests::a_seeded_pre_adoption_database_starts_and_starts_again
# (the product's startup path on the upgraded database).
# The variant picks the database: `seeded` (the default) the pre-adoption database, `collision`
# the username collision variant (MANIFEST §15): `sqlite/ygg-username-collision.db`, and on
# PostgreSQL the dump with the two case-only names of `seeded-collision.postgres.sql` added. MySQL
# has no collision variant (its legacy collation cannot hold one); `all` skips it there.
# YGG_SEED_DIR holds `sqlite/`, `postgres/dump.sql` and `mysql/dump.sql`; it is only read.
# Extra arguments for `cargo nextest run` (for example `--config <patch.toml>`) go in
# YGG_CARGO_ARGS. PostgreSQL and MySQL run in containers named `aster-test-ygg-seeded-<pid>-*`,
# removed with their volumes at exit.
set -euo pipefail

usage="usage: $0 <test path> [sqlite|postgres|mysql|all] [seeded|collision]"
test_path="${1:?$usage}"
backend="${2:-all}"
variant="${3:-seeded}"
package="${test_path%%::*}"
test_in_package="${test_path#*::}"
if [[ "$package" == "$test_path" || -z "$package" ]]; then
    echo "<test path> starts with its crate, e.g. aster_yggdrasil_migration::…" >&2
    exit 2
fi
case "$variant" in
    seeded | collision) ;;
    *)
        echo "$usage" >&2
        exit 2
        ;;
esac
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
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
    echo "== $test_path ($variant) on ${1%%:*}"
    # shellcheck disable=SC2086
    YGG_SEEDED_DATABASE_URL="$1" cargo nextest run ${YGG_CARGO_ARGS:-} --profile ci \
        -p "$package" --lib --run-ignored only -E "test(=$test_in_package)"
}

port_of() {
    docker port "$1" "$2" | head -n 1 | sed 's/.*://'
}

check_sqlite() {
    local database=ygg
    if [[ "$variant" == collision ]]; then
        database=ygg-username-collision
    fi
    for suffix in "" -wal -shm; do
        if [[ -f "$seed/sqlite/$database.db$suffix" ]]; then
            cp "$seed/sqlite/$database.db$suffix" "$work/"
        fi
    done
    run_test "sqlite://$work/$database.db?mode=rw"
}

check_postgres() {
    local name="$prefix-pg"
    containers+=("$name")
    docker run -d --name "$name" -e POSTGRES_PASSWORD=seeded -p 127.0.0.1::5432 postgres:16 >/dev/null
    until docker exec "$name" pg_isready -U postgres -q 2>/dev/null; do sleep 1; done
    # The image restarts the server once after its init scripts.
    sleep 2
    until docker exec "$name" psql -U postgres -c 'SELECT 1' >/dev/null 2>&1; do sleep 1; done
    docker exec "$name" createdb -U postgres ygg
    docker exec -i "$name" psql -q -v ON_ERROR_STOP=1 -U postgres -d ygg \
        <"$seed/postgres/dump.sql" >/dev/null
    if [[ "$variant" == collision ]]; then
        docker exec -i "$name" psql -q -v ON_ERROR_STOP=1 -U postgres -d ygg \
            <"$here/seeded-collision.postgres.sql" >/dev/null
    fi
    run_test "postgres://postgres:seeded@127.0.0.1:$(port_of "$name" 5432)/ygg"
}

check_mysql() {
    if [[ "$variant" == collision ]]; then
        echo "== no collision variant on MySQL: its legacy collation cannot hold one" >&2
        return 1
    fi
    local name="$prefix-mysql"
    containers+=("$name")
    docker run -d --name "$name" -e MYSQL_ROOT_PASSWORD=seeded -e MYSQL_DATABASE=ygg \
        -p 127.0.0.1::3306 mysql:8.4 >/dev/null
    # The image starts a temporary server for its init and then the real one: wait for the
    # database it creates to answer over TCP.
    until docker exec "$name" mysql -h 127.0.0.1 -uroot -pseeded -e 'SELECT 1 FROM DUAL' ygg \
        >/dev/null 2>&1; do sleep 2; done
    docker exec -i "$name" mysql -uroot -pseeded ygg <"$seed/mysql/dump.sql" 2>/dev/null
    run_test "mysql://root:seeded@127.0.0.1:$(port_of "$name" 3306)/ygg"
}

case "$backend" in
    sqlite) check_sqlite ;;
    postgres) check_postgres ;;
    mysql) check_mysql ;;
    all)
        check_sqlite
        check_postgres
        if [[ "$variant" == seeded ]]; then
            check_mysql
        fi
        ;;
    *)
        echo "$usage" >&2
        exit 2
        ;;
esac
echo "seeded adoption: $test_path ($variant) on $backend passed"
