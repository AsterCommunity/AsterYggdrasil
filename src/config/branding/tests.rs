use super::{
    BRANDING_DESCRIPTION, BRANDING_TITLE, BRANDING_WORDMARK_DARK_URL, BrandingAssetUrl,
    BrandingTitle, DEFAULT_BRANDING_DESCRIPTION, DEFAULT_BRANDING_FAVICON_URL,
    DEFAULT_BRANDING_TITLE, SiteBranding,
};
use crate::config::test_support::snapshot;

#[test]
fn missing_and_empty_values_read_as_the_defaults() {
    for values in [
        snapshot(&[]),
        snapshot(&[
            (BRANDING_TITLE.key(), "   "),
            (BRANDING_DESCRIPTION.key(), ""),
        ]),
    ] {
        let branding = SiteBranding::build(&values).unwrap();
        assert_eq!(branding.title, DEFAULT_BRANDING_TITLE.as_str());
        assert_eq!(branding.description, DEFAULT_BRANDING_DESCRIPTION.as_str());
        assert_eq!(branding.favicon_url, DEFAULT_BRANDING_FAVICON_URL.as_str());
        assert_eq!(branding.wordmark_dark_url, "");
    }
}

/// The pre-adoption fixture's title and description (MANIFEST §13) read back unchanged.
#[test]
fn stored_values_are_read_trimmed() {
    let branding = SiteBranding::build(&snapshot(&[
        (BRANDING_TITLE.key(), " Seed Craft Test Site "),
        (
            BRANDING_DESCRIPTION.key(),
            "Fixture skin site for the Forge adoption migration",
        ),
        (BRANDING_WORDMARK_DARK_URL.key(), "/assets/dark.svg"),
    ]))
    .unwrap();
    assert_eq!(branding.title, "Seed Craft Test Site");
    assert_eq!(
        branding.description,
        "Fixture skin site for the Forge adoption migration"
    );
    assert_eq!(branding.wordmark_dark_url, "/assets/dark.svg");
}

#[test]
fn a_legacy_template_description_reads_as_the_default() {
    let branding = SiteBranding::build(&snapshot(&[(
        BRANDING_DESCRIPTION.key(),
        "Reusable Aster service foundation",
    )]))
    .unwrap();
    assert_eq!(branding.description, DEFAULT_BRANDING_DESCRIPTION.as_str());
}

#[test]
fn titles_and_asset_urls_keep_their_rules() {
    assert!("a\u{7}b".parse::<BrandingTitle>().is_err());
    assert!("x".repeat(121).parse::<BrandingTitle>().is_err());
    for refused in [
        "https://cdn.example.com/icon 1.svg",
        "javascript:alert(1)",
        "icons/favicon.svg",
    ] {
        assert!(refused.parse::<BrandingAssetUrl>().is_err(), "{refused}");
    }
    assert_eq!(
        " https://cdn.example.com/icon.svg "
            .parse::<BrandingAssetUrl>()
            .unwrap()
            .as_str(),
        "https://cdn.example.com/icon.svg"
    );
}
