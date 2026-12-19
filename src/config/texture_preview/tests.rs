use super::{
    RuntimeTexturePreviewPolicy, TexturePreviewBackground, TexturePreviewEngine,
    TexturePreviewQualityProfile,
};
use crate::config::test_support::snapshot;
use crate::config::texture_preview::{
    TEXTURE_PREVIEW_3D_SCALE, TEXTURE_PREVIEW_3D_SUPERSAMPLING, TEXTURE_PREVIEW_ENGINE,
    TEXTURE_PREVIEW_PROFILE, TEXTURE_PREVIEW_WIDTH,
};

#[test]
fn backgrounds_read_aliases_and_hex_and_store_the_wire_form() {
    for (input, stored) in [
        ("none", "transparent"),
        (" White ", "#ffffffff"),
        ("#102030", "#102030ff"),
        ("#10203040", "#10203040"),
    ] {
        let background: TexturePreviewBackground = input.parse().unwrap();
        assert_eq!(background.to_string(), stored, "{input}");
    }
    for refused in ["#12345", "#gggggg", "blue", "#ééé"] {
        assert!(
            refused.parse::<TexturePreviewBackground>().is_err(),
            "{refused}"
        );
    }
}

#[test]
fn engines_and_profiles_read_names_and_aliases() {
    assert_eq!("3D".parse(), Ok(TexturePreviewEngine::Skin3d));
    assert_eq!(
        " Quality ".parse(),
        Ok(TexturePreviewQualityProfile::Quality)
    );
    assert!("skin-4d".parse::<TexturePreviewEngine>().is_err());
    // Forge #890 dropped the one-item-array compat: every array shape is malformed now,
    // single item or not.
    assert!(r#"["skin-2d"]"#.parse::<TexturePreviewEngine>().is_err());
    assert!(r#"["fast","quality"]"#.parse::<TexturePreviewQualityProfile>().is_err());
}

#[test]
fn the_profile_sets_supersampling_until_another_factor_is_stored() {
    let fast =
        RuntimeTexturePreviewPolicy::build(&snapshot(&[(TEXTURE_PREVIEW_PROFILE.key(), "fast")]))
            .unwrap();
    assert_eq!(fast.spec.supersampling, 1);
    let explicit = RuntimeTexturePreviewPolicy::build(&snapshot(&[
        (TEXTURE_PREVIEW_PROFILE.key(), "fast"),
        (TEXTURE_PREVIEW_3D_SUPERSAMPLING.key(), "4"),
    ]))
    .unwrap();
    assert_eq!(explicit.spec.supersampling, 4);
}

#[test]
fn the_policy_reads_the_stored_values_and_refuses_invalid_ones() {
    let policy = RuntimeTexturePreviewPolicy::build(&snapshot(&[
        (TEXTURE_PREVIEW_ENGINE.key(), "skin-2d"),
        (TEXTURE_PREVIEW_WIDTH.key(), "256"),
        (TEXTURE_PREVIEW_3D_SCALE.key(), "9.5"),
    ]))
    .unwrap();
    assert_eq!(policy.spec.engine, TexturePreviewEngine::Skin2d);
    assert_eq!(policy.spec.width, 256);
    assert!((policy.spec.scale - 9.5).abs() < f32::EPSILON);
    for (key, value) in [
        (TEXTURE_PREVIEW_WIDTH.key(), "0"),
        (TEXTURE_PREVIEW_3D_SCALE.key(), "NaN"),
        (TEXTURE_PREVIEW_3D_SUPERSAMPLING.key(), "5"),
    ] {
        let error = RuntimeTexturePreviewPolicy::build(&snapshot(&[(key, value)])).unwrap_err();
        assert_eq!(error.key(), key);
    }
}
