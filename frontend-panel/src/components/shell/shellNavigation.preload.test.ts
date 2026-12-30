import { describe, expect, it } from "vitest";
import {
	accountNavItems,
	adminAccessNavItems,
	adminContentNavItems,
	adminNavItems,
	adminSystemNavItems,
	personalNavItems,
} from "./shellNavigation";

const navItems = [
	...accountNavItems,
	...personalNavItems,
	...adminNavItems,
	...adminAccessNavItems,
	...adminContentNavItems,
	...adminSystemNavItems,
];

describe("shell navigation preloaders", () => {
	it("declares preloaders for every in-app route and skips document-landing routes", () => {
		const documentRoutes = navItems.filter((item) => item.reloadDocument);
		expect(documentRoutes.map((item) => item.to)).toEqual(["/textures"]);
		for (const item of navItems) {
			if (item.reloadDocument) {
				expect(item.preload).toBeUndefined();
			} else {
				expect(typeof item.preload, item.to).toBe("function");
			}
		}
	});

	it("resolves every preloader module", async () => {
		const preloads = navItems.flatMap((item) =>
			item.preload ? [item.preload()] : [],
		);
		const modules = await Promise.all(preloads);
		for (const module of modules) {
			expect(module).toBeTruthy();
		}
	});
});
