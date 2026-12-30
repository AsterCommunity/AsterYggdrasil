import { describe, expect, it } from "vitest";
import { adminPaths, publicPaths } from "@/router/routePaths";
import type { PermissionId } from "@/types/api";
import {
	accountNavItems,
	adminAccessNavItems,
	adminContentNavItems,
	adminNavItems,
	adminSystemNavItems,
	getShellNavSections,
	isShellNavItemActive,
	personalNavItems,
} from "./shellNavigation";

const textureLibraryItem = adminContentNavItems.find(
	(item) => item.to === adminPaths.textureLibrary,
);
const profilesItem = accountNavItems.find(
	(item) => item.to === "/app/account/profiles",
);

function defined<T>(value: T | undefined): T {
	if (value === undefined) throw new Error("expected navigation item");
	return value;
}

describe("isShellNavItemActive", () => {
	it("uses a custom activeMatch instead of the pathname prefix", () => {
		expect(textureLibraryItem).toBeDefined();
		expect(
			isShellNavItemActive(
				{ activeMatch: textureLibraryItem?.activeMatch, to: "/custom" },
				adminPaths.textureLibrary,
			),
		).toBe(true);
		expect(
			isShellNavItemActive(
				{ activeMatch: textureLibraryItem?.activeMatch, to: "/custom" },
				"/app/admin/texture-library/12",
			),
		).toBe(true);
		expect(
			isShellNavItemActive(
				{ activeMatch: textureLibraryItem?.activeMatch, to: "/custom" },
				adminPaths.textureLibraryReviews,
			),
		).toBe(false);
		expect(
			isShellNavItemActive(
				{ activeMatch: textureLibraryItem?.activeMatch, to: "/custom" },
				adminPaths.textureLibraryReports,
			),
		).toBe(false);
		expect(
			isShellNavItemActive(
				{ activeMatch: textureLibraryItem?.activeMatch, to: "/custom" },
				adminPaths.textureLibraryTags,
			),
		).toBe(false);
		expect(
			isShellNavItemActive(
				{ activeMatch: textureLibraryItem?.activeMatch, to: "/custom" },
				"/app/admin/texture-library-extra",
			),
		).toBe(false);
	});

	it("matches end items only at their exact path", () => {
		const overview = defined(adminNavItems[0]);
		expect(isShellNavItemActive(overview, adminPaths.overview)).toBe(true);
		expect(isShellNavItemActive(overview, adminPaths.users)).toBe(false);
		expect(isShellNavItemActive(overview, `${adminPaths.overview}/`)).toBe(
			false,
		);
		expect(
			isShellNavItemActive(
				{ activeMatch: () => true, end: true, to: "/ignored" },
				"/elsewhere",
			),
		).toBe(true);
	});

	it("matches prefix items at their exact path and below", () => {
		const profiles = defined(profilesItem);
		expect(isShellNavItemActive(profiles, "/app/account/profiles")).toBe(true);
		expect(isShellNavItemActive(profiles, "/app/account/profiles/123")).toBe(
			true,
		);
		expect(isShellNavItemActive(profiles, "/app/account/profiles-other")).toBe(
			false,
		);
		expect(isShellNavItemActive(profiles, "/app/account/profile")).toBe(false);
	});
});

describe("getShellNavSections visibility", () => {
	it("hides every admin section without admin rights or operator scopes", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: [],
		});

		expect(sections.map((section) => section.id)).toEqual([
			"workspace",
			"personal",
		]);
		expect(sections.every((section) => section.view === "account")).toBe(true);
	});

	it("shows only the sections covered by the operator scopes", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: ["com.astercosm.yggdrasil.permission.admin.users"],
		});
		const adminSections = sections.filter(
			(section) => section.view === "admin",
		);

		expect(adminSections.map((section) => section.id)).toEqual([
			"admin-access",
		]);
		expect(adminSections[0]?.items.map((item) => item.to)).toEqual([
			adminPaths.users,
			adminPaths.userGroups,
		]);
	});

	it("shows only profile access when the profiles scope is granted", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: ["com.astercosm.yggdrasil.permission.admin.profiles"],
		});
		const adminSections = sections.filter(
			(section) => section.view === "admin",
		);

		expect(adminSections.map((section) => section.id)).toEqual([
			"admin-access",
		]);
		expect(adminSections[0]?.items.map((item) => item.to)).toEqual([
			adminPaths.minecraftProfiles,
		]);
	});

	it("shows the content section when the texture library scope is granted", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: [
				"com.astercosm.yggdrasil.permission.admin.texture_library",
			],
		});
		const adminSections = sections.filter(
			(section) => section.view === "admin",
		);

		expect(adminSections.map((section) => section.id)).toEqual([
			"admin-content",
		]);
		expect(adminSections[0]?.items.map((item) => item.to)).toEqual([
			adminPaths.textureLibrary,
			adminPaths.textureLibraryReviews,
			adminPaths.textureLibraryReports,
			adminPaths.textureLibraryTags,
		]);
	});

	it("maps the overview scope to the overview and about entries only", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: ["com.astercosm.yggdrasil.permission.admin.overview"],
		});
		const adminSections = sections.filter(
			(section) => section.view === "admin",
		);

		expect(adminSections.map((section) => section.id)).toEqual([
			"admin",
			"admin-system",
		]);
		expect(adminSections[0]?.items.map((item) => item.to)).toEqual([
			adminPaths.overview,
		]);
		expect(adminSections[1]?.items.map((item) => item.to)).toEqual([
			adminPaths.about,
		]);
	});

	it("ignores unknown scopes and scope-shaped strings for admin-only entries", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: [
				"com.astercosm.yggdrasil.permission.admin.settings",
				"not-a-scope",
			] as PermissionId[],
		});

		expect(sections.map((section) => section.id)).toEqual([
			"workspace",
			"personal",
		]);
	});

	it("honors the texture library toggle without mutating the exported items", () => {
		const sections = getShellNavSections({
			isAdmin: true,
			operatorScopes: [],
			textureLibraryEnabled: false,
		});

		expect(sections[0]?.items.map((item) => item.to)).not.toContain(
			publicPaths.textureLibrary,
		);
		expect(accountNavItems.map((item) => item.to)).toContain(
			publicPaths.textureLibrary,
		);
	});
});

describe("shell navigation item metadata", () => {
	it("provides labels and icons for every grouped item", () => {
		const allItems = [
			...accountNavItems,
			...personalNavItems,
			...adminNavItems,
			...adminAccessNavItems,
			...adminContentNavItems,
			...adminSystemNavItems,
		];

		for (const item of allItems) {
			expect(item.labelKey).toBeTruthy();
			expect(item.icon).toBeTruthy();
			if (item.reloadDocument) {
				expect(item.preload).toBeUndefined();
			} else {
				expect(typeof item.preload).toBe("function");
			}
		}
		expect(
			accountNavItems.find((item) => item.to === publicPaths.textureLibrary)
				?.reloadDocument,
		).toBe(true);
	});
});
