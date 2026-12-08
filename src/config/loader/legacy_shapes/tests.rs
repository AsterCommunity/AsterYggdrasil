use super::*;
use config::{File, FileFormat};

fn refusal(toml: &str) -> Option<String> {
    let raw = RawConfig::builder()
        .add_source(File::from_str(toml, FileFormat::Toml))
        .build()
        .unwrap();
    refuse_earlier_shapes(&raw, Path::new("/srv/data/config.toml"))
        .err()
        .map(|error| error.message().to_owned())
}

#[test]
fn the_current_shape_and_a_missing_section_pass() {
    assert_eq!(refusal(""), None);
    assert_eq!(
        refusal(
            "[logging]\nlevel = \"info\"\n\n[[logging.outputs]]\nkind = \"console\"\nformat = \"text\"\n"
        ),
        None
    );
}

#[test]
fn the_generated_earlier_defaults_map_to_one_text_console() {
    let message = refusal(
        "[logging]\nlevel = \"info\"\nformat = \"text\"\nfile = \"\"\nenable_rotation = true\nmax_backups = 5\n",
    )
    .unwrap();
    assert!(message.starts_with(
        "logging.format, logging.file, logging.enable_rotation, logging.max_backups in \
         '/srv/data/config.toml' (or ASTER__LOGGING__* overrides) belong to the earlier \
         [logging] shape"
    ));
    assert!(
        message.ends_with(
            "the equivalent outputs:\n\n[[logging.outputs]]\nkind = \"console\"\nformat = \"text\"\n\
             \nSee the upgrade checklist in the deployment docs."
        ),
        "{message}"
    );
}

#[test]
fn a_rotated_json_file_keeps_its_path_format_and_backups() {
    let message =
        refusal("[logging]\nformat = \"json\"\nfile = \"logs/a \\\"b\\\".log\"\nmax_backups = 9\n")
            .unwrap();
    assert!(message.starts_with("logging.format, logging.file, logging.max_backups in"));
    assert!(
        message.contains(
            "[[logging.outputs]]\nkind = \"file\"\npath = \"logs/a \\\"b\\\".log\"\n\
             format = \"json\"\nrotation = \"daily\"\nretention = 9\n\
             # To keep console output as well, add:\n"
        ),
        "{message}"
    );
}

#[test]
fn an_unrotated_file_gets_no_retention() {
    let message =
        refusal("[logging]\nfile = \"logs/aster.log\"\nenable_rotation = false\nmax_backups = 3\n")
            .unwrap();
    assert!(
        message.contains(
            "kind = \"file\"\npath = \"logs/aster.log\"\nformat = \"text\"\nrotation = \"never\"\n#"
        ),
        "{message}"
    );
    assert!(!message.contains("retention ="), "{message}");
}

#[test]
fn zero_backups_has_no_retention_equivalent() {
    let message = refusal("[logging]\nfile = \"logs/aster.log\"\nmax_backups = 0\n").unwrap();
    assert!(
        message.contains(
            "rotation = \"daily\"\n# max_backups = 0 has no equivalent: retention keeps at least 1 file\n"
        ),
        "{message}"
    );
}

#[test]
fn the_snippet_parses_as_the_current_logging_section() {
    let message = refusal(
        "[logging]\nformat = \"json\"\nfile = \"logs/aster.log\"\nenable_rotation = true\nmax_backups = 7\n",
    )
    .unwrap();
    let snippet = message
        .split_once("outputs:\n\n")
        .and_then(|(_, rest)| rest.split_once("\nSee the upgrade checklist"))
        .map(|(snippet, _)| snippet)
        .unwrap();
    let parsed: toml::Table = toml::from_str(&format!("[logging]\n{snippet}")).unwrap();
    let logging: aster_forge_logging::LoggingConfig = parsed["logging"].clone().try_into().unwrap();
    assert_eq!(logging.outputs.len(), 1);
    logging.validate().unwrap();
}

#[test]
fn only_an_exact_json_format_was_json() {
    for format in ["JSON", " json", "pretty"] {
        let message = refusal(&format!("[logging]\nformat = {format:?}\n")).unwrap();
        assert!(message.contains("format = \"text\""), "{format}: {message}");
    }
}
