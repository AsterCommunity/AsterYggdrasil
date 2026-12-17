use super::{flow_policy, flow_policy_read};
use crate::config::RuntimeConfig;

#[test]
fn the_default_settings_give_a_policy() {
    let config = RuntimeConfig::load_at_startup(Vec::new()).expect("defaults load");
    flow_policy(config.values()).expect("the defaults are a valid flow policy");
}

/// The pre-adoption fixture stores 30 days for every link lifetime and 1 second for the
/// cooldowns (MANIFEST §13): the flows take them.
#[test]
fn the_pre_adoption_lifetimes_give_a_policy() {
    use crate::config::auth_runtime::{
        AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS, AUTH_PASSWORD_RESET_TTL_SECS,
        AUTH_REGISTER_ACTIVATION_TTL_SECS, AUTH_USER_INVITATION_TTL_SECS,
    };
    let values = crate::config::test_support::snapshot(&[
        (AUTH_PASSWORD_RESET_TTL_SECS.key(), "2592000"),
        (AUTH_REGISTER_ACTIVATION_TTL_SECS.key(), "2592000"),
        (AUTH_USER_INVITATION_TTL_SECS.key(), "2592000"),
        (AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS.key(), "1"),
    ]);
    flow_policy_read(&values).expect("the fixture's values are a valid flow policy");
}
