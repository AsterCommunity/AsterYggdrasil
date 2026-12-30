import type { RouteObject } from "react-router-dom";
import { describe, expect, it } from "vitest";
import { appRoutes, router } from "./index";
import { APP_BASE_PATH, accountPaths, publicPaths } from "./routePaths";

function flattenPaths(routes: RouteObject[]): string[] {
	return routes.flatMap((route) => {
		const own = route.path ? [route.path] : [];
		return [...own, ...(route.children ? flattenPaths(route.children) : [])];
	});
}

describe("appRoutes", () => {
	it("mounts the init route and initialized route tree", () => {
		expect(appRoutes).toHaveLength(2);
		expect(appRoutes[0]?.path).toBe(publicPaths.init);
		expect(appRoutes[0]?.errorElement).toBeDefined();
		expect(appRoutes[1]?.errorElement).toBeDefined();
	});

	it("includes public, auth, account, admin, and special auth routes", () => {
		const paths = flattenPaths(appRoutes);

		expect(paths).toEqual(
			expect.arrayContaining([
				publicPaths.init,
				publicPaths.externalAuthConfirmEmail,
				publicPaths.externalAuthLink,
				accountPaths.forcePasswordChange,
				accountPaths.accessReview,
				accountPaths.emailChangeConfirm,
				APP_BASE_PATH,
				`${APP_BASE_PATH}/*`,
				"*",
			]),
		);
		expect(paths).toContain("/app/account");
		expect(paths).toContain("/app/admin");
	});

	it("exposes a browser router for the app route tree", () => {
		expect(router.routes.length).toBeGreaterThan(0);
	});
});
