use super::*;
use crate::config::texture_preview::{
    TexturePreviewBackground, TexturePreviewEngine, TexturePreviewQualityProfile,
};

#[test]
fn file_name_changes_when_render_parameters_change() {
    let mut spec = TexturePreviewSpec {
        engine: TexturePreviewEngine::Skin3d,
        profile: TexturePreviewQualityProfile::Default,
        width: 430,
        height: 430,
        background: TexturePreviewBackground::Transparent,
        show_outer_layer: true,
        scale: 11.5,
        pitch: 30.0,
        front_yaw: -45.0,
        back_yaw: 135.0,
        spacing_3d: 35.0,
        x_offset: 0.0,
        y_offset: -24.0,
        center_y: 0.56,
        supersampling: 2,
        padding_2d: 24,
        spacing_2d: 35,
    };
    let first = preview_file_name(&spec, MinecraftTextureModel::Slim);
    spec.pitch = 25.0;
    let second = preview_file_name(&spec, MinecraftTextureModel::Slim);

    assert_ne!(first, second);
    assert!(first.starts_with("skin-3d-slim-"));
    assert!(first.ends_with(".png"));
}
