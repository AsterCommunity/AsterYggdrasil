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
    /// Confirm target schema and data writes without an interactive prompt.
    #[arg(long, env = "ASTER_CLI_YES", default_value_t = false)]
    pub yes: bool,
}
