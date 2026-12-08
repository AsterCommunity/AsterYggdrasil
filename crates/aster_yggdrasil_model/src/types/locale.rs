//! Locale tags used by backend-owned localization resources.

use std::fmt;

use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

/// Maximum byte length of a [`LocaleTag`].
pub const LOCALE_TAG_MAX_LEN: usize = 64;

/// Maximum byte length of one `-`-separated subtag.
const SUBTAG_MAX_LEN: usize = 8;

/// Syntactically validated BCP 47-style locale tag such as `en`, `zh` or
/// `zh-Hant-TW`.
///
/// Validation stays structural: a 2..=8 letter primary language subtag
/// followed by 1..=8 ASCII alphanumeric subtags, where a one-character
/// subtag is a singleton that must introduce at least one subtag (2..=8
/// characters for an extension, 1..=8 after the private-use `x`). Whether a locale is actually
/// served is decided by the resource that resolves it, so unknown but
/// well-formed tags are accepted and fall back there. The original casing is
/// preserved; resolution compares tags ASCII case-insensitively.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    schema(value_type = String, example = "zh-CN")
)]
#[serde(try_from = "String", into = "String")]
pub struct LocaleTag(String);

/// Failure modes when parsing a [`LocaleTag`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocaleTagError {
    /// The tag was empty or whitespace only.
    Empty,
    /// The tag exceeded [`LOCALE_TAG_MAX_LEN`] bytes.
    TooLong {
        /// Actual byte length.
        len: usize,
    },
    /// A subtag violated the structural locale tag grammar.
    InvalidSubtag {
        /// The offending subtag.
        subtag: String,
    },
    /// An extension or private-use singleton had no subtag after it.
    DanglingSingleton {
        /// The singleton left without a following subtag.
        singleton: String,
    },
}

impl fmt::Display for LocaleTagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "locale tag must not be empty"),
            Self::TooLong { len } => write!(
                f,
                "locale tag must not exceed {LOCALE_TAG_MAX_LEN} bytes (got {len})"
            ),
            Self::InvalidSubtag { subtag } => {
                write!(f, "locale tag subtag '{subtag}' is invalid")
            }
            Self::DanglingSingleton { singleton } => {
                write!(
                    f,
                    "locale tag singleton '{singleton}' has no following subtag"
                )
            }
        }
    }
}

impl std::error::Error for LocaleTagError {}

impl LocaleTag {
    /// Parses a locale tag, trimming surrounding whitespace.
    ///
    /// # Errors
    ///
    /// Returns [`LocaleTagError`] when the tag is empty, too long, or carries
    /// a malformed subtag.
    pub fn parse(raw: &str) -> Result<Self, LocaleTagError> {
        let tag = raw.trim();
        if tag.is_empty() {
            return Err(LocaleTagError::Empty);
        }
        if tag.len() > LOCALE_TAG_MAX_LEN {
            return Err(LocaleTagError::TooLong { len: tag.len() });
        }
        let mut subtags = tag.split('-');
        let primary = subtags.next().unwrap_or_default();
        if !(2..=SUBTAG_MAX_LEN).contains(&primary.len())
            || !primary.bytes().all(|byte| byte.is_ascii_alphabetic())
        {
            return Err(LocaleTagError::InvalidSubtag {
                subtag: primary.to_string(),
            });
        }
        // The most recent singleton and whether a subtag has followed it.
        let mut open_singleton: Option<(&str, bool)> = None;
        let mut private_use = false;
        for subtag in subtags {
            if !(1..=SUBTAG_MAX_LEN).contains(&subtag.len())
                || !subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
            {
                return Err(LocaleTagError::InvalidSubtag {
                    subtag: subtag.to_string(),
                });
            }
            if private_use || subtag.len() > 1 {
                // Everything after `x` is private use (1..=8); elsewhere only
                // 2..=8 character subtags reach this branch.
                if let Some((_, followed)) = open_singleton.as_mut() {
                    *followed = true;
                }
                continue;
            }
            if let Some((singleton, false)) = open_singleton {
                return Err(LocaleTagError::DanglingSingleton {
                    singleton: singleton.to_string(),
                });
            }
            private_use = subtag.eq_ignore_ascii_case("x");
            open_singleton = Some((subtag, false));
        }
        if let Some((singleton, false)) = open_singleton {
            return Err(LocaleTagError::DanglingSingleton {
                singleton: singleton.to_string(),
            });
        }
        Ok(Self(tag.to_string()))
    }

    /// The tag as written by its producer.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Lookup candidates from most to least specific: the tag itself, then
    /// each parent obtained by dropping the last subtag (`zh-Hant-TW` ->
    /// `zh-Hant` -> `zh`).
    pub fn fallback_chain(&self) -> impl Iterator<Item = &str> {
        std::iter::successors(Some(self.as_str()), |candidate| {
            candidate.rsplit_once('-').map(|(parent, _)| parent)
        })
    }

    /// Whether two tags name the same locale, ignoring ASCII case.
    #[must_use]
    pub fn matches(&self, other: &str) -> bool {
        self.0.eq_ignore_ascii_case(other)
    }
}

impl TryFrom<String> for LocaleTag {
    type Error = LocaleTagError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::parse(&raw)
    }
}

impl From<LocaleTag> for String {
    fn from(tag: LocaleTag) -> Self {
        tag.0
    }
}

impl fmt::Display for LocaleTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_region_and_script_tags() {
        for raw in [
            "en",
            "zh",
            "zh-CN",
            "zh-Hans-CN",
            "zh-Hant-TW",
            "es-419",
            " en-US ",
            "en-u-ca-gregory",
            "en-x-a",
            "de-a-bcd-x-y-z",
            "en-u-ca-gregory-x-private",
        ] {
            let tag = LocaleTag::parse(raw).expect("well-formed tag must parse");
            assert_eq!(tag.as_str(), raw.trim());
        }
    }

    #[test]
    fn rejects_malformed_tags() {
        assert_eq!(LocaleTag::parse("").unwrap_err(), LocaleTagError::Empty);
        assert_eq!(LocaleTag::parse("   ").unwrap_err(), LocaleTagError::Empty);
        assert!(matches!(
            LocaleTag::parse(&"a".repeat(LOCALE_TAG_MAX_LEN + 1)).unwrap_err(),
            LocaleTagError::TooLong { .. }
        ));
        for raw in [
            "e",
            "123",
            "zh_CN",
            "zh--CN",
            "zh-",
            "-zh",
            "zh-CNXXXXXXX",
            "toolonglanguage",
            "zh-C N",
            "__proto__",
        ] {
            assert!(
                matches!(
                    LocaleTag::parse(raw),
                    Err(LocaleTagError::InvalidSubtag { .. })
                ),
                "{raw:?} must be rejected"
            );
        }
    }

    #[test]
    fn rejects_singletons_without_a_following_subtag() {
        for (raw, singleton) in [
            ("en-u", "u"),
            ("zh-x", "x"),
            ("en-a", "a"),
            ("en-CN-u", "u"),
            ("en-u-x-a", "u"),
            ("en-a-b-cd", "a"),
            ("en-u-ca-x", "x"),
        ] {
            assert_eq!(
                LocaleTag::parse(raw).unwrap_err(),
                LocaleTagError::DanglingSingleton {
                    singleton: singleton.to_string()
                },
                "{raw:?} must be rejected"
            );
        }
    }

    #[test]
    fn fallback_chain_walks_parent_tags() {
        let tag = LocaleTag::parse("zh-Hant-TW").expect("valid");
        assert_eq!(
            tag.fallback_chain().collect::<Vec<_>>(),
            ["zh-Hant-TW", "zh-Hant", "zh"]
        );
        let tag = LocaleTag::parse("en").expect("valid");
        assert_eq!(tag.fallback_chain().collect::<Vec<_>>(), ["en"]);
    }

    #[test]
    fn matches_ignores_ascii_case() {
        let tag = LocaleTag::parse("zh-CN").expect("valid");
        assert!(tag.matches("ZH-cn"));
        assert!(!tag.matches("zh"));
    }

    #[test]
    fn serde_round_trips_and_validates() {
        let tag: LocaleTag = serde_json::from_str("\"zh-CN\"").expect("valid tag");
        assert_eq!(serde_json::to_string(&tag).expect("serialize"), "\"zh-CN\"");
        assert!(serde_json::from_str::<LocaleTag>("\"zh_CN\"").is_err());
    }

    #[test]
    fn error_display_forms_render() {
        for error in [
            LocaleTagError::Empty,
            LocaleTagError::TooLong { len: 99 },
            LocaleTagError::InvalidSubtag {
                subtag: "x_".to_string(),
            },
            LocaleTagError::DanglingSingleton {
                singleton: "u".to_string(),
            },
        ] {
            assert!(!error.to_string().is_empty());
        }
        assert_eq!(
            LocaleTag::parse("zh-CN").expect("valid").to_string(),
            "zh-CN"
        );
    }
}
