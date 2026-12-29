import { Suspense } from "react";
import type { RouteObject } from "react-router-dom";
import { lazyWithPreload } from "@/lib/lazyWithPreload";
import { AppRouteFallback } from "@/router/RouteFallback";
import { accountPaths } from "@/router/routePaths";

const AppShell = lazyWithPreload(() =>
	import("@/components/shell/AppShell").then((module) => ({
		default: module.AppShell,
	})),
);

const AccountOverviewPage = lazyWithPreload(
	() => import("@/pages/account/AccountOverviewPage"),
);
const MinecraftProfilesPage = lazyWithPreload(
	() => import("@/pages/account/MinecraftProfilesPage"),
);
const AccountSettingsPage = lazyWithPreload(
	() => import("@/pages/account/AccountSettingsPage"),
);
const AccountAuditPage = lazyWithPreload(
	() => import("@/pages/account/AccountAuditPage"),
);
const TextureWardrobePage = lazyWithPreload(
	() => import("@/pages/account/texture-wardrobe-page/TextureWardrobePage"),
);
const HelpPage = lazyWithPreload(() => import("@/pages/account/HelpPage"));

export const accountRoutes = [
	{
		element: (
			<Suspense fallback={<AppRouteFallback />}>
				<AppShell scope="account" />
			</Suspense>
		),
		children: [
			{ path: accountPaths.home, element: <AccountOverviewPage /> },
			{ path: accountPaths.profiles, element: <MinecraftProfilesPage /> },
			{ path: accountPaths.wardrobe, element: <TextureWardrobePage /> },
			{ path: accountPaths.audit, element: <AccountAuditPage /> },
			{ path: accountPaths.settings, element: <AccountSettingsPage /> },
			{ path: accountPaths.help, element: <HelpPage /> },
			{
				path: accountPaths.settingsSecurityCompat,
				element: <AccountSettingsPage />,
			},
		],
	},
] satisfies RouteObject[];
