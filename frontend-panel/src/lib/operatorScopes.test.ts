import { describe, expect, it } from "vitest";
import { adminPaths } from "@/router/routePaths";
import type { PermissionId } from "@/types/api";
import {
	ADMIN_NAV_SCOPE_BY_PATH,
	firstAdminPathForScopes,
	hasOperatorScope,
	LEGACY_OPERATOR_SCOPE_IDS,
	OPERATOR_SCOPES,
} from "./operatorScopes";

describe("operator scopes", () => {
	it("lists the six operator scopes in priority order", () => {
		expect([...OPERATOR_SCOPES]).toEqual([
			"com.astercosm.yggdrasil.permission.admin.overview",
			"com.astercosm.yggdrasil.permission.admin.users",
			"com.astercosm.yggdrasil.permission.admin.profiles",
			"com.astercosm.yggdrasil.permission.admin.texture_library",
			"com.astercosm.yggdrasil.permission.admin.audit",
			"com.astercosm.yggdrasil.permission.admin.tasks",
		]);
	});

	it("maps admin pages to their scopes", () => {
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.overview]).toBe(
			"com.astercosm.yggdrasil.permission.admin.overview",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.about]).toBe(
			"com.astercosm.yggdrasil.permission.admin.overview",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.users]).toBe(
			"com.astercosm.yggdrasil.permission.admin.users",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.userInvitations]).toBe(
			"com.astercosm.yggdrasil.permission.admin.users",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.userGroups]).toBe(
			"com.astercosm.yggdrasil.permission.admin.users",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.minecraftProfiles]).toBe(
			"com.astercosm.yggdrasil.permission.admin.profiles",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.minecraftProfile]).toBe(
			"com.astercosm.yggdrasil.permission.admin.profiles",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.textureLibrary]).toBe(
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.textureLibraryDetail]).toBe(
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.textureLibraryReviews]).toBe(
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.textureLibraryReports]).toBe(
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.textureLibraryTags]).toBe(
			"com.astercosm.yggdrasil.permission.admin.texture_library",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.audit]).toBe(
			"com.astercosm.yggdrasil.permission.admin.audit",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.tasks]).toBe(
			"com.astercosm.yggdrasil.permission.admin.tasks",
		);
		expect(ADMIN_NAV_SCOPE_BY_PATH[adminPaths.userDetail]).toBe(
			"com.astercosm.yggdrasil.permission.admin.users",
		);
		expect(
			ADMIN_NAV_SCOPE_BY_PATH[
				adminPaths.settings as keyof typeof ADMIN_NAV_SCOPE_BY_PATH
			],
		).toBeUndefined();
	});

	it("maps every legacy short scope name to a namespaced scope", () => {
		expect(LEGACY_OPERATOR_SCOPE_IDS).toEqual({
			audit: "com.astercosm.yggdrasil.permission.admin.audit",
			overview: "com.astercosm.yggdrasil.permission.admin.overview",
			profiles: "com.astercosm.yggdrasil.permission.admin.profiles",
			tasks: "com.astercosm.yggdrasil.permission.admin.tasks",
			texture_library:
				"com.astercosm.yggdrasil.permission.admin.texture_library",
			users: "com.astercosm.yggdrasil.permission.admin.users",
		});
	});
});

describe("hasOperatorScope", () => {
	it("returns false for missing scopes", () => {
		expect(hasOperatorScope(undefined, OPERATOR_SCOPES[0])).toBe(false);
		expect(hasOperatorScope(null, OPERATOR_SCOPES[0])).toBe(false);
		expect(hasOperatorScope([], OPERATOR_SCOPES[0])).toBe(false);
	});

	it("returns true only when the scope is present", () => {
		expect(
			hasOperatorScope(
				["com.astercosm.yggdrasil.permission.admin.users"],
				"com.astercosm.yggdrasil.permission.admin.users",
			),
		).toBe(true);
		expect(
			hasOperatorScope(
				["com.astercosm.yggdrasil.permission.admin.users"],
				"com.astercosm.yggdrasil.permission.admin.audit",
			),
		).toBe(false);
	});
});

describe("firstAdminPathForScopes", () => {
	it.each([
		["com.astercosm.yggdrasil.permission.admin.overview", adminPaths.overview],
		["com.astercosm.yggdrasil.permission.admin.users", adminPaths.users],
		[
			"com.astercosm.yggdrasil.permission.admin.profiles",
			adminPaths.minecraftProfiles,
		],
		[
			"com.astercosm.yggdrasil.permission.admin.texture_library",
			adminPaths.textureLibrary,
		],
		["com.astercosm.yggdrasil.permission.admin.audit", adminPaths.audit],
		["com.astercosm.yggdrasil.permission.admin.tasks", adminPaths.tasks],
	] as const)("maps %s to its landing path", (scope, expected) => {
		expect(firstAdminPathForScopes([scope])).toBe(expected);
	});

	it("prefers the first scope in operator priority order", () => {
		expect(
			firstAdminPathForScopes([
				"com.astercosm.yggdrasil.permission.admin.tasks",
				"com.astercosm.yggdrasil.permission.admin.audit",
			]),
		).toBe(adminPaths.audit);
	});

	it("returns null when no operator scope is granted", () => {
		expect(firstAdminPathForScopes([])).toBeNull();
		expect(
			firstAdminPathForScopes([
				"com.astercosm.yggdrasil.permission.admin.settings",
			] as PermissionId[]),
		).toBeNull();
	});
});
