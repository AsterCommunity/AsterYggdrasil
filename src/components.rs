//! Shared runtime component identity constants.
//!
//! Component names are part of the shutdown-graph and health-report contract
//! between modules: the database, mail outbox, and task runtime all order
//! themselves against these identities. They live in a dependency-free leaf
//! module so infrastructure code (for example the database component) can
//! reference them without importing the runtime assembly.
//!
//! The reverse-DNS identifiers the product registers with Forge mechanisms
//! live here too, as `const` items so an invalid identifier fails to compile.

use aster_forge_utils::reverse_dns::ReverseDns;

/// Independent component identity for the per-instance queue consumer group.
///
/// Process-owned maintenance (metrics updates, config reload) keeps the default
/// [`aster_forge_tasks::BACKGROUND_TASKS_COMPONENT`] name, so shutdown graphs can
/// order the consumer group against it explicitly.
pub const TASK_CONSUMERS_COMPONENT: &str = "task_consumers";

/// Independent component identity for the leased scheduled maintenance group.
///
/// Unlike [`TASK_CONSUMERS_COMPONENT`], only the instance holding the runtime
/// lease runs these tasks; the component exists so health reports and shutdown
/// graphs can address the group separately from queue consumers.
pub const SCHEDULED_TASKS_COMPONENT: &str = "scheduled_tasks";

/// The product's reverse-DNS root. Every identifier below lies within it.
///
/// It is also the namespace of the scheduled tasks (and of their dedupe keys),
/// of the config reload messages and of the metrics profile. Forge derives the
/// config reload topic from it (`<namespace>.config_reload`); the Redis
/// channel adds the database number of `config_sync.endpoint`. The scheduled
/// task import migration renames the legacy `aster_yggdrasil` namespace to it.
pub const PRODUCT_NAMESPACE: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil");

/// Runtime lease held by the instance that runs the scheduled maintenance
/// group. Lease rows are short-lived, so renaming it needs no data migration,
/// but every instance must run the same release (see the changelog).
pub const BACKGROUND_TASKS_LEASE_ID: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.background-tasks");

/// Rate limit tier ids, one bucket family each. On a shared cache the id prefixes the Redis
/// key, so it is part of the deployment's state.
/// The per-IP credential and auth-flow endpoints tier.
pub const RATE_LIMIT_AUTH_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.auth");
/// The per-IP Yggdrasil credential endpoints tier.
pub const RATE_LIMIT_YGGDRASIL_AUTH_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.yggdrasil-auth");
/// The per-IP anonymous site reads tier.
pub const RATE_LIMIT_PUBLIC_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.public");
/// The per-IP session-authenticated site API tier.
pub const RATE_LIMIT_API_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.api");
/// The per-IP Yggdrasil texture API tier.
pub const RATE_LIMIT_YGGDRASIL_API_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.yggdrasil-api");
/// The per-IP admin writes tier.
pub const RATE_LIMIT_WRITE_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.write");
/// The per-username Yggdrasil authenticate tier.
pub const RATE_LIMIT_AUTHENTICATE_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.authenticate");
/// The per-username Yggdrasil signout tier.
pub const RATE_LIMIT_SIGNOUT_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.signout");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_identifiers_lie_within_the_product_namespace() {
        for id in [
            &BACKGROUND_TASKS_LEASE_ID,
            &RATE_LIMIT_AUTH_TIER,
            &RATE_LIMIT_YGGDRASIL_AUTH_TIER,
            &RATE_LIMIT_PUBLIC_TIER,
            &RATE_LIMIT_API_TIER,
            &RATE_LIMIT_YGGDRASIL_API_TIER,
            &RATE_LIMIT_WRITE_TIER,
            &RATE_LIMIT_AUTHENTICATE_TIER,
            &RATE_LIMIT_SIGNOUT_TIER,
        ] {
            assert!(id.is_within(&PRODUCT_NAMESPACE), "{id}");
            assert_ne!(
                id, &PRODUCT_NAMESPACE,
                "{id} must name something inside the root"
            );
        }
    }

    /// Forge derives the config reload topic from the namespace and refuses a namespace too
    /// long for it at startup (`ConfigCoreError::ReloadTopic`); this keeps that from happening.
    #[test]
    fn the_namespace_leaves_room_for_the_config_reload_topic() {
        let topic = PRODUCT_NAMESPACE
            .join("config_reload")
            .expect("the reload topic should be a valid reverse-DNS name");
        assert_eq!(topic.as_str(), "com.astercosm.yggdrasil.config_reload");
    }
}
