import type { RouteObject } from "react-router-dom";
import { describe, expect, it } from "vitest";
import { adminRoutes } from "./adminRoutes";
import { adminPaths } from "./routePaths";

function flattenPaths(routes: RouteObject[]): string[] {
	return routes.flatMap((route) => {
		const own = route.path ? [route.path] : [];
		return [...own, ...(route.children ? flattenPaths(route.children) : [])];
	});
}

function childRoutes(routes: RouteObject[]): RouteObject[] {
	const root = routes[0];
	return root?.children ?? [];
}

describe("adminRoutes", () => {
	it("wraps admin routes in the admin-only gate and admin shell", () => {
		expect(adminRoutes).toHaveLength(1);
		const root = adminRoutes[0];
		expect(root?.element).toBeDefined();
		const shellRoutes = childRoutes(adminRoutes);
		expect(shellRoutes).toHaveLength(1);
		expect(shellRoutes[0]?.element).toBeDefined();
		expect(shellRoutes[0]?.children?.length).toBeGreaterThan(0);
	});

	it("registers every admin page route path", () => {
		const shellChildren = childRoutes(adminRoutes)[0]?.children ?? [];
		const paths = flattenPaths(shellChildren);

		expect(paths).toEqual(
			expect.arrayContaining([
				adminPaths.overview,
				adminPaths.audit,
				adminPaths.users,
				adminPaths.userInvitations,
				adminPaths.userGroups,
				adminPaths.minecraftProfiles,
				adminPaths.minecraftProfile,
				adminPaths.userDetail,
				adminPaths.externalAuth,
				adminPaths.externalAuthNew,
				adminPaths.externalAuthDetail,
				adminPaths.yggdrasilForwarding,
				adminPaths.textureLibrary,
				adminPaths.textureLibraryDetail,
				adminPaths.textureLibraryReviews,
				adminPaths.textureLibraryReports,
				adminPaths.textureLibraryTags,
				adminPaths.tasks,
				adminPaths.settings,
				adminPaths.settingsCategory,
				adminPaths.about,
			]),
		);
		expect(new Set(paths).size).toBe(paths.length);
	});

	it("gives every admin route an element", () => {
		const shellChildren = childRoutes(adminRoutes)[0]?.children ?? [];
		for (const route of shellChildren) {
			expect(route.element, route.path).toBeDefined();
		}
	});
});
