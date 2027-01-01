use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use aster_forge_config::system::{ConfigValueType, SettingValue};
use aster_yggdrasil_protocol::validation::{
    MAX_DECOMPOSED_PROFILE_NAME_CHARS, MINECRAFT_PROFILE_NAME_INVALID_MESSAGE,
    is_profile_name_control, minecraft_profile_name_character, normalized_profile_name,
};
use regex_automata::meta::Regex;
use regex_syntax::hir::{Class, Hir, HirKind, Look};

use crate::config::setting_error::{SettingValueError, SettingValueProblem};

const DEFAULT_PATTERN: &str = "[A-Za-z0-9_]{3,16}";
const MAX_PATTERN_BYTES: usize = 1024;
const MAX_NFA_BYTES: usize = 1 << 20;

/// A full-name expression compiled when the Yggdrasil configuration snapshot changes.
#[derive(Clone)]
pub struct ProfileNamePolicy {
    pattern: String,
    matcher: Regex,
    vanilla_characters_only: bool,
}

impl ProfileNamePolicy {
    /// The original expression as entered in the settings form.
    pub fn as_str(&self) -> &str {
        &self.pattern
    }

    /// Clean a proposed spelling before validation, uniqueness checks and persistence.
    pub(crate) fn normalize_new_name(&self, name: &str) -> Option<String> {
        let cleaned: String = name
            .chars()
            .filter(|character| !is_profile_name_control(*character))
            .take(MAX_DECOMPOSED_PROFILE_NAME_CHARS + 1)
            .collect();
        Some(match self.checked_name(&cleaned)? {
            Cow::Borrowed(_) => cleaned,
            Cow::Owned(normalized) => normalized,
        })
    }

    /// Protocol inputs must already be safe. Never erase controls to select an existing identity.
    pub fn is_valid(&self, name: &str) -> bool {
        self.checked_name(name).is_some()
    }

    pub(crate) fn checked_name<'a>(&self, name: &'a str) -> Option<Cow<'a, str>> {
        if self.vanilla_characters_only && !name.is_ascii() {
            return None;
        }
        let normalized = normalized_profile_name(name)?;
        self.matcher
            .is_match(normalized.as_ref())
            .then_some(normalized)
    }

    /// Preserve the default protocol error without publishing a custom expression.
    pub fn invalid_message(&self) -> &'static str {
        if self.pattern == DEFAULT_PATTERN {
            MINECRAFT_PROFILE_NAME_INVALID_MESSAGE
        } else {
            "profile name does not match the server's naming rule"
        }
    }

    /// Vanilla checks can stay on only when every allowed character is compatible.
    pub const fn requires_username_check(&self) -> bool {
        self.vanilla_characters_only
    }
}

/// The parser has already resolved escapes, Unicode classes, flags and set operations.
fn uses_minecraft_characters(expression: &Hir) -> bool {
    match expression.kind() {
        HirKind::Literal(literal) => literal
            .0
            .iter()
            .all(|byte| minecraft_profile_name_character(char::from(*byte))),
        HirKind::Class(Class::Unicode(class)) => class
            .iter()
            .all(|range| (range.start()..=range.end()).all(minecraft_profile_name_character)),
        HirKind::Class(Class::Bytes(class)) => class.iter().all(|range| {
            (range.start()..=range.end())
                .all(|byte| minecraft_profile_name_character(char::from(byte)))
        }),
        HirKind::Empty | HirKind::Look(_) => true,
        HirKind::Repetition(_)
        | HirKind::Capture(_)
        | HirKind::Concat(_)
        | HirKind::Alternation(_) => expression
            .kind()
            .subs()
            .iter()
            .all(uses_minecraft_characters),
    }
}

impl Default for ProfileNamePolicy {
    fn default() -> Self {
        #[expect(
            clippy::expect_used,
            reason = "the built-in expression is constant and tested"
        )]
        DEFAULT_PATTERN.parse().expect("valid vanilla name pattern")
    }
}

impl FromStr for ProfileNamePolicy {
    type Err = SettingValueError;

    fn from_str(pattern: &str) -> Result<Self, Self::Err> {
        let invalid = || {
            SettingValueError::new(
                super::YGGDRASIL_PROFILE_NAME_POLICY.key(),
                SettingValueProblem::InvalidProfileNamePattern,
            )
        };
        if pattern.len() > MAX_PATTERN_BYTES
            || pattern.trim().is_empty()
            || pattern.chars().any(is_profile_name_control)
        {
            return Err(invalid());
        }
        let expression = regex_syntax::ParserBuilder::new()
            .nest_limit(64)
            .build()
            .parse(pattern)
            .map_err(|_| invalid())?;
        let vanilla_characters_only = uses_minecraft_characters(&expression);
        let anchored = Hir::concat(vec![
            Hir::look(Look::Start),
            expression,
            Hir::look(Look::End),
        ]);
        let matcher = Regex::builder()
            .configure(Regex::config().nfa_size_limit(Some(MAX_NFA_BYTES)))
            .build_from_hir(&anchored)
            .map_err(|_| invalid())?;
        Ok(Self {
            pattern: pattern.to_owned(),
            matcher,
            vanilla_characters_only,
        })
    }
}

impl fmt::Debug for ProfileNamePolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ProfileNamePolicy(..)")
    }
}

impl PartialEq for ProfileNamePolicy {
    fn eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern
    }
}

impl Eq for ProfileNamePolicy {}

impl fmt::Display for ProfileNamePolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.pattern)
    }
}

impl SettingValue for ProfileNamePolicy {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::String;
}
