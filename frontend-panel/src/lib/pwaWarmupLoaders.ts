export interface WarmupLoaderEntry {
	key: string;
	label: string;
	load: () => Promise<unknown>;
}

const loginRouteWarmupLoader = {
	key: "route:login",
	label: "LoginPage",
	load: () => import("@/pages/LoginPage"),
} satisfies WarmupLoaderEntry;

const workbenchRouteWarmupLoader = {
	key: "route:workbench",
	label: "AccountOverviewPage",
	load: () => import("@/pages/account/AccountOverviewPage"),
} satisfies WarmupLoaderEntry;

export const loginSuccessPathWarmupLoaders = [
	workbenchRouteWarmupLoader,
	{
		key: "route:profiles",
		label: "MinecraftProfilesPage",
		load: () => import("@/pages/account/MinecraftProfilesPage"),
	},
	{
		key: "route:texture-library",
		label: "PublicTextureLibraryPage",
		load: () =>
			import("@/pages/public-texture-library/PublicTextureLibraryPage"),
	},
	{
		key: "route:wardrobe",
		label: "TextureWardrobePage",
		load: () =>
			import("@/pages/account/texture-wardrobe-page/TextureWardrobePage"),
	},
] satisfies WarmupLoaderEntry[];

/**
 * Public/auth pages reachable without an account, plus the authenticated
 * user area. Kept in one queue: the service worker cache they warm is
 * shared, so the split only affects idle scheduling, not availability.
 */
export const userRouteWarmupLoaders = [
	loginRouteWarmupLoader,
	{
		key: "route:register",
		label: "RegisterPage",
		load: () => import("@/pages/auth/register-page/RegisterPage"),
	},
	{
		key: "route:init",
		label: "InitPage",
		load: () => import("@/pages/InitPage"),
	},
	{
		key: "route:invite",
		label: "InvitePage",
		load: () => import("@/pages/InvitePage"),
	},
	{
		key: "route:privacy",
		label: "PrivacyPage",
		load: () => import("@/pages/PrivacyPage"),
	},
	{
		key: "route:terms",
		label: "TermsPage",
		load: () => import("@/pages/TermsPage"),
	},
	{
		key: "route:reset-password",
		label: "ResetPasswordPage",
		load: () => import("@/pages/ResetPasswordPage"),
	},
	{
		key: "route:activate",
		label: "ActivateAccountPage",
		load: () => import("@/pages/ActivateAccountPage"),
	},
	{
		key: "route:public-texture-detail",
		label: "PublicTextureDetailPage",
		load: () => import("@/pages/PublicTextureDetailPage"),
	},
	{
		key: "route:error",
		label: "ErrorPage",
		load: () => import("@/pages/ErrorPage"),
	},
	{
		key: "route:public-connect",
		label: "PublicConnectPage",
		load: () => import("@/pages/PublicConnectPage"),
	},
	{
		key: "route:external-auth-confirm-email",
		label: "ExternalAuthConfirmEmailPage",
		load: () => import("@/pages/ExternalAuthConfirmEmailPage"),
	},
	{
		key: "route:external-auth-link",
		label: "ExternalAuthLinkPage",
		load: () => import("@/pages/ExternalAuthLinkPage"),
	},
	workbenchRouteWarmupLoader,
	{
		key: "route:profiles",
		label: "MinecraftProfilesPage",
		load: () => import("@/pages/account/MinecraftProfilesPage"),
	},
	{
		key: "route:texture-library",
		label: "PublicTextureLibraryPage",
		load: () =>
			import("@/pages/public-texture-library/PublicTextureLibraryPage"),
	},
	{
		key: "route:wardrobe",
		label: "TextureWardrobePage",
		load: () =>
			import("@/pages/account/texture-wardrobe-page/TextureWardrobePage"),
	},
	{
		key: "route:account-audit",
		label: "AccountAuditPage",
		load: () => import("@/pages/account/AccountAuditPage"),
	},
	{
		key: "route:account-settings",
		label: "AccountSettingsPage",
		load: () => import("@/pages/account/AccountSettingsPage"),
	},
	{
		key: "route:account-help",
		label: "HelpPage",
		load: () => import("@/pages/account/HelpPage"),
	},
	{
		key: "route:force-password-change",
		label: "ForcePasswordChangePage",
		load: () => import("@/pages/ForcePasswordChangePage"),
	},
	{
		key: "route:access-review",
		label: "AccessReviewPage",
		load: () => import("@/pages/AccessReviewPage"),
	},
	{
		key: "route:email-change-confirm",
		label: "EmailChangeConfirmPage",
		load: () => import("@/pages/EmailChangeConfirmPage"),
	},
] satisfies WarmupLoaderEntry[];

export const adminRouteWarmupLoaders = [
	{
		key: "route:admin-overview",
		label: "AdminOverviewPage",
		load: () => import("@/pages/admin/AdminOverviewPage"),
	},
	{
		key: "route:admin-users",
		label: "AdminUsersPage",
		load: () => import("@/pages/admin/AdminUsersPage"),
	},
	{
		key: "route:admin-user-detail",
		label: "AdminUserDetailPage",
		load: () => import("@/pages/admin/AdminUserDetailPage"),
	},
	{
		key: "route:admin-user-invitations",
		label: "AdminUserInvitationsPage",
		load: () => import("@/pages/admin/AdminUserInvitationsPage"),
	},
	{
		key: "route:admin-user-groups",
		label: "AdminUserGroupsPage",
		load: () => import("@/pages/admin/AdminUserGroupsPage"),
	},
	{
		key: "route:admin-minecraft-profiles",
		label: "AdminMinecraftProfilesPage",
		load: () => import("@/pages/admin/AdminMinecraftProfilesPage"),
	},
	{
		key: "route:admin-minecraft-profile",
		label: "AdminMinecraftProfilePage",
		load: () => import("@/pages/admin/AdminMinecraftProfilePage"),
	},
	{
		key: "route:admin-texture-library",
		label: "AdminTextureLibraryPage",
		load: () => import("@/pages/admin/AdminTextureLibraryPage"),
	},
	{
		key: "route:admin-texture-library-reports",
		label: "AdminTextureLibraryReportsPage",
		load: () => import("@/pages/admin/AdminTextureLibraryReportsPage"),
	},
	{
		key: "route:admin-external-auth",
		label: "AdminExternalAuthPage",
		load: () =>
			import("@/pages/admin/admin-external-auth-page/AdminExternalAuthPage"),
	},
	{
		key: "route:admin-external-auth-create",
		label: "AdminExternalAuthCreatePage",
		load: () =>
			import(
				"@/pages/admin/admin-external-auth-page/AdminExternalAuthCreatePage"
			),
	},
	{
		key: "route:admin-external-auth-detail",
		label: "AdminExternalAuthDetailPage",
		load: () =>
			import(
				"@/pages/admin/admin-external-auth-page/AdminExternalAuthDetailPage"
			),
	},
	{
		key: "route:admin-settings",
		label: "AdminSettingsPage",
		load: () => import("@/pages/admin/admin-settings-page/AdminSettingsPage"),
	},
	{
		key: "route:admin-tasks",
		label: "AdminTasksPage",
		load: () => import("@/pages/admin/AdminTasksPage"),
	},
	{
		key: "route:admin-audit",
		label: "AdminAuditPage",
		load: () => import("@/pages/admin/AdminAuditPage"),
	},
	{
		key: "route:admin-about",
		label: "AdminAboutPage",
		load: () => import("@/pages/admin/AdminAboutPage"),
	},
] satisfies WarmupLoaderEntry[];
