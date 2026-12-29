import type { IconName } from "@/components/ui/icon";
import { hasOperatorScope } from "@/lib/operatorScopes";
import { accountPaths, adminPaths, publicPaths } from "@/router/routePaths";
import type { PermissionId } from "@/types/api";

export type ShellScope = "account" | "admin";

export type ShellNavItem = {
	to: string;
	labelKey: string;
	icon: IconName;
	end?: boolean;
	/** A landing-side page: navigate with a full document load, the server decides it. */
	reloadDocument?: boolean;
	operatorScope?: PermissionId;
	preload?: () => Promise<unknown>;
	/** Optional custom active-state check for items whose detail routes live elsewhere. */
	activeMatch?: (pathname: string) => boolean;
};

export type ShellNavSection = {
	id:
		| "workspace"
		| "personal"
		| "admin"
		| "admin-access"
		| "admin-content"
		| "admin-system";
	labelKey: string;
	/** Which navigation zone shows this section when the sidebar is switched. */
	view: "account" | "admin";
	items: ShellNavItem[];
};

/** Player-space workspace entries, fixed order (guidelines §2.2). */
export const accountNavItems: ShellNavItem[] = [
	{
		to: accountPaths.home,
		labelKey: "nav.account",
		icon: "House",
		end: true,
		preload: () => import("@/pages/account/AccountOverviewPage"),
	},
	{
		to: accountPaths.profiles,
		labelKey: "nav.profiles",
		icon: "User",
		preload: () => import("@/pages/account/MinecraftProfilesPage"),
	},
	{
		to: accountPaths.wardrobe,
		labelKey: "nav.wardrobe",
		icon: "TShirt",
		preload: () =>
			import("@/pages/account/texture-wardrobe-page/TextureWardrobePage"),
	},
	{
		to: publicPaths.textureLibrary,
		labelKey: "nav.textureLibrary",
		icon: "Images",
		reloadDocument: true,
	},
];

/** Personal entries: account settings and the help/guide page. */
export const personalNavItems: ShellNavItem[] = [
	{
		to: accountPaths.settings,
		labelKey: "nav.personalSettings",
		icon: "Gear",
		preload: () => import("@/pages/account/AccountSettingsPage"),
	},
	{
		to: accountPaths.audit,
		labelKey: "nav.accountAudit",
		icon: "ClipboardText",
		preload: () => import("@/pages/account/AccountAuditPage"),
	},
	{
		to: accountPaths.help,
		labelKey: "nav.help",
		icon: "BookOpenText",
		preload: () => import("@/pages/account/HelpPage"),
	},
];

export const adminNavItems: ShellNavItem[] = [
	{
		to: adminPaths.overview,
		labelKey: "admin.nav.overview",
		icon: "Gauge",
		end: true,
		operatorScope: "com.astercosm.yggdrasil.permission.admin.overview",
		preload: () => import("@/pages/admin/AdminOverviewPage"),
	},
];
export const adminAccessNavItems: ShellNavItem[] = [
	{
		to: adminPaths.users,
		labelKey: "admin.nav.users",
		icon: "User",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.users",
		preload: () => import("@/pages/admin/AdminUsersPage"),
	},
	{
		to: adminPaths.userGroups,
		labelKey: "admin.nav.userGroups",
		icon: "Shield",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.users",
		preload: () => import("@/pages/admin/AdminUserGroupsPage"),
	},
	{
		to: adminPaths.minecraftProfiles,
		labelKey: "admin.nav.minecraftProfiles",
		icon: "User",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.profiles",
		preload: () => import("@/pages/admin/AdminMinecraftProfilesPage"),
	},
	{
		to: adminPaths.externalAuth,
		labelKey: "admin.nav.externalAuth",
		icon: "SignIn",
		// Administrators only: no operator scope covers external sign-in providers.
		preload: () =>
			import("@/pages/admin/admin-external-auth-page/AdminExternalAuthPage"),
	},
];
export const adminContentNavItems: ShellNavItem[] = [
	{
		to: adminPaths.textureLibrary,
		labelKey: "admin.nav.textureLibrary",
		icon: "Images",
		// The texture detail page is nested under this path, while the sibling
		// review/report/tag pages have their own entries; keep only the detail
		// route grouped under the main library entry.
		activeMatch: (pathname) =>
			pathname === adminPaths.textureLibrary ||
			(pathname.startsWith(`${adminPaths.textureLibrary}/`) &&
				pathname !== adminPaths.textureLibraryReviews &&
				pathname !== adminPaths.textureLibraryReports &&
				pathname !== adminPaths.textureLibraryTags),
		operatorScope: "com.astercosm.yggdrasil.permission.admin.texture_library",
		preload: () =>
			import(
				"@/pages/admin/admin-texture-library-textures-page/AdminTextureLibraryTexturesPage"
			),
	},
	{
		to: adminPaths.textureLibraryReviews,
		labelKey: "admin.nav.textureReviews",
		icon: "ListChecks",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.texture_library",
		preload: () =>
			import(
				"@/pages/admin/admin-texture-library-textures-page/AdminTextureLibraryTexturesPage"
			),
	},
	{
		to: adminPaths.textureLibraryReports,
		labelKey: "admin.nav.textureReports",
		icon: "Flag",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.texture_library",
		preload: () => import("@/pages/admin/AdminTextureLibraryReportsPage"),
	},
	{
		to: adminPaths.textureLibraryTags,
		labelKey: "admin.nav.textureTags",
		icon: "ListBullets",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.texture_library",
		preload: () => import("@/pages/admin/AdminTextureLibraryPage"),
	},
];
export const adminSystemNavItems: ShellNavItem[] = [
	{
		to: adminPaths.yggdrasilForwarding,
		labelKey: "admin.nav.yggdrasilForwarding",
		icon: "Shuffle",
		// Administrators only, as the settings.
		preload: () =>
			import(
				"@/pages/admin/admin-yggdrasil-forwarding-page/AdminYggdrasilForwardingPage"
			),
	},
	{
		to: adminPaths.tasks,
		labelKey: "admin.nav.tasks",
		icon: "Queue",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.tasks",
		preload: () => import("@/pages/admin/AdminTasksPage"),
	},
	{
		to: adminPaths.audit,
		labelKey: "admin.nav.audit",
		icon: "ClipboardText",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.audit",
		preload: () => import("@/pages/admin/AdminAuditPage"),
	},
	{
		to: adminPaths.settings,
		labelKey: "admin.nav.settings",
		icon: "Gear",
		// Administrators only: no operator scope covers the settings.
		preload: () =>
			import("@/pages/admin/admin-settings-page/AdminSettingsPage"),
	},
	{
		to: adminPaths.about,
		labelKey: "admin.nav.about",
		icon: "Info",
		operatorScope: "com.astercosm.yggdrasil.permission.admin.overview",
		preload: () => import("@/pages/admin/AdminAboutPage"),
	},
];

/** Whether `item` should render as the current sidebar entry for `pathname`. */
export function isShellNavItemActive(
	item: Pick<ShellNavItem, "to" | "end" | "activeMatch">,
	pathname: string,
) {
	if (item.activeMatch) {
		return item.activeMatch(pathname);
	}
	if (item.end) {
		return pathname === item.to;
	}
	return pathname === item.to || pathname.startsWith(`${item.to}/`);
}

export function getShellNavSections({
	isAdmin,
	operatorScopes,
	textureLibraryEnabled = true,
}: {
	isAdmin: boolean;
	operatorScopes: readonly PermissionId[];
	textureLibraryEnabled?: boolean;
}): ShellNavSection[] {
	const visibleWorkspaceItems = accountNavItems.filter(
		(item) => item.to !== publicPaths.textureLibrary || textureLibraryEnabled,
	);
	const sections: ShellNavSection[] = [
		{
			id: "workspace",
			labelKey: "shell.sections.workspace",
			view: "account",
			items: visibleWorkspaceItems,
		},
		{
			id: "personal",
			labelKey: "shell.sections.personal",
			view: "account",
			items: personalNavItems,
		},
	];

	const visible = (items: ShellNavItem[]) =>
		isAdmin
			? items
			: items.filter((item) => {
					const scope = item.operatorScope;
					return scope ? hasOperatorScope(operatorScopes, scope) : false;
				});

	const adminSections: {
		id: "admin" | "admin-access" | "admin-content" | "admin-system";
		labelKey: string;
		items: ShellNavItem[];
	}[] = [
		{
			id: "admin",
			labelKey: "shell.sections.admin",
			items: visible(adminNavItems),
		},
		{
			id: "admin-access",
			labelKey: "shell.sections.adminAccess",
			items: visible(adminAccessNavItems),
		},
		{
			id: "admin-content",
			labelKey: "shell.sections.adminContent",
			items: visible(adminContentNavItems),
		},
		{
			id: "admin-system",
			labelKey: "shell.sections.adminSystem",
			items: visible(adminSystemNavItems),
		},
	];

	for (const section of adminSections) {
		if (section.items.length > 0) {
			sections.push({ ...section, view: "admin" });
		}
	}

	return sections;
}
