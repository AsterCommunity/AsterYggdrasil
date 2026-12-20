use super::*;
use crate::types::locale::LocaleTag;

/// A translated built-in key, so extra-descriptor tests exercise the
/// invariant under test instead of tripping the translation check.
const TRANSLATED_KEY: &str = "admin.users.bans.scope.texture_upload";

#[test]
fn builtin_ids_are_valid() {
    for descriptor in BUILTIN_DESCRIPTORS {
        let parsed = PermissionId::new(descriptor.id.as_str()).expect("builtin id must be valid");
        assert_eq!(&parsed, &descriptor.id);
        assert_eq!(parsed.kind(), descriptor.kind);
        assert!(parsed.is_builtin());
        assert!(descriptor.id.as_str().len() <= PERMISSION_ID_MAX_LEN);
    }
}

#[test]
fn builtin_ids_are_unique() {
    let mut ids: Vec<String> = BUILTIN_DESCRIPTORS
        .iter()
        .map(|descriptor| descriptor.id.as_str().to_string())
        .collect();
    ids.sort_unstable();
    let count = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), count, "builtin ids must be unique");
}

#[test]
fn parses_builtin_namespace_variants() {
    let id = PermissionId::new("com.example.plugin.permission.admin.dashboard")
        .expect("third-party permission id must parse");
    assert_eq!(id.kind(), PermissionKind::AdminArea);
    assert!(!id.is_builtin());

    let capability = PermissionId::new("com.example.plugin.capability.rendering.export_hd")
        .expect("third-party capability id must parse");
    assert_eq!(capability.kind(), PermissionKind::Capability);
}

#[test]
fn rejects_invalid_identifiers() {
    assert_eq!(PermissionId::new("").unwrap_err(), PermissionIdError::Empty);
    assert!(matches!(
        PermissionId::new("a".repeat(PERMISSION_ID_MAX_LEN + 1)).unwrap_err(),
        PermissionIdError::TooLong { .. }
    ));
    assert_eq!(
        PermissionId::new("yggdrasil_access").unwrap_err(),
        PermissionIdError::MissingNamespace
    );
    assert_eq!(
        PermissionId::new("com.example.permission.admin")
            .ok()
            .map(|id| id.as_str().to_string()),
        Some("com.example.permission.admin".to_string())
    );
    assert!(matches!(
        PermissionId::new("com.example.permission.").unwrap_err(),
        PermissionIdError::InvalidSegment { .. }
    ));
    assert!(matches!(
        PermissionId::new("com.Example.capability.render").unwrap_err(),
        PermissionIdError::InvalidSegment { .. }
    ));
    assert!(matches!(
        PermissionId::new("com.example.capability..render").unwrap_err(),
        PermissionIdError::InvalidSegment { .. }
    ));
    assert!(matches!(
        PermissionId::new("com.example.capability.1render").unwrap_err(),
        PermissionIdError::InvalidSegment { .. }
    ));
    assert!(matches!(
        PermissionId::new("com.permission.example.capability.admin").unwrap_err(),
        PermissionIdError::AmbiguousNamespace
    ));
    assert!(matches!(
        PermissionId::new("example.capability.render").unwrap_err(),
        PermissionIdError::InvalidSegment { .. }
    ));
}

#[test]
fn accepts_boundary_len() {
    let id = PermissionId::new("a_.b.capability.render").expect("two-segment ns must parse");
    assert_eq!(id.kind(), PermissionKind::Capability);
}

#[test]
fn builtin_registry_holds_all_builtins() {
    let registry = PermissionRegistry::builtin().expect("built-in registry is valid");
    assert_eq!(registry.len(), BUILTIN_DESCRIPTORS.len());
    for descriptor in BUILTIN_DESCRIPTORS {
        assert!(registry.contains(&descriptor.id));
        assert_eq!(registry.get(&descriptor.id), Some(&descriptor));
    }
    let labels: BTreeMap<&str, &str> = registry
        .labeled()
        .map(|(descriptor, label)| (descriptor.id.as_str(), label))
        .collect();
    assert_eq!(
        labels.get(capability::texture::UPLOAD.as_str()).copied(),
        Some("Texture upload and wardrobe")
    );
    assert_eq!(labels.len(), BUILTIN_DESCRIPTORS.len());
    assert_eq!(registry.by_kind(PermissionKind::AdminArea).count(), 6);
    assert_eq!(registry.by_kind(PermissionKind::Capability).count(), 5);
}

#[test]
fn registry_rejects_duplicate_ids() {
    let id = PermissionId::new("com.example.plugin.capability.rendering.export").expect("valid");
    let descriptor = || PermissionDescriptor {
        id: id.clone(),
        kind: PermissionKind::Capability,
        label_i18n_key: TRANSLATED_KEY,
        group: "x",
    };
    let error = PermissionRegistry::new(vec![descriptor(), descriptor()]).unwrap_err();
    assert!(
        matches!(error, PermissionRegistryError::Duplicate { ref id } if id.as_str() == "com.example.plugin.capability.rendering.export")
    );
}

#[test]
fn registry_rejects_kind_mismatch() {
    let id = PermissionId::new("com.example.plugin.capability.rendering.export").expect("valid");
    let error = PermissionRegistry::new(vec![PermissionDescriptor {
        id,
        kind: PermissionKind::AdminArea,
        label_i18n_key: TRANSLATED_KEY,
        group: "x",
    }])
    .unwrap_err();
    assert!(matches!(
        error,
        PermissionRegistryError::KindMismatch {
            declared: PermissionKind::AdminArea,
            ..
        }
    ));
}

#[test]
fn registry_rejects_reserved_namespace() {
    let id = PermissionId::new("com.astercosm.yggdrasil.capability.sneaky.bypass")
        .expect("valid syntax");
    let error = PermissionRegistry::new(vec![PermissionDescriptor {
        id,
        kind: PermissionKind::Capability,
        label_i18n_key: TRANSLATED_KEY,
        group: "x",
    }])
    .unwrap_err();
    assert!(matches!(
        error,
        PermissionRegistryError::ReservedNamespace { .. }
    ));
}

#[test]
fn error_and_kind_display_forms_render() {
    let errors: Vec<PermissionIdError> = vec![
        PermissionIdError::Empty,
        PermissionIdError::TooLong { len: 300 },
        PermissionIdError::MissingNamespace,
        PermissionIdError::AmbiguousNamespace,
        PermissionIdError::InvalidSegment {
            segment: "Bad".to_string(),
        },
    ];
    for error in errors {
        assert!(!error.to_string().is_empty());
    }

    let registry_errors: Vec<PermissionRegistryError> = vec![
        PermissionRegistryError::Duplicate {
            id: permission::admin::USERS,
        },
        PermissionRegistryError::KindMismatch {
            id: capability::texture::UPLOAD,
            declared: PermissionKind::AdminArea,
        },
        PermissionRegistryError::ReservedNamespace {
            id: capability::texture::UPLOAD,
        },
        PermissionRegistryError::Localization(PermissionLocalizationError::MissingDefaultLocale {
            locale: "en".to_string(),
        }),
        PermissionRegistryError::MissingLabelTranslation {
            id: capability::texture::UPLOAD,
            key: "missing.key",
        },
    ];
    for error in registry_errors {
        assert!(!error.to_string().is_empty());
    }

    assert_eq!(PermissionKind::AdminArea.as_str(), "admin_area");
    assert_eq!(PermissionKind::Capability.as_str(), "capability");
    assert_eq!(PermissionKind::AdminArea.to_string(), "admin_area");
    assert_eq!(PermissionKind::Capability.to_string(), "capability");
}

#[test]
fn builtin_constructor_also_runs_at_runtime() {
    // `builtin` is a const fn evaluated at compile time for the built-in
    // table; calling it at runtime keeps the wrapper counted by coverage.
    let id = PermissionId::builtin("com.example.runtime.capability.render");
    assert_eq!(id.as_str(), "com.example.runtime.capability.render");
    assert_eq!(id.kind(), PermissionKind::Capability);
}

#[test]
fn registry_length_helpers_report_builtins() {
    let registry = PermissionRegistry::builtin().expect("built-in registry");
    assert!(!registry.is_empty());
    assert!(registry.all().next().is_some());
}

#[test]
fn lookalike_namespaces_stay_external() {
    let lookalike =
        PermissionId::new("com.astercosm.yggdrasil2.capability.export").expect("valid syntax");
    assert!(!lookalike.is_builtin());
    let registry = PermissionRegistry::new(vec![PermissionDescriptor {
        id: lookalike.clone(),
        kind: PermissionKind::Capability,
        label_i18n_key: TRANSLATED_KEY,
        group: "plugin",
    }])
    .expect("look-alike namespace must not be treated as reserved");
    assert!(registry.contains(&lookalike));
}

#[test]
fn registry_accepts_foreign_namespace() {
    let id = PermissionId::new("com.example.plugin.capability.rendering.export").expect("valid");
    let registry = PermissionRegistry::new(vec![PermissionDescriptor {
        id: id.clone(),
        kind: PermissionKind::Capability,
        label_i18n_key: TRANSLATED_KEY,
        group: "plugin",
    }])
    .expect("foreign namespace descriptor must register");
    assert!(registry.contains(&id));
    assert_eq!(registry.len(), BUILTIN_DESCRIPTORS.len() + 1);
}

#[test]
fn builtin_messages_translate_every_builtin_label_in_every_locale() {
    let registry = PermissionRegistry::builtin().expect("built-in registry");
    let localization = registry.localization();
    for locale in ["en", "zh"] {
        let bundle = localization.bundle(&LocaleTag::parse(locale).expect("valid"));
        assert_eq!(bundle.resolved_locale.as_str(), locale);
        for descriptor in BUILTIN_DESCRIPTORS {
            assert!(
                bundle.messages.contains_key(descriptor.label_i18n_key),
                "{locale} lacks {}",
                descriptor.label_i18n_key
            );
        }
    }
    // Every built-in message backs a descriptor; orphaned keys would mean
    // the table drifted from the descriptors.
    assert_eq!(BUILTIN_PERMISSION_MESSAGES.len(), BUILTIN_DESCRIPTORS.len());
}

#[test]
fn registry_rejects_untranslated_extra_descriptor() {
    let id = PermissionId::new("com.example.plugin.capability.rendering.export").expect("valid");
    let error = PermissionRegistry::new(vec![PermissionDescriptor {
        id: id.clone(),
        kind: PermissionKind::Capability,
        label_i18n_key: "plugin.rendering.export",
        group: "plugin",
    }])
    .unwrap_err();
    assert_eq!(
        error,
        PermissionRegistryError::MissingLabelTranslation {
            id,
            key: "plugin.rendering.export",
        }
    );
}

#[test]
fn registry_construction_fails_when_a_builtin_label_is_untranslated() {
    // Drop the table entry of one built-in descriptor: startup must fail
    // instead of serving the raw key.
    let messages: Vec<PermissionLocalizationMessage<'static>> = BUILTIN_PERMISSION_MESSAGES
        .iter()
        .copied()
        .filter(|message| message.key != TRANSLATED_KEY)
        .collect();
    let error =
        PermissionRegistry::from_tables(&BUILTIN_DESCRIPTORS, &messages, Vec::new()).unwrap_err();
    assert_eq!(
        error,
        PermissionRegistryError::MissingLabelTranslation {
            id: capability::texture::UPLOAD,
            key: TRANSLATED_KEY,
        }
    );
}

#[test]
fn registry_construction_fails_when_a_locale_misses_a_translation() {
    const EN_ONLY: PermissionLocalizationMessage<'static> = crate::permission_message!(
        "admin.users.bans.scope.texture_upload";
        "en" => "Texture upload and wardrobe",
    );
    let mut messages: Vec<PermissionLocalizationMessage<'static>> =
        BUILTIN_PERMISSION_MESSAGES.to_vec();
    for message in &mut messages {
        if message.key == TRANSLATED_KEY {
            *message = EN_ONLY;
        }
    }
    let error =
        PermissionRegistry::from_tables(&BUILTIN_DESCRIPTORS, &messages, Vec::new()).unwrap_err();
    assert_eq!(
        error,
        PermissionRegistryError::Localization(PermissionLocalizationError::KeySetMismatch {
            locale: "zh".to_string(),
            missing: vec![TRANSLATED_KEY.to_string()],
            unexpected: Vec::new(),
        })
    );
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn registry_construction_fails_without_default_locale() {
    const ZH_ONLY: &[PermissionLocalizationMessage<'static>] =
        &[crate::permission_message!("admin.users.operatorScope.users"; "zh" => "用户管理")];
    let error =
        PermissionRegistry::from_tables(&BUILTIN_DESCRIPTORS, ZH_ONLY, Vec::new()).unwrap_err();
    assert_eq!(
        error,
        PermissionRegistryError::Localization(PermissionLocalizationError::MissingDefaultLocale {
            locale: "en".to_string()
        })
    );
}
