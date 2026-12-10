//! The import of the Forge-owned infrastructure tables (system config, leases, scheduled tasks,
//! mail outbox, audit) on the pre-adoption databases (`tmp/ygg-pre-adoption-db`, MANIFEST
//! §11–14): ignored, run by `scripts/check-seeded-adoption.sh`, which restores a copy and passes
//! its URL in `YGG_SEEDED_DATABASE_URL`.

mod seeded;
