import { Suspense } from "react";
import type { RouteObject } from "react-router-dom";
import { lazyWithPreload } from "@/lib/lazyWithPreload";
import { AdminOnlyGate } from "@/router/AdminOnlyGate";
import { AdminRouteFallback } from "@/router/RouteFallback";
import { adminPaths } from "@/router/routePaths";

const AppShell = lazyWithPreload(() =>
	import("@/components/shell/AppShell").then((module) => ({
		default: module.AppShell,
	})),
);

const AdminSettingsPage = lazyWithPreload(
	() => import("@/pages/admin/admin-settings-page/AdminSettingsPage"),
);
const AdminOverviewPage = lazyWithPreload(
	() => import("@/pages/admin/AdminOverviewPage"),
);
const AdminAuditPage = lazyWithPreload(
	() => import("@/pages/admin/AdminAuditPage"),
);
const AdminTasksPage = lazyWithPreload(
	() => import("@/pages/admin/AdminTasksPage"),
);
const AdminAboutPage = lazyWithPreload(
	() => import("@/pages/admin/AdminAboutPage"),
);
const AdminExternalAuthPage = lazyWithPreload(
	() => import("@/pages/admin/admin-external-auth-page/AdminExternalAuthPage"),
);
const AdminExternalAuthCreatePage = lazyWithPreload(
	() =>
		import(
			"@/pages/admin/admin-external-auth-page/AdminExternalAuthCreatePage"
		),
);
const AdminExternalAuthDetailPage = lazyWithPreload(
	() =>
		import(
			"@/pages/admin/admin-external-auth-page/AdminExternalAuthDetailPage"
		),
);
const AdminYggdrasilForwardingPage = lazyWithPreload(
	() =>
		import(
			"@/pages/admin/admin-yggdrasil-forwarding-page/AdminYggdrasilForwardingPage"
		),
);
const AdminTextureLibraryPage = lazyWithPreload(
	() => import("@/pages/admin/AdminTextureLibraryPage"),
);
const AdminTextureLibraryTexturesPage = lazyWithPreload(
	() =>
		import(
			"@/pages/admin/admin-texture-library-textures-page/AdminTextureLibraryTexturesPage"
		),
);
const AdminTextureLibraryReportsPage = lazyWithPreload(
	() => import("@/pages/admin/AdminTextureLibraryReportsPage"),
);
const AdminUsersPage = lazyWithPreload(
	() => import("@/pages/admin/AdminUsersPage"),
);
const AdminUserInvitationsPage = lazyWithPreload(
	() => import("@/pages/admin/AdminUserInvitationsPage"),
);
const AdminUserGroupsPage = lazyWithPreload(
	() => import("@/pages/admin/AdminUserGroupsPage"),
);
const AdminMinecraftProfilesPage = lazyWithPreload(
	() => import("@/pages/admin/AdminMinecraftProfilesPage"),
);
const AdminMinecraftProfilePage = lazyWithPreload(
	() => import("@/pages/admin/AdminMinecraftProfilePage"),
);
const AdminUserDetailPage = lazyWithPreload(
	() => import("@/pages/admin/AdminUserDetailPage"),
);

export const adminRoutes = [
	{
		element: <AdminOnlyGate />,
		children: [
			{
				element: (
					<Suspense fallback={<AdminRouteFallback />}>
						<AppShell scope="admin" />
					</Suspense>
				),
				children: [
					{
						path: adminPaths.overview,
						element: <AdminOverviewPage />,
					},
					{
						path: adminPaths.audit,
						element: <AdminAuditPage />,
					},
					{
						path: adminPaths.users,
						element: <AdminUsersPage />,
					},
					{
						path: adminPaths.userInvitations,
						element: <AdminUserInvitationsPage />,
					},
					{
						path: adminPaths.userGroups,
						element: <AdminUserGroupsPage />,
					},
					{
						path: adminPaths.minecraftProfiles,
						element: <AdminMinecraftProfilesPage />,
					},
					{
						path: adminPaths.minecraftProfile,
						element: <AdminMinecraftProfilePage />,
					},
					{
						path: adminPaths.userDetail,
						element: <AdminUserDetailPage />,
					},
					{
						path: adminPaths.externalAuth,
						element: <AdminExternalAuthPage />,
					},
					{
						path: adminPaths.externalAuthNew,
						element: <AdminExternalAuthCreatePage />,
					},
					{
						path: adminPaths.externalAuthDetail,
						element: <AdminExternalAuthDetailPage />,
					},
					{
						path: adminPaths.yggdrasilForwarding,
						element: <AdminYggdrasilForwardingPage />,
					},
					{
						path: adminPaths.textureLibrary,
						element: <AdminTextureLibraryTexturesPage mode="all" />,
					},
					{
						path: adminPaths.textureLibraryDetail,
						element: <AdminTextureLibraryTexturesPage mode="detail" />,
					},
					{
						path: adminPaths.textureLibraryReviews,
						element: <AdminTextureLibraryTexturesPage mode="reviews" />,
					},
					{
						path: adminPaths.textureLibraryReports,
						element: <AdminTextureLibraryReportsPage />,
					},
					{
						path: adminPaths.textureLibraryTags,
						element: <AdminTextureLibraryPage />,
					},
					{
						path: adminPaths.tasks,
						element: <AdminTasksPage />,
					},
					{
						path: adminPaths.settings,
						element: <AdminSettingsPage />,
					},
					{
						path: adminPaths.settingsCategory,
						element: <AdminSettingsPage />,
					},
					{
						path: adminPaths.about,
						element: <AdminAboutPage />,
					},
				],
			},
		],
	},
] satisfies RouteObject[];
