use super::flow_policy;
use crate::config::RuntimeConfig;

#[test]
fn the_default_settings_give_a_policy() {
    let config = RuntimeConfig::load_at_startup(Vec::new()).expect("defaults load");
    flow_policy(config.values()).expect("the defaults are a valid flow policy");
}
