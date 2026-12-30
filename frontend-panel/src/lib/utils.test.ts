import { describe, expect, it } from "vitest";
import { cn, folderTreeRowClass, sidebarNavItemClass } from "./utils";

describe("utils", () => {
	it("merges conflicting tailwind classes and ignores falsy values", () => {
		expect(cn("px-2", false, undefined, "px-4", "text-sm")).toBe(
			"px-4 text-sm",
		);
		expect(cn("bg-card", { "text-foreground": true, hidden: false })).toBe(
			"bg-card text-foreground",
		);
	});

	it("marks active and inactive sidebar items differently", () => {
		const active = sidebarNavItemClass(true, "extra-class");
		const inactive = sidebarNavItemClass(false);

		expect(active).toContain("bg-accent");
		expect(active).toContain("font-medium");
		expect(active).toContain("extra-class");
		expect(inactive).toContain("text-muted-foreground");
		expect(inactive).not.toContain("font-medium");
	});

	it("marks active and inactive folder tree rows differently", () => {
		const active = folderTreeRowClass(true, ["custom"]);
		const inactive = folderTreeRowClass(false);

		expect(active).toContain("bg-accent");
		expect(active).toContain("custom");
		expect(inactive).toContain("text-foreground");
		expect(inactive).not.toContain("bg-accent text-accent-foreground");
	});
});
