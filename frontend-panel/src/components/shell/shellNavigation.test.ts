import { describe, expect, it } from "vitest";
import { adminPaths } from "@/router/routePaths";
import { getShellNavSections } from "./shellNavigation";

function adminLinks(isAdmin: boolean, operatorScopes: string[]) {
	return getShellNavSections({ isAdmin, operatorScopes })
		.filter((section) => section.view === "admin")
		.flatMap((section) => section.items.map((item) => item.to));
}

describe("account navigation", () => {
	it("splits the player space into workspace and personal sections", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: [],
		});

		expect(sections.map((section) => section.id)).toEqual([
			"workspace",
			"personal",
		]);
		expect(sections[0]?.items.map((item) => item.to)).toEqual([
			"/app/account",
			"/app/account/profiles",
			"/app/account/wardrobe",
			"/textures",
		]);
		expect(sections[1]?.items.map((item) => item.to)).toEqual([
			"/app/account/settings",
			"/app/account/audit",
			"/app/account/help",
		]);
	});

	it("hides the texture library entry when the library is disabled", () => {
		const sections = getShellNavSections({
			isAdmin: false,
			operatorScopes: [],
			textureLibraryEnabled: false,
		});

		expect(sections[0]?.items.map((item) => item.to)).not.toContain(
			"/textures",
		);
	});
});

describe("admin navigation", () => {
	it("shows operators neither the settings nor the session forward servers", () => {
		const links = adminLinks(false, [
			"com.astercosm.yggdrasil.permission.admin.users",
			// A scope no longer granted, as a stale session cache might still list it.
			"com.astercosm.yggdrasil.permission.admin.settings",
		]);

		expect(links).toContain(adminPaths.users);
		expect(links).not.toContain(adminPaths.settings);
		expect(links).not.toContain(adminPaths.yggdrasilForwarding);
	});

	it("shows administrators every grouped admin section", () => {
		const sections = getShellNavSections({ isAdmin: true, operatorScopes: [] });
		const links = sections
			.filter((section) => section.view === "admin")
			.flatMap((section) => section.items.map((item) => item.to));

		expect(sections.map((section) => section.id)).toEqual([
			"workspace",
			"personal",
			"admin",
			"admin-access",
			"admin-content",
			"admin-system",
		]);
		expect(links).toContain(adminPaths.settings);
		expect(links).toContain(adminPaths.yggdrasilForwarding);
		expect(links).toEqual(
			expect.arrayContaining([
				adminPaths.users,
				adminPaths.userGroups,
				adminPaths.minecraftProfiles,
				adminPaths.externalAuth,
				adminPaths.textureLibrary,
				adminPaths.textureLibraryReviews,
				adminPaths.textureLibraryReports,
				adminPaths.textureLibraryTags,
				adminPaths.tasks,
				adminPaths.audit,
				adminPaths.about,
			]),
		);
		// Invitations live under Users, like Drive, instead of a separate nav entry.
		expect(links).not.toContain(adminPaths.userInvitations);
	});
});
