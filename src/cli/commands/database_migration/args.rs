use aster_forge_crypto::MasterKey;
use clap::Args;

#[derive(Debug, Clone, Args)]
pub struct DatabaseMigrateArgs {
    /// Existing source database to read. ASTER_CLI_SOURCE_DATABASE_URL is an alternative input and must contain the complete URL.
    #[arg(long, env = "ASTER_CLI_SOURCE_DATABASE_URL", hide_env_values = true)]
    pub source_database_url: String,
    /// Target database to initialize and write.
    #[arg(long, env = "ASTER_CLI_TARGET_DATABASE_URL", hide_env_values = true)]
    pub target_database_url: String,
    #[arg(long, env = "ASTER_CLI_DRY_RUN", default_value_t = false)]
    pub dry_run: bool,
    #[arg(long, env = "ASTER_CLI_VERIFY_ONLY", default_value_t = false)]
    pub verify_only: bool,
    /// The instance's `secrets.master_key`: the target's migrations seal with it, so the server
    /// that serves the target must use the same key. ASTER_CLI_MASTER_KEY is an alternative input.
    #[arg(
        long,
        env = "ASTER_CLI_MASTER_KEY",
        hide_env_values = true,
        value_parser = parse_master_key
    )]
    pub master_key: MasterKey,
    /// Confirm target schema and data writes without an interactive prompt.
    #[arg(long, env = "ASTER_CLI_YES", default_value_t = false)]
    pub yes: bool,
}

/// A sample value shipped in config.example.toml, or a weak, padded or malformed key, is refused
/// before anything connects; the error never carries the key.
fn parse_master_key(value: &str) -> Result<MasterKey, String> {
    if crate::config::secrets::is_published_sample(value) {
        return Err(
            "--master-key (ASTER_CLI_MASTER_KEY) is a sample value shipped in config.example.toml; \
             pass the instance's own secrets.master_key"
                .to_owned(),
        );
    }
    MasterKey::new(value).map_err(|problem| problem.to_string())
}

#[cfg(test)]
mod tests;
