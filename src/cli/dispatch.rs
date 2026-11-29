//! Root command parsing and operational command dispatch.

use super::CommandOutcome;
use super::app::{RootCli, RootCommand};
use std::io;

/// Parses the resolved command into server startup or a finished exit status.
pub(super) async fn execute(cli: RootCli) -> io::Result<CommandOutcome> {
    match cli.command {
        Some(RootCommand::Version { json }) => {
            let info =
                super::commands::build_info::render_build_info(json).map_err(io::Error::other)?;
            use std::io::Write;
            writeln!(io::stdout().lock(), "{info}")?;
            return Ok(CommandOutcome::Exit(0));
        }
        Some(RootCommand::HashPassword) => {
            return Ok(match super::commands::hash_password::execute().await {
                Ok(hash) => {
                    println!("{hash}");
                    CommandOutcome::Exit(0)
                }
                #[cfg(feature = "operations-cli")]
                Err(super::common::error::CliError::Canceled) => {
                    eprintln!("\nCanceled.");
                    CommandOutcome::Exit(130)
                }
                Err(super::common::error::CliError::Failed(error)) => {
                    eprintln!("{error}");
                    CommandOutcome::Exit(1)
                }
            });
        }
        #[cfg(feature = "operations-cli")]
        Some(RootCommand::DatabaseMigrate {
            args,
            output_format,
        }) => {
            use std::io::Write;
            if !args.dry_run
                && !args.verify_only
                && let Err(error) = super::common::terminal::confirm_write(
                    "Apply schema migrations and copy data to the target?",
                    args.yes,
                )
            {
                let canceled = matches!(error, super::common::error::CliError::Canceled);
                let error = match error {
                    super::common::error::CliError::Canceled => {
                        crate::errors::AsterError::validation_error("canceled")
                    }
                    super::common::error::CliError::Failed(error) => error,
                };
                writeln!(
                    io::stderr().lock(),
                    "{}",
                    super::commands::database_migration::render::render_database_migration_error(
                        output_format,
                        &error
                    )
                )?;
                return Ok(CommandOutcome::Exit(if canceled { 130 } else { 1 }));
            }
            match super::commands::database_migration::execute::execute_database_migration(&args)
                .await
            {
                Ok(report) => {
                    let rendered = super::commands::database_migration::render::render_database_migration_success(
                        output_format,
                        &report,
                    );
                    writeln!(io::stdout().lock(), "{rendered}")?;
                    return Ok(CommandOutcome::Exit(0));
                }
                Err(error) => {
                    let rendered = super::commands::database_migration::render::render_database_migration_error(
                        output_format,
                        &error,
                    );
                    writeln!(io::stderr().lock(), "{rendered}")?;
                    return Ok(CommandOutcome::Exit(1));
                }
            }
        }
        Some(RootCommand::Serve { .. }) | None => {}
    }
    let role = match cli.command {
        Some(RootCommand::Serve { role }) => role,
        _ => crate::runtime::role::ServeRole::All,
    };
    let location = crate::config::loader::ConfigLocation::resolve(
        cli.config_file.as_deref(),
        cli.data_dir.as_deref(),
    )
    .map_err(io::Error::other)?;
    Ok(CommandOutcome::Serve { role, location })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[tokio::test]
    async fn server_dispatch_preserves_the_selected_role_and_location_without_loading_it() {
        use crate::runtime::role::ServeRole;
        for (args, expected) in [
            (vec!["aster_yggdrasil"], ServeRole::All),
            (vec!["aster_yggdrasil", "serve", "api"], ServeRole::Api),
            (
                vec!["aster_yggdrasil", "serve", "worker"],
                ServeRole::Worker,
            ),
        ] {
            let cli = RootCli::try_parse_from(args).unwrap();
            let CommandOutcome::Serve { role, location } = execute(cli).await.unwrap() else {
                panic!("serve must return startup parameters");
            };
            assert_eq!(role, expected);
            assert!(location.path().ends_with("data/config.toml"));
        }
    }
}
