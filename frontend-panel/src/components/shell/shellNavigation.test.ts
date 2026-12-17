import { describe, expect, it } from "vitest";
import { adminPaths } from "@/router/routePaths";
import { getShellNavSections } from "./shellNavigation";

function adminLinks(isAdmin: boolean, operatorScopes: string[]) {
	const admin = getShellNavSections({ isAdmin, operatorScopes }).find(
		(section) => section.id === "admin",
	);
	return admin?.items.map((item) => item.to) ?? [];
}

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

	it("shows administrators both", () => {
		const links = adminLinks(true, []);

		expect(links).toContain(adminPaths.settings);
		expect(links).toContain(adminPaths.yggdrasilForwarding);
	});
});
