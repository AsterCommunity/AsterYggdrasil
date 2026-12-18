//! Backend-owned localization of permission descriptor labels.
//!
//! Descriptors carry a stable `label_i18n_key`; the owner of the descriptor
//! ships every translation of that key next to it as a static Rust table
//! declared with [`permission_message!`](crate::permission_message). The
//! table is validated once when the [`PermissionRegistry`] is built, so a
//! missing or drifting translation fails process startup instead of leaking
//! raw keys or English fallbacks to users.
//!
//! Mirrors AsterDrive's storage-connector localization contract
//! (`aster_drive_storage::connector_localization`).
//!
//! [`PermissionRegistry`]: super::permission::PermissionRegistry

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::locale::{LocaleTag, LocaleTagError};

/// Locale every permission localization must provide; requests that match
/// no shipped locale resolve to it.
pub const DEFAULT_PERMISSION_LOCALE: &str = "en";

const MAX_LOCALES: usize = 32;
const MAX_MESSAGES: usize = 512;
const MAX_MESSAGE_KEY_LEN: usize = 128;
const MAX_MESSAGE_TEXT_LEN: usize = 4_096;

/// Size cap of one locale's bundle, counted in UTF-16 code units over every
/// key and text. The panel's loader enforces the same cap in the same unit
/// (`MAX_PERMISSION_LOCALIZATION_CHARACTERS`, JavaScript string length), so
/// any table accepted here is installable there.
pub const MAX_BUNDLE_UTF16_UNITS: usize = 256 * 1024;

/// Keys the panel's loader drops because they name object-prototype members;
/// rejecting them here keeps every validated key installable client-side.
const RESERVED_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// One message key and every translation shipped for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionLocalizationMessage<'a> {
    /// Stable message key referenced by a descriptor's `label_i18n_key`.
    pub key: &'a str,
    /// Locale variants of this message; each locale may appear once.
    pub translations: &'a [PermissionLocalizationTranslation<'a>],
}

impl<'a> PermissionLocalizationMessage<'a> {
    /// Builds a message declaration from static slices.
    #[must_use]
    pub const fn new(
        key: &'a str,
        translations: &'a [PermissionLocalizationTranslation<'a>],
    ) -> Self {
        Self { key, translations }
    }
}

/// One locale variant of a [`PermissionLocalizationMessage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionLocalizationTranslation<'a> {
    /// Locale tag of this variant; parsed as a [`LocaleTag`].
    pub locale: &'a str,
    /// Localized text; `{{placeholder}}` interpolations must match the
    /// default locale's placeholders.
    pub text: &'a str,
}

impl<'a> PermissionLocalizationTranslation<'a> {
    /// Builds one locale variant from static slices.
    #[must_use]
    pub const fn new(locale: &'a str, text: &'a str) -> Self {
        Self { locale, text }
    }
}

/// Declares one permission localization message.
///
/// The pair form covers the locales the product currently ships
/// (`"key", "en text", "zh text"`); the open form
/// (`"key"; "en" => "...", "ja" => "..."`) accepts any locale list, so adding
/// a product locale never reshapes existing declarations.
#[macro_export]
macro_rules! permission_message {
    ($key:literal, $en:literal, $zh:literal $(,)?) => {
        $crate::types::permission_localization::PermissionLocalizationMessage::new(
            $key,
            &[
                $crate::types::permission_localization::PermissionLocalizationTranslation::new(
                    "en", $en,
                ),
                $crate::types::permission_localization::PermissionLocalizationTranslation::new(
                    "zh", $zh,
                ),
            ],
        )
    };
    ($key:literal; $($locale:literal => $text:literal),+ $(,)?) => {
        $crate::types::permission_localization::PermissionLocalizationMessage::new(
            $key,
            &[
                $($crate::types::permission_localization::PermissionLocalizationTranslation::new(
                    $locale, $text,
                )),+
            ],
        )
    };
}

/// Failure modes when building a [`PermissionLocalization`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionLocalizationError {
    /// A declared locale tag was malformed.
    InvalidLocale {
        /// The offending raw tag.
        locale: String,
        /// Why the tag was rejected.
        error: LocaleTagError,
    },
    /// A message key was declared more than once.
    DuplicateKey {
        /// The duplicated key.
        key: String,
    },
    /// A message declared the same locale (ignoring case) more than once.
    DuplicateLocale {
        /// The message carrying the duplicate.
        key: String,
        /// The duplicated locale.
        locale: String,
    },
    /// The default locale carried no messages.
    MissingDefaultLocale {
        /// The required default locale.
        locale: String,
    },
    /// More than the supported number of locales was declared.
    TooManyLocales {
        /// Declared locale count.
        count: usize,
    },
    /// The default locale declared more than the supported message count.
    TooManyMessages {
        /// Declared message count.
        count: usize,
    },
    /// A message declared no translations at all.
    EmptyTranslations {
        /// The message without translations.
        key: String,
    },
    /// Two declarations spelled the same locale with different casing, which
    /// would make the served tag and revision depend on declaration order.
    InconsistentLocaleSpelling {
        /// Spelling seen first.
        first: String,
        /// Conflicting later spelling.
        second: String,
    },
    /// One locale's keys and texts exceed [`MAX_BUNDLE_UTF16_UNITS`].
    BundleTooLarge {
        /// The oversized locale.
        locale: String,
        /// Bundle size in UTF-16 code units.
        size: usize,
    },
    /// A message key was empty, too long, reserved, or used characters
    /// outside `[A-Za-z0-9._-]`.
    InvalidKey {
        /// The offending key.
        key: String,
    },
    /// A message text was blank, too long, or carried control characters.
    InvalidText {
        /// Locale of the offending text.
        locale: String,
        /// Message key of the offending text.
        key: String,
    },
    /// A locale's key set differed from the default locale's key set.
    KeySetMismatch {
        /// The drifting locale.
        locale: String,
        /// Keys the default locale has but this locale lacks.
        missing: Vec<String>,
        /// Keys this locale has but the default locale lacks.
        unexpected: Vec<String>,
    },
    /// A translation used interpolation placeholders that differ from the
    /// default locale's text.
    PlaceholderMismatch {
        /// The drifting locale.
        locale: String,
        /// Message key of the drifting text.
        key: String,
    },
}

impl fmt::Display for PermissionLocalizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLocale { locale, error } => {
                write!(
                    f,
                    "permission localization locale '{locale}' is invalid: {error}"
                )
            }
            Self::DuplicateKey { key } => {
                write!(
                    f,
                    "permission localization message '{key}' is declared more than once"
                )
            }
            Self::DuplicateLocale { key, locale } => write!(
                f,
                "permission localization message '{key}' declares locale '{locale}' more than once"
            ),
            Self::MissingDefaultLocale { locale } => write!(
                f,
                "permission localization is missing default locale '{locale}'"
            ),
            Self::TooManyLocales { count } => write!(
                f,
                "permission localization declares {count} locales (max {MAX_LOCALES})"
            ),
            Self::TooManyMessages { count } => write!(
                f,
                "permission localization declares {count} messages (max {MAX_MESSAGES})"
            ),
            Self::EmptyTranslations { key } => {
                write!(
                    f,
                    "permission localization message '{key}' declares no translations"
                )
            }
            Self::InconsistentLocaleSpelling { first, second } => write!(
                f,
                "permission localization spells locale '{first}' also as '{second}'"
            ),
            Self::BundleTooLarge { locale, size } => write!(
                f,
                "permission localization locale '{locale}' is {size} UTF-16 units \
                 (max {MAX_BUNDLE_UTF16_UNITS})"
            ),
            Self::InvalidKey { key } => {
                write!(f, "permission localization message key '{key}' is invalid")
            }
            Self::InvalidText { locale, key } => write!(
                f,
                "permission localization message '{key}' has invalid '{locale}' text"
            ),
            Self::KeySetMismatch {
                locale,
                missing,
                unexpected,
            } => write!(
                f,
                "permission localization locale '{locale}' differs from the default locale \
                 (missing: {missing:?}, unexpected: {unexpected:?})"
            ),
            Self::PlaceholderMismatch { locale, key } => write!(
                f,
                "permission localization message '{key}' uses different placeholders in '{locale}'"
            ),
        }
    }
}

impl std::error::Error for PermissionLocalizationError {}

/// Validated, immutable permission label translations.
///
/// Construction guarantees: the default locale is present, every locale
/// carries exactly the default locale's key set with matching placeholders,
/// and every key and text satisfies the size and charset limits. The
/// revision is a SHA-256 over the normalized content, so equal revisions
/// imply identical messages regardless of declaration order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionLocalization {
    default_locale: LocaleTag,
    default_messages: BTreeMap<String, String>,
    /// Non-default locales keyed by their declared tag.
    other_locales: BTreeMap<LocaleTag, BTreeMap<String, String>>,
    revision: String,
}

impl PermissionLocalization {
    /// Builds a validated localization from static message declarations.
    ///
    /// # Errors
    ///
    /// Returns [`PermissionLocalizationError`] on the first malformed locale,
    /// duplicate key or locale, missing default locale, key-set drift,
    /// placeholder drift, or limit violation.
    pub fn from_messages<'a>(
        default_locale: &str,
        messages: impl IntoIterator<Item = &'a PermissionLocalizationMessage<'a>>,
    ) -> Result<Self, PermissionLocalizationError> {
        let default_locale = parse_locale(default_locale)?;
        let mut keys = BTreeSet::new();
        // Keyed by the ASCII-lowercased tag so `en` and `EN` are one locale;
        // the first declared spelling is kept as the canonical tag.
        let mut locales = BTreeMap::<String, (LocaleTag, BTreeMap<String, String>)>::new();

        for message in messages {
            validate_key(message.key)?;
            if !keys.insert(message.key) {
                return Err(PermissionLocalizationError::DuplicateKey {
                    key: message.key.to_string(),
                });
            }
            if message.translations.is_empty() {
                return Err(PermissionLocalizationError::EmptyTranslations {
                    key: message.key.to_string(),
                });
            }
            let mut declared = BTreeSet::new();
            for translation in message.translations {
                let locale = parse_locale(translation.locale)?;
                let folded = locale.as_str().to_ascii_lowercase();
                if !declared.insert(folded.clone()) {
                    return Err(PermissionLocalizationError::DuplicateLocale {
                        key: message.key.to_string(),
                        locale: locale.to_string(),
                    });
                }
                if !locales.contains_key(&folded) && locales.len() == MAX_LOCALES {
                    return Err(PermissionLocalizationError::TooManyLocales {
                        count: MAX_LOCALES + 1,
                    });
                }
                let (canonical, texts) = locales
                    .entry(folded)
                    .or_insert_with(|| (locale.clone(), BTreeMap::new()));
                if canonical.as_str() != locale.as_str() {
                    return Err(PermissionLocalizationError::InconsistentLocaleSpelling {
                        first: canonical.to_string(),
                        second: locale.to_string(),
                    });
                }
                validate_text(canonical, message.key, translation.text)?;
                texts.insert(message.key.to_string(), translation.text.to_string());
            }
        }

        let Some((default_locale, default_messages)) =
            locales.remove(&default_locale.as_str().to_ascii_lowercase())
        else {
            return Err(PermissionLocalizationError::MissingDefaultLocale {
                locale: default_locale.to_string(),
            });
        };
        if default_messages.len() > MAX_MESSAGES {
            return Err(PermissionLocalizationError::TooManyMessages {
                count: default_messages.len(),
            });
        }
        let other_locales: BTreeMap<_, _> = locales.into_values().collect();
        for (locale, messages) in &other_locales {
            validate_against_default(locale, messages, &default_messages)?;
        }
        for (locale, messages) in
            std::iter::once((&default_locale, &default_messages)).chain(other_locales.iter())
        {
            let size: usize = messages
                .iter()
                .map(|(key, text)| {
                    // An absurd pair of texts saturates to usize::MAX and then
                    // fails the bundle cap, which is the honest outcome.
                    key.encode_utf16()
                        .count()
                        .saturating_add(text.encode_utf16().count())
                })
                .sum();
            if size > MAX_BUNDLE_UTF16_UNITS {
                return Err(PermissionLocalizationError::BundleTooLarge {
                    locale: locale.to_string(),
                    size,
                });
            }
        }

        let revision = revision(&default_locale, &default_messages, &other_locales);
        Ok(Self {
            default_locale,
            default_messages,
            other_locales,
            revision,
        })
    }

    /// Locale served when no shipped locale matches a request.
    #[must_use]
    pub fn default_locale(&self) -> &LocaleTag {
        &self.default_locale
    }

    /// Deterministic content revision (lowercase hex SHA-256).
    #[must_use]
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// Default-locale text of `key`, if the key is declared.
    #[must_use]
    pub fn default_text(&self, key: &str) -> Option<&str> {
        self.default_messages.get(key).map(String::as_str)
    }

    /// Resolves the best shipped locale for a request: exact match, then each
    /// parent tag (`zh-CN` -> `zh`), then the default locale. Comparison
    /// ignores ASCII case.
    #[must_use]
    pub fn resolve_locale(&self, requested: &LocaleTag) -> &LocaleTag {
        self.resolve(requested).0
    }

    /// The complete message map of the locale resolved for `requested`.
    #[must_use]
    pub fn bundle(&self, requested: &LocaleTag) -> PermissionLocalizationBundle {
        let (resolved_locale, messages) = self.resolve(requested);
        PermissionLocalizationBundle {
            requested_locale: requested.clone(),
            resolved_locale: resolved_locale.clone(),
            revision: self.revision.clone(),
            messages: messages.clone(),
        }
    }

    fn resolve(&self, requested: &LocaleTag) -> (&LocaleTag, &BTreeMap<String, String>) {
        for candidate in requested.fallback_chain() {
            if self.default_locale.matches(candidate) {
                return (&self.default_locale, &self.default_messages);
            }
            if let Some(found) = self
                .other_locales
                .iter()
                .find(|(locale, _)| locale.matches(candidate))
            {
                return found;
            }
        }
        (&self.default_locale, &self.default_messages)
    }
}

/// Permission label translations resolved for one locale request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PermissionLocalizationBundle {
    /// Locale the client asked for, before fallback.
    pub requested_locale: LocaleTag,
    /// Shipped locale actually served after fallback resolution.
    pub resolved_locale: LocaleTag,
    /// Revision of the localization the messages belong to.
    pub revision: String,
    /// `label_i18n_key` to localized text for the resolved locale; always the
    /// complete key set.
    pub messages: BTreeMap<String, String>,
}

fn parse_locale(raw: &str) -> Result<LocaleTag, PermissionLocalizationError> {
    LocaleTag::parse(raw).map_err(|error| PermissionLocalizationError::InvalidLocale {
        locale: raw.to_string(),
        error,
    })
}

fn validate_key(key: &str) -> Result<(), PermissionLocalizationError> {
    let valid = !key.is_empty()
        && !RESERVED_KEYS.contains(&key)
        && key.len() <= MAX_MESSAGE_KEY_LEN
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    if valid {
        Ok(())
    } else {
        Err(PermissionLocalizationError::InvalidKey {
            key: key.to_string(),
        })
    }
}

fn validate_text(
    locale: &LocaleTag,
    key: &str,
    text: &str,
) -> Result<(), PermissionLocalizationError> {
    let valid = !text.trim().is_empty()
        && text.len() <= MAX_MESSAGE_TEXT_LEN
        && !text
            .chars()
            .any(|character| character.is_control() && character != '\n' && character != '\t');
    if valid {
        Ok(())
    } else {
        Err(PermissionLocalizationError::InvalidText {
            locale: locale.to_string(),
            key: key.to_string(),
        })
    }
}

fn validate_against_default(
    locale: &LocaleTag,
    messages: &BTreeMap<String, String>,
    default_messages: &BTreeMap<String, String>,
) -> Result<(), PermissionLocalizationError> {
    let missing: Vec<String> = default_messages
        .keys()
        .filter(|key| !messages.contains_key(*key))
        .cloned()
        .collect();
    let unexpected: Vec<String> = messages
        .keys()
        .filter(|key| !default_messages.contains_key(*key))
        .cloned()
        .collect();
    if !missing.is_empty() || !unexpected.is_empty() {
        return Err(PermissionLocalizationError::KeySetMismatch {
            locale: locale.to_string(),
            missing,
            unexpected,
        });
    }
    for (key, text) in messages {
        let default_text = default_messages.get(key).map_or("", String::as_str);
        if placeholders(text) != placeholders(default_text) {
            return Err(PermissionLocalizationError::PlaceholderMismatch {
                locale: locale.to_string(),
                key: key.clone(),
            });
        }
    }
    Ok(())
}

/// `{{name}}` interpolation placeholders used by a text.
fn placeholders(text: &str) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    let mut remaining = text;
    while let Some((_before, after)) = remaining.split_once("{{") {
        let Some((name, rest)) = after.split_once("}}") else {
            break;
        };
        let name = name.trim();
        if !name.is_empty() {
            found.insert(name);
        }
        remaining = rest;
    }
    found
}

/// SHA-256 over the normalized content: the default locale first, then the
/// other locales in tag order, each with its messages in key order and every
/// field NUL-terminated so adjacent fields cannot collide.
fn revision(
    default_locale: &LocaleTag,
    default_messages: &BTreeMap<String, String>,
    other_locales: &BTreeMap<LocaleTag, BTreeMap<String, String>>,
) -> String {
    let mut hasher = Sha256::new();
    for (locale, messages) in
        std::iter::once((default_locale, default_messages)).chain(other_locales.iter())
    {
        hasher.update(locale.as_str().as_bytes());
        hasher.update([0]);
        for (key, text) in messages {
            hasher.update(key.as_bytes());
            hasher.update([0]);
            hasher.update(text.as_bytes());
            hasher.update([0]);
        }
    }
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(raw: &str) -> LocaleTag {
        LocaleTag::parse(raw).expect("valid test locale")
    }

    const MESSAGES: &[PermissionLocalizationMessage<'static>] = &[
        crate::permission_message!("plugin.export", "Export", "导出"),
        crate::permission_message!(
            "plugin.summary";
            "en" => "Open {{name}}",
            "zh" => "打开 {{name}}",
        ),
    ];

    fn localization() -> PermissionLocalization {
        PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MESSAGES)
            .expect("valid localization")
    }

    #[test]
    fn resolves_exact_parent_and_default_locales() {
        let localization = localization();
        assert_eq!(localization.resolve_locale(&tag("zh")).as_str(), "zh");
        assert_eq!(localization.resolve_locale(&tag("zh-CN")).as_str(), "zh");
        assert_eq!(localization.resolve_locale(&tag("ZH-cn")).as_str(), "zh");
        assert_eq!(
            localization.resolve_locale(&tag("zh-Hant-TW")).as_str(),
            "zh"
        );
        assert_eq!(localization.resolve_locale(&tag("en-US")).as_str(), "en");
        assert_eq!(localization.resolve_locale(&tag("fr-FR")).as_str(), "en");
        assert_eq!(localization.resolve_locale(&tag("fr")).as_str(), "en");
        assert_eq!(localization.default_locale().as_str(), "en");
    }

    #[test]
    fn bundle_carries_requested_and_resolved_locales() {
        let localization = localization();
        let zh = localization.bundle(&tag("zh-CN"));
        assert_eq!(zh.requested_locale.as_str(), "zh-CN");
        assert_eq!(zh.resolved_locale.as_str(), "zh");
        assert_eq!(zh.revision, localization.revision());
        assert_eq!(
            zh.messages.get("plugin.export").map(String::as_str),
            Some("导出")
        );

        let fallback = localization.bundle(&tag("fr-FR"));
        assert_eq!(fallback.requested_locale.as_str(), "fr-FR");
        assert_eq!(fallback.resolved_locale.as_str(), "en");
        assert_eq!(
            fallback.messages.get("plugin.export").map(String::as_str),
            Some("Export")
        );
        assert_eq!(fallback.messages.len(), MESSAGES.len());
        assert_eq!(localization.default_text("plugin.export"), Some("Export"));
        assert_eq!(localization.default_text("plugin.missing"), None);
    }

    #[test]
    fn revision_is_deterministic_and_content_sensitive() {
        let forward = localization();
        let reverse =
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MESSAGES.iter().rev())
                .expect("valid");
        assert_eq!(forward.revision(), reverse.revision());
        assert_eq!(forward.revision().len(), 64);
        assert!(
            forward
                .revision()
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        );

        const CHANGED: &[PermissionLocalizationMessage<'static>] = &[
            crate::permission_message!("plugin.export", "Export", "导出全部"),
            crate::permission_message!("plugin.summary", "Open {{name}}", "打开 {{name}}"),
        ];
        let changed = PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, CHANGED)
            .expect("valid");
        assert_ne!(forward.revision(), changed.revision());
    }

    #[test]
    fn open_locale_form_supports_additional_locales() {
        const MESSAGES: &[PermissionLocalizationMessage<'static>] = &[crate::permission_message!(
            "plugin.export";
            "en" => "Export",
            "zh" => "导出",
            "ja" => "エクスポート",
        )];
        let localization =
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MESSAGES)
                .expect("valid");
        assert_eq!(localization.resolve_locale(&tag("ja-JP")).as_str(), "ja");
    }

    #[test]
    fn rejects_missing_default_locale() {
        const MESSAGES: &[PermissionLocalizationMessage<'static>] =
            &[crate::permission_message!("plugin.export"; "zh" => "导出")];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MESSAGES).unwrap_err(),
            PermissionLocalizationError::MissingDefaultLocale {
                locale: "en".to_string()
            }
        );
        assert!(matches!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, &[]).unwrap_err(),
            PermissionLocalizationError::MissingDefaultLocale { .. }
        ));
    }

    #[test]
    fn rejects_key_set_drift_in_either_direction() {
        const MISSING_ZH: &[PermissionLocalizationMessage<'static>] = &[
            crate::permission_message!("plugin.export", "Export", "导出"),
            crate::permission_message!("plugin.import"; "en" => "Import"),
        ];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MISSING_ZH)
                .unwrap_err(),
            PermissionLocalizationError::KeySetMismatch {
                locale: "zh".to_string(),
                missing: vec!["plugin.import".to_string()],
                unexpected: Vec::new(),
            }
        );

        const EXTRA_ZH: &[PermissionLocalizationMessage<'static>] = &[
            crate::permission_message!("plugin.export", "Export", "导出"),
            crate::permission_message!("plugin.import"; "zh" => "导入"),
        ];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, EXTRA_ZH).unwrap_err(),
            PermissionLocalizationError::KeySetMismatch {
                locale: "zh".to_string(),
                missing: Vec::new(),
                unexpected: vec!["plugin.import".to_string()],
            }
        );
    }

    #[test]
    fn rejects_messages_without_translations() {
        const EMPTY: &[PermissionLocalizationMessage<'static>] = &[
            crate::permission_message!("plugin.export", "Export", "导出"),
            PermissionLocalizationMessage::new("plugin.import", &[]),
        ];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, EMPTY).unwrap_err(),
            PermissionLocalizationError::EmptyTranslations {
                key: "plugin.import".to_string()
            }
        );
    }

    #[test]
    fn rejects_mixed_locale_spellings_in_any_order() {
        const MIXED: &[PermissionLocalizationMessage<'static>] = &[
            crate::permission_message!("plugin.export"; "en" => "Export", "zh" => "导出"),
            crate::permission_message!("plugin.import"; "en" => "Import", "ZH" => "导入"),
        ];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MIXED).unwrap_err(),
            PermissionLocalizationError::InconsistentLocaleSpelling {
                first: "zh".to_string(),
                second: "ZH".to_string(),
            }
        );
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, MIXED.iter().rev())
                .unwrap_err(),
            PermissionLocalizationError::InconsistentLocaleSpelling {
                first: "ZH".to_string(),
                second: "zh".to_string(),
            }
        );
    }

    #[test]
    fn enforces_bundle_size_in_utf16_units() {
        // 64 messages of key "k00".."k63" (3 units) plus 4093 units of text
        // fill the cap exactly; one more unit overflows it.
        fn table(last_text: &str) -> Vec<(String, String)> {
            let mut entries: Vec<(String, String)> = (0..63)
                .map(|index| (format!("k{index:02}"), "x".repeat(4_093)))
                .collect();
            entries.push(("k63".to_string(), last_text.to_string()));
            entries
        }
        fn build(
            entries: &[(String, String)],
        ) -> Result<PermissionLocalization, PermissionLocalizationError> {
            let translations: Vec<[PermissionLocalizationTranslation<'_>; 1]> = entries
                .iter()
                .map(|(_, text)| [PermissionLocalizationTranslation::new("en", text)])
                .collect();
            let messages: Vec<PermissionLocalizationMessage<'_>> = entries
                .iter()
                .zip(&translations)
                .map(|((key, _), translation)| PermissionLocalizationMessage::new(key, translation))
                .collect();
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, &messages)
        }
        assert_eq!(64 * (3 + 4_093), MAX_BUNDLE_UTF16_UNITS);

        build(&table(&"x".repeat(4_093))).expect("exactly at the cap is accepted");
        assert_eq!(
            build(&table(&format!("{}{}", "x".repeat(4_092), "😀"))).unwrap_err(),
            PermissionLocalizationError::BundleTooLarge {
                locale: "en".to_string(),
                size: MAX_BUNDLE_UTF16_UNITS + 1,
            },
            "an astral character counts as two UTF-16 units, as in JavaScript"
        );
    }

    #[test]
    fn rejects_duplicates() {
        const DUPLICATE_KEY: &[PermissionLocalizationMessage<'static>] = &[
            crate::permission_message!("plugin.export", "Export", "导出"),
            crate::permission_message!("plugin.export", "Export again", "再次导出"),
        ];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, DUPLICATE_KEY)
                .unwrap_err(),
            PermissionLocalizationError::DuplicateKey {
                key: "plugin.export".to_string()
            }
        );

        const DUPLICATE_LOCALE: &[PermissionLocalizationMessage<'static>] =
            &[crate::permission_message!("plugin.export"; "en" => "Export", "EN" => "Again")];
        assert!(matches!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, DUPLICATE_LOCALE)
                .unwrap_err(),
            PermissionLocalizationError::DuplicateLocale { .. }
        ));
    }

    #[test]
    fn rejects_placeholder_drift() {
        const DRIFT: &[PermissionLocalizationMessage<'static>] = &[crate::permission_message!(
            "plugin.summary",
            "Open {{name}}",
            "打开 {{path}}"
        )];
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, DRIFT).unwrap_err(),
            PermissionLocalizationError::PlaceholderMismatch {
                locale: "zh".to_string(),
                key: "plugin.summary".to_string(),
            }
        );
        assert_eq!(
            placeholders("{{ a }} and {{b}} {{}} {{open"),
            BTreeSet::from(["a", "b"])
        );
    }

    #[test]
    fn rejects_invalid_keys_texts_and_locales() {
        for key in [
            "",
            "__proto__",
            "constructor",
            "prototype",
            "has space",
            "slash/key",
            "colon:key",
            &"k".repeat(MAX_MESSAGE_KEY_LEN + 1),
        ] {
            let translations = [PermissionLocalizationTranslation::new("en", "Text")];
            let messages = [PermissionLocalizationMessage::new(key, &translations)];
            assert!(
                matches!(
                    PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, &messages)
                        .unwrap_err(),
                    PermissionLocalizationError::InvalidKey { .. }
                ),
                "{key:?} must be rejected"
            );
        }

        let long_text = "x".repeat(MAX_MESSAGE_TEXT_LEN + 1);
        for text in ["", "   ", "bell\u{7}", long_text.as_str()] {
            let translations = [PermissionLocalizationTranslation::new("en", text)];
            let messages = [PermissionLocalizationMessage::new(
                "plugin.export",
                &translations,
            )];
            assert!(matches!(
                PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, &messages)
                    .unwrap_err(),
                PermissionLocalizationError::InvalidText { .. }
            ));
        }

        const INVALID_LOCALE: &[PermissionLocalizationMessage<'static>] =
            &[crate::permission_message!("plugin.export"; "en_US" => "Export")];
        assert!(matches!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, INVALID_LOCALE)
                .unwrap_err(),
            PermissionLocalizationError::InvalidLocale { .. }
        ));
        assert!(matches!(
            PermissionLocalization::from_messages("not a locale", MESSAGES).unwrap_err(),
            PermissionLocalizationError::InvalidLocale { .. }
        ));
    }

    #[test]
    fn rejects_locale_and_message_budget_overflow() {
        let locales: Vec<String> = (0..=MAX_LOCALES)
            .map(|index| format!("en-x{index}"))
            .collect();
        let translations: Vec<PermissionLocalizationTranslation<'_>> = locales
            .iter()
            .map(|locale| PermissionLocalizationTranslation::new(locale, "Text"))
            .collect();
        let messages = [PermissionLocalizationMessage::new(
            "plugin.export",
            &translations,
        )];
        assert!(matches!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, &messages)
                .unwrap_err(),
            PermissionLocalizationError::TooManyLocales { .. }
        ));

        let keys: Vec<String> = (0..=MAX_MESSAGES)
            .map(|index| format!("plugin.k{index}"))
            .collect();
        let translation = [PermissionLocalizationTranslation::new("en", "Text")];
        let messages: Vec<PermissionLocalizationMessage<'_>> = keys
            .iter()
            .map(|key| PermissionLocalizationMessage::new(key, &translation))
            .collect();
        assert_eq!(
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, &messages)
                .unwrap_err(),
            PermissionLocalizationError::TooManyMessages {
                count: MAX_MESSAGES + 1
            }
        );
    }

    #[test]
    fn error_display_forms_render() {
        let errors = [
            PermissionLocalizationError::InvalidLocale {
                locale: "x_".to_string(),
                error: LocaleTagError::Empty,
            },
            PermissionLocalizationError::DuplicateKey {
                key: "k".to_string(),
            },
            PermissionLocalizationError::DuplicateLocale {
                key: "k".to_string(),
                locale: "en".to_string(),
            },
            PermissionLocalizationError::MissingDefaultLocale {
                locale: "en".to_string(),
            },
            PermissionLocalizationError::TooManyLocales { count: 33 },
            PermissionLocalizationError::TooManyMessages { count: 513 },
            PermissionLocalizationError::EmptyTranslations {
                key: "k".to_string(),
            },
            PermissionLocalizationError::InconsistentLocaleSpelling {
                first: "zh".to_string(),
                second: "ZH".to_string(),
            },
            PermissionLocalizationError::BundleTooLarge {
                locale: "en".to_string(),
                size: MAX_BUNDLE_UTF16_UNITS + 1,
            },
            PermissionLocalizationError::InvalidKey {
                key: "k k".to_string(),
            },
            PermissionLocalizationError::InvalidText {
                locale: "en".to_string(),
                key: "k".to_string(),
            },
            PermissionLocalizationError::KeySetMismatch {
                locale: "zh".to_string(),
                missing: vec!["k".to_string()],
                unexpected: Vec::new(),
            },
            PermissionLocalizationError::PlaceholderMismatch {
                locale: "zh".to_string(),
                key: "k".to_string(),
            },
        ];
        for error in errors {
            assert!(!error.to_string().is_empty());
        }
    }
}
