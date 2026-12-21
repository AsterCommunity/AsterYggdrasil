//! The import of the Forge-owned infrastructure tables (system config, leases, scheduled tasks,
//! background tasks, mail outbox, audit) on a synthetic pre-adoption database:
//! `adoption_fixture::write_infrastructure_fixture` writes the legacy rows, the production run
//! migrates them, and every assertion compares what was read before against what the upgrade
//! left, byte for byte.

mod synthetic;
