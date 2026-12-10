use super::{USERNAMES, flow_policy};
use crate::config::RuntimeConfig;

#[test]
fn the_default_settings_give_a_policy() {
    let config = RuntimeConfig::load_at_startup(Vec::new()).expect("defaults load");
    flow_policy(config.values()).expect("the defaults are a valid flow policy");
}

#[test]
fn usernames_keep_yggdrasils_rules() {
    assert_eq!(USERNAMES.min_len(), 4);
    assert_eq!(USERNAMES.max_len(), 16);
    assert!(USERNAMES.parse("Steve_01").is_ok());
    assert!(USERNAMES.parse("abc").is_err());
    assert!(USERNAMES.parse("has space").is_err());
}
