//! Yggdrasil's part of Forge's account flows ([`AccountHooks`]): its profile row, its address
//! policy, its mails and audit entries, its rule on administrators, and the rows an account's
//! removal or a reset must take with it, and a deleted account's content, which Forge's account
//! purge removes through [`AccountHooks::purge_deleted_in`].
//!
//! Every reading hook runs under Forge's lock of the account and locks only Yggdrasil's own rows
//! after it (the profile row, then the administrators' rows, then passkeys); none waits on
//! anything else. The compose hooks read the configuration snapshot of the moment.

use aster_forge_db::clock::WaitBound;
use std::sync::Arc;

use aster_forge_audit::AuditLogCreate;
use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::lifecycle::{
    AccountEvent, AdminAction, AdminChange, ExpiredRegistration, Permission, ResetCredentials,
};
use aster_forge_auth::accounts::{Account, AccountStore, AdminActor, DeletedAccount};
use aster_forge_auth::flows::{
    AccountHooks, AdminRequest, AuditedAccount, FlowAudit, FlowMail, InvitationMail, LinkMail,
    LinkPage, MailFlow, PurgeStep,
};
use aster_forge_db::lock::Locked;
use aster_forge_db::transaction::TransactionRef;
use aster_forge_mail::MailOutboxCreate;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil_model::entities::account_profile;
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};
use aster_yggdrasil_model::types::user::UserRole;
use serde::Serialize;

use super::admin_actor::{self, AdminAct};
use super::admin_guard::{self, GuardedAction};
use crate::config::RuntimeConfig;
use crate::config::auth_runtime::AUTH_USER_INVITATION_TTL_SECS;
use crate::config::mail::MailTemplate;
use crate::db::repository::account_profile_repo::{self, NewAccountProfile};
use crate::db::repository::{minecraft_profile_repo, passkey_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::DatabaseRuntimeState as _;
use crate::services::commit_effects::{CommitEffects, EffectHandles};
use crate::services::mail::template::{
    MailTemplatePayload, format_mail_duration, recipient_display_name,
};
use crate::services::ops::audit::AuditRequestInfo;
use crate::services::{texture, yggdrasil::session_flow};
use aster_forge_auth::external::sign_in::MailAvailability;

/// The app pages the account flows' mailed links open (`/app` is the panel's base path); each
/// page reads the link's secret from the URL's fragment and posts it to its `/api/v1/auth/...`
/// route.
const ACTIVATION_PAGE: LinkPage = LinkPage::new("/app/activate");
const RESET_PAGE: LinkPage = LinkPage::new("/app/reset-password");
const EMAIL_CHANGE_PAGE: LinkPage = LinkPage::new("/app/confirm-email");
const INVITATION_PAGE: LinkPage = LinkPage::new("/app/invite");
/// The external sign-in's mail step: the fragment also names the pending sign-in, which the page
/// continues in the browser that started it.
const EXTERNAL_MAIL_STEP_PAGE: LinkPage = LinkPage::new("/app/external-auth/confirm-email");

/// Yggdrasil's account hooks: the account table (for the administrator rule), the live
/// configuration (address policy, branding, audit scope), and the handles a purge's effects
/// run against (caches, the writer, texture and avatar storage).
#[derive(Clone)]
pub struct YggdrasilAccountHooks {
    accounts: AccountStore,
    runtime_config: Arc<RuntimeConfig>,
    effects: EffectHandles,
}

impl YggdrasilAccountHooks {
    /// The hooks over `accounts`, the process's live configuration and its effect handles.
    #[must_use]
    pub(crate) const fn new(
        accounts: AccountStore,
        runtime_config: Arc<RuntimeConfig>,
        effects: EffectHandles,
    ) -> Self {
        Self {
            accounts,
            runtime_config,
            effects,
        }
    }

    /// Whether the instance takes new accounts at all (the external sign-in's policy reads it).
    pub(crate) fn registration_open(&self) -> bool {
        self.runtime_config.auth().allow_user_registration
    }

    /// Whether mail delivery is configured (an SMTP host and a from address): the external
    /// sign-in's policy reads it, because a confirmation link cannot be sent without it, and its
    /// flows refuse a sign-in that needs the mail step before any pending row is stored.
    pub(crate) fn mail_availability(&self) -> MailAvailability {
        if self.runtime_config.mail_settings().is_configured() {
            MailAvailability::Available
        } else {
            MailAvailability::Unavailable
        }
    }

    /// Whether the local address policy (blocklist, then allowlist) lets `email` through.
    fn address_allowed(&self, email: &str) -> bool {
        self.runtime_config
            .local_email_policy()
            .check(email)
            .is_ok()
    }

    /// The site's name for a mail, as branded now.
    fn site_name(&self) -> String {
        self.runtime_config.branding().title.clone()
    }

    /// The outbox row of `payload` under `template`, with Forge's key, recipient and supersede
    /// rule (Forge sets them anyway).
    fn outbox_row(
        mail: &FlowMail<'_>,
        template: MailTemplate,
        payload: &MailTemplatePayload,
        recipient_name: Option<&str>,
    ) -> Result<MailOutboxCreate> {
        Ok(MailOutboxCreate {
            // The store validates the key at create_in; it travels as text now.
            idempotency_key: mail.idempotency_key().as_str().to_owned(),
            template_code: template.code(),
            to_address: mail.recipient().to_owned(),
            to_name: recipient_name.map(str::to_owned),
            payload_json: payload.to_stored()?,
            supersede: mail.supersede(),
        })
    }

    /// The payload of a link mail: Forge's URL of the flow's page, the link's secret in its
    /// fragment, goes into the payload whole. `display_name` greets the recipient.
    fn link_payload(
        &self,
        mail: &LinkMail<'_>,
        display_name: &str,
    ) -> Result<(MailTemplate, MailTemplatePayload)> {
        let username = mail.account().username();
        let site = self.site_name();
        Ok(match mail.flow() {
            MailFlow::Activation => (
                MailTemplate::RegisterActivation,
                MailTemplatePayload::register_activation(
                    display_name,
                    username,
                    &mail.url(ACTIVATION_PAGE),
                    &site,
                ),
            ),
            MailFlow::PasswordReset => (
                MailTemplate::PasswordReset,
                MailTemplatePayload::password_reset(
                    display_name,
                    username,
                    &mail.url(RESET_PAGE),
                    &site,
                ),
            ),
            MailFlow::EmailChange => (
                MailTemplate::ContactChangeConfirmation,
                MailTemplatePayload::contact_change_confirmation(
                    display_name,
                    username,
                    &mail.url(EMAIL_CHANGE_PAGE),
                    &site,
                ),
            ),
            // Forge mails the taken-address notice as `FlowMail::AddressTaken`, never as a link.
            MailFlow::AddressTaken => return Err(no_mail("the taken-address notice as a link")),
        })
    }
}

impl YggdrasilAccountHooks {
    /// The payload of an invitation: Forge's URL of the invitation page, and how long the
    /// invitation lives (the lifetime the issue took, read the same way).
    fn invitation_payload(&self, mail: &InvitationMail<'_>) -> Result<MailTemplatePayload> {
        let lifetime = AUTH_USER_INVITATION_TTL_SECS
            .read(&**self.runtime_config.values())
            .map_err(|error| AsterError::internal_error(format!("invitation lifetime: {error}")))?;
        Ok(MailTemplatePayload::user_invitation(
            mail.to(),
            &mail.url(INVITATION_PAGE),
            &self.site_name(),
            &format_mail_duration(lifetime.as_secs()),
        ))
    }
}

/// The error of a mail Yggdrasil never asks Forge for: Forge composes it only for a flow
/// Yggdrasil does not run yet (the external sign-in's mails) or does not admit.
fn no_mail(what: &str) -> AsterError {
    AsterError::internal_error(format!("Yggdrasil sends no mail for {what}"))
}

/// The audit entry's details: Forge's own name of the event, whether a link was mailed again,
/// and the external identity a link or unlink event names (Forge #946).
#[derive(Serialize)]
struct FlowAuditDetails<'a> {
    event: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    repeat: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    identity: Option<IdentityAuditDetails<'a>>,
}

/// The linked or unlinked identity, as Forge's flow saw it: the provider row, who issued the
/// subject and the subject itself. The provider is the row's id; the admin audit view shows the
/// details as they are stored.
#[derive(Serialize)]
struct IdentityAuditDetails<'a> {
    provider: i64,
    issuer: &'a str,
    subject: &'a str,
}

/// The audit action an account event is recorded as.
const fn audit_action(event: AccountEvent) -> AuditAction {
    match event {
        AccountEvent::ResetMailed => AuditAction::UserRequestPasswordReset,
        AccountEvent::ActivationMailed => AuditAction::UserActivationMailed,
        AccountEvent::AddressTakenNoticed => AuditAction::UserAddressTakenNoticed,
        AccountEvent::Activated => AuditAction::UserConfirmRegistration,
        AccountEvent::ActivationFailed => AuditAction::UserActivationFailed,
        AccountEvent::ActivationRefused => AuditAction::UserActivationRefused,
        AccountEvent::PasswordReset => AuditAction::UserConfirmPasswordReset,
        AccountEvent::CredentialsRemoved => AuditAction::UserCredentialsRemoved,
        AccountEvent::ResetRefused => AuditAction::UserPasswordResetRefused,
        AccountEvent::PasswordChanged => AuditAction::UserChangePassword,
        AccountEvent::AccessReviewFinished => AuditAction::UserFinishAccessReview,
        AccountEvent::EmailChangeRequested => AuditAction::UserRequestEmailChange,
        AccountEvent::EmailChangeCancelled => AuditAction::UserCancelEmailChange,
        AccountEvent::EmailChanged => AuditAction::UserConfirmEmailChange,
        AccountEvent::ProvenByEmailChange => AuditAction::UserEmailProven,
        AccountEvent::EmailChangeRefused => AuditAction::UserEmailChangeRefused,
        AccountEvent::CreatedThroughProvider => AuditAction::UserExternalAuthCreate,
        AccountEvent::ProvenThroughProvider => AuditAction::UserExternalAuthEmailProven,
        AccountEvent::IdentityLinked => AuditAction::UserExternalAuthLink,
        AccountEvent::IdentityUnlinked => AuditAction::UserExternalAuthUnlink,
        // As before the adoption: accepting an invitation registers the account.
        AccountEvent::CreatedThroughInvitation => AuditAction::UserRegister,
        AccountEvent::Administered(action) => administered_action(action),
        AccountEvent::AdministrationRefused(_) => AuditAction::AdminChangeRefused,
    }
}

/// The audit action of an administrator's change; the details name Forge's exact change.
const fn administered_action(action: AdminAction) -> AuditAction {
    match action {
        AdminAction::Disable => AuditAction::AdminDisableUser,
        AdminAction::Delete => AuditAction::AdminDeleteUser,
        AdminAction::EndSessions => AuditAction::AdminRevokeUserSessions,
        AdminAction::Create => AuditAction::AdminCreateUser,
        AdminAction::Invite => AuditAction::AdminCreateInvitation,
        AdminAction::RequirePasswordChange
        | AdminAction::WaivePasswordChange
        | AdminAction::TemporaryPassword
        | AdminAction::Enable
        | AdminAction::Activate
        | AdminAction::RemoveSecondFactor
        | AdminAction::Rename
        | AdminAction::Email
        | AdminAction::ReleaseName => AuditAction::AdminUpdateUser,
        AdminAction::Prove => AuditAction::AdminProveEmail,
        AdminAction::Unprove => AuditAction::AdminUnproveEmail,
    }
}

/// The audited account's name, live or deleted.
fn audited_name(account: AuditedAccount<'_>) -> &str {
    match account {
        AuditedAccount::Live(account) => account.username(),
        AuditedAccount::Deleted(account) => account.username(),
        AuditedAccount::NotCreated(new) => new.username.as_str(),
        AuditedAccount::NotInvited(email) => email.as_str(),
    }
}

/// The audited entity's type: the invitation a refused issue would have made, or an account.
const fn audited_entity(account: AuditedAccount<'_>) -> AuditEntityType {
    match account {
        AuditedAccount::NotInvited(_) => AuditEntityType::Invitation,
        AuditedAccount::Live(_) | AuditedAccount::Deleted(_) | AuditedAccount::NotCreated(_) => {
            AuditEntityType::User
        }
    }
}

impl AccountHooks for YggdrasilAccountHooks {
    type Error = AsterError;
    type Profile = account_profile::Model;
    type Context = AuditRequestInfo;
    type PurgeEffects = CommitEffects;

    async fn lock_profile_in(
        &self,
        txn: TransactionRef<'_>,
        account: &Account,
    ) -> Result<Option<account_profile::Model>> {
        // Forge's hook answers the row itself: the account's own lock is the hook's witness.
        Ok(account_profile_repo::lock_by_id(&txn, account.id().get())
            .await?
            .map(Locked::into_row))
    }

    async fn admits_in(
        &self,
        _txn: TransactionRef<'_>,
        account: &Account,
        _profile: &account_profile::Model,
        flow: MailFlow,
    ) -> Result<bool> {
        Ok(match flow {
            // An activation link goes only to an address the local policy still takes.
            MailFlow::Activation => self.address_allowed(account.email()),
            // A reset and an email change are mailed as before the adoption: the new address of
            // a change is checked by `admits_new_address_in`.
            MailFlow::PasswordReset | MailFlow::EmailChange => true,
            // Yggdrasil has no taken-address notice: a registration with a taken address mails
            // nothing, as before the adoption.
            MailFlow::AddressTaken => false,
        })
    }

    async fn has_passkey(&self, account: &Account) -> Result<bool> {
        passkey_repo::exists_for_user(self.effects.writer_db(), account.id().get()).await
    }

    fn flow_mail(
        &self,
        mail: &FlowMail<'_>,
        profile: Option<&account_profile::Model>,
        _context: &AuditRequestInfo,
    ) -> Result<MailOutboxCreate> {
        match mail {
            FlowMail::Link(link) => {
                let display_name = recipient_display_name(profile, link.account().username());
                let (template, payload) = self.link_payload(link, &display_name)?;
                Self::outbox_row(mail, template, &payload, Some(&display_name))
            }
            FlowMail::PasswordChanged(notice) => {
                let username = notice.account().username();
                let display_name = recipient_display_name(profile, username);
                let payload = MailTemplatePayload::password_reset_notice(
                    &display_name,
                    username,
                    &self.site_name(),
                );
                Self::outbox_row(
                    mail,
                    MailTemplate::PasswordResetNotice,
                    &payload,
                    Some(&display_name),
                )
            }
            FlowMail::EmailChanged(notice) => {
                let username = notice.account().username();
                let display_name = recipient_display_name(profile, username);
                let payload = MailTemplatePayload::contact_change_notice(
                    &display_name,
                    username,
                    notice.to(),
                    notice.account().email(),
                    &self.site_name(),
                );
                Self::outbox_row(
                    mail,
                    MailTemplate::ContactChangeNotice,
                    &payload,
                    Some(&display_name),
                )
            }
            // The notice to the owner of the address an email change asked for: it names neither
            // account, so the requester learns nothing from it.
            FlowMail::AddressInUse(_) => {
                let payload = MailTemplatePayload::email_address_in_use(&self.site_name());
                Self::outbox_row(mail, MailTemplate::EmailAddressInUse, &payload, None)
            }
            FlowMail::Invitation(invitation) => Self::outbox_row(
                mail,
                MailTemplate::UserInvitation,
                &self.invitation_payload(invitation)?,
                None,
            ),
            // Not admitted (`admits_in`).
            FlowMail::AddressTaken(_) => Err(no_mail("a taken address")),
            // An external provider's account was linked on the link page: a new way to sign in.
            FlowMail::SignInMethodAdded(notice) => {
                let username = notice.account().username();
                let display_name = recipient_display_name(profile, username);
                let payload = MailTemplatePayload::sign_in_method_added(
                    &display_name,
                    username,
                    notice.provider(),
                    notice.external_account(),
                    &self.site_name(),
                );
                Self::outbox_row(
                    mail,
                    MailTemplate::SignInMethodAdded,
                    &payload,
                    Some(&display_name),
                )
            }
            // The external sign-in's mail step: no account yet, so the mail names none. Forge
            // builds the link's URL (the secret and the pending sign-in in its fragment).
            FlowMail::ExternalMailStep(step) => {
                // No lock: the time leaves the database.
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "chrono's DateTime - DateTime never panics; any pair of dates fits a TimeDelta."
                )]
                let remaining =
                    step.expires_at() - self.effects.clock().now_unlocked(WaitBound::NoLock)?;
                let expires_in = u64::try_from(remaining.num_seconds()).unwrap_or(0);
                let payload = MailTemplatePayload::external_auth_email_verification(
                    step.to(),
                    &step.url(EXTERNAL_MAIL_STEP_PAGE),
                    step.provider(),
                    step.external_account(),
                    &self.site_name(),
                    &format_mail_duration(expires_in),
                );
                let template = MailTemplate::ExternalAuthEmailVerification;
                Self::outbox_row(mail, template, &payload, None)
            }
        }
    }

    fn flow_audit(
        &self,
        audit: &FlowAudit<'_>,
        context: &AuditRequestInfo,
    ) -> Result<Option<AuditLogCreate>> {
        let event = audit.event();
        let action = audit_action(event);
        if !self.runtime_config.audit_log().should_record(action) {
            return Ok(None);
        }
        let account = audit.account();
        let details = serde_json::to_string(&FlowAuditDetails {
            event: event.as_str(),
            repeat: audit.is_repeat(),
            identity: audit.identity().map(|identity| IdentityAuditDetails {
                provider: identity.provider().get(),
                issuer: identity.namespace(),
                subject: identity.subject(),
            }),
        })
        .map_err(|error| AsterError::internal_error(format!("audit details: {error}")))?;
        Ok(Some(AuditLogCreate {
            idempotency_key: audit.idempotency_key().clone(),
            // The administrator for an administrative event, the account itself otherwise; the
            // system (0) for the command line's refused creation or invitation.
            user_id: audit
                .actor()
                .or_else(|| account.id())
                .map_or(0, AccountId::get),
            action: action.as_str().to_owned(),
            entity_type: audited_entity(account).as_str().to_owned(),
            entity_id: account.id().map(AccountId::get),
            entity_name: Some(audited_name(account).to_owned()),
            details: Some(details),
            ip_address: context.ip_address.clone(),
            user_agent: context.user_agent.clone(),
        }))
    }

    async fn remove_unactivated_in(
        &self,
        txn: TransactionRef<'_>,
        account: &Account,
    ) -> Result<ExpiredRegistration> {
        let id = account.id().get();
        // A Minecraft profile was granted to it (by an administrator): keep the account.
        let profiles = minecraft_profile_repo::count_by_user_ids(&txn, &[id]).await?;
        if profiles.get(&id).copied().unwrap_or(0) > 0 {
            return Ok(ExpiredRegistration::Keep);
        }
        account_profile_repo::delete_by_id(&txn, id).await?;
        Ok(ExpiredRegistration::Remove)
    }

    async fn remove_credentials_in(
        &self,
        txn: TransactionRef<'_>,
        account: &Account,
    ) -> Result<()> {
        // Launcher tokens are Forge bearer sessions: the reset's session version already ended
        // them. Passkeys sign in without a password, so they go.
        passkey_repo::delete_all_for_user_in(&txn, account.id().get()).await?;
        Ok(())
    }

    async fn account_deleted_in(&self, _txn: TransactionRef<'_>, _account: &Account) -> Result<()> {
        // Nothing at the deletion itself: Forge queues the account purge, which removes
        // Yggdrasil's rows of the account through `purge_deleted_in`.
        Ok(())
    }

    fn purge_effects(&self) -> CommitEffects {
        CommitEffects::new(&self.effects)
    }

    /// Removes a deleted account's content in one batch, under Forge's lock of the deleted
    /// account: its Minecraft profiles with their textures, its wardrobe and library assets, and
    /// last its profile row. Blob and uploaded-avatar objects are released by `effects` only
    /// after a confirmed commit. An account has few profiles and assets, so one batch is enough.
    async fn purge_deleted_in(
        &self,
        txn: TransactionRef<'_>,
        account: &DeletedAccount,
        effects: &mut CommitEffects,
    ) -> Result<PurgeStep> {
        let id = account.id().get();
        let profile = account_profile_repo::lock_by_id(&txn, id).await?;
        let clock = self.effects.clock();
        let mut profiles = 0_usize;
        let mut profile_textures = 0_usize;
        for minecraft in minecraft_profile_repo::list_by_user(&txn, id).await? {
            let deleted = session_flow::delete_profile_on(&txn, effects, &minecraft, clock).await?;
            profiles = profiles.saturating_add(1);
            profile_textures = profile_textures.saturating_add(deleted.deleted_texture_count);
        }
        let wardrobe = texture::delete_all_assets_for_user_on(&txn, effects, id, clock)
            .await?
            .wardrobe;
        if let Some(profile) = profile {
            account_profile_repo::delete_by_id(&txn, id).await?;
            effects.release_avatar_after_commit(profile.into_row());
        }
        tracing::debug!(
            user_id = id,
            profiles,
            profile_textures,
            wardrobe_textures = wardrobe,
            "deleted account purged"
        );
        Ok(PurgeStep::Done)
    }

    async fn admits_new_address_in(
        &self,
        _txn: TransactionRef<'_>,
        _account: &Account,
        address: &NormalizedEmail,
    ) -> Result<bool> {
        Ok(self.address_allowed(address.as_str()))
    }

    async fn account_recovered_in(
        &self,
        _txn: TransactionRef<'_>,
        _account: &Account,
        _credentials: ResetCredentials,
    ) -> Result<()> {
        // Yggdrasil keeps no pending account change of its own: the email change is Forge's.
        Ok(())
    }

    async fn account_created_in(
        &self,
        txn: TransactionRef<'_>,
        account: &Account,
        display_name: Option<&str>,
        _context: &AuditRequestInfo,
    ) -> Result<()> {
        account_profile_repo::create(
            &txn,
            NewAccountProfile {
                id: account.id().get(),
                role: UserRole::User,
                display_name,
                now: account.created_at(),
            },
        )
        .await?;
        Ok(())
    }

    async fn may_administer_in(
        &self,
        txn: TransactionRef<'_>,
        actor: AdminActor,
        request: AdminRequest<'_>,
    ) -> Result<Permission> {
        // Who may do it to whom first (`admin_actor`), then the last active administrator.
        let act = match request {
            AdminRequest::Change { target, .. } | AdminRequest::Delete { target } => {
                AdminAct::Manage {
                    target: admin_actor::role_in(&txn, target.id()).await?,
                }
            }
            // Forge's creation carries no role: the role is Yggdrasil's, judged as the creation
            // writes it (`admin::create_user`). An operator may create ordinary users.
            AdminRequest::Create { .. } => AdminAct::Create {
                role: UserRole::User,
            },
            AdminRequest::Invite { .. } => AdminAct::Invite,
            AdminRequest::ReleaseName { .. } => AdminAct::ReleaseName,
        };
        if !admin_actor::may(admin_actor::standing_in(&txn, actor).await?, act) {
            return Ok(Permission::Refused);
        }
        let (target, action) = match request {
            AdminRequest::Change { target, change } => {
                // The instance's recovery anchor — its first account, the one first-run setup
                // created — keeps its proven address: it may be proven, never unproven (Drive's
                // `initial_admin_email_verification_blocked`, on Forge's standing model). Forge
                // audits the refusal; the admin patch answers it with its stable error code.
                if matches!(change, AdminChange::Unprove) && target.id().get() == 1 {
                    return Ok(Permission::Refused);
                }
                match admin_guard::guarded_change(change) {
                    Some(action) => (target, action),
                    None => return Ok(Permission::Allowed),
                }
            }
            AdminRequest::Delete { target } => (target, GuardedAction::Delete),
            AdminRequest::Create { .. }
            | AdminRequest::ReleaseName { .. }
            | AdminRequest::Invite { .. } => {
                return Ok(Permission::Allowed);
            }
        };
        let verdict = admin_guard::verdict_in(&txn, &self.accounts, target.id(), action).await?;
        Ok(verdict.into())
    }

    fn is_retryable(&self, error: &AsterError) -> bool {
        error.is_retryable_transaction()
    }
}

#[cfg(test)]
mod tests;
