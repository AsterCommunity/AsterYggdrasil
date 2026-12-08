//! `database-migrate` 的共享辅助函数。
//!
//! 这里集中放置时间戳、布尔值和数据库迁移子模块间复用的小工具。

use sea_orm::{ConnectionTrait, DbBackend};

use crate::cli::common::database::{quote_ident, scalar_i64};
use crate::errors::Result;

pub(super) async fn count_rows<C>(db: &C, backend: DbBackend, table_name: &str) -> Result<i64>
where
    C: ConnectionTrait,
{
    scalar_i64(
        db,
        backend,
        &format!("SELECT COUNT(*) FROM {}", quote_ident(backend, table_name)),
    )
    .await
}

/// The process clock of this CLI run: one source for the target's schema migrations and every
/// checkpoint time it writes.
static CLOCK: std::sync::LazyLock<crate::runtime::clock::Clock> = std::sync::LazyLock::new(|| {
    crate::runtime::clock::Clock::new(std::sync::Arc::new(aster_forge_utils::time::SystemClock))
});

/// The process clock of this CLI run, for the target's schema migrations.
pub(super) fn process_clock() -> crate::runtime::clock::Clock {
    CLOCK.clone()
}

/// A checkpoint time. The migration holds the target exclusively (its migration lock), so no
/// other writer's row lock stands between the reading and the checkpoint write.
pub(super) fn now_ms() -> Result<i64> {
    Ok(crate::runtime::clock::unlocked_write_time(&CLOCK)?.timestamp_millis())
}

pub(super) fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}
