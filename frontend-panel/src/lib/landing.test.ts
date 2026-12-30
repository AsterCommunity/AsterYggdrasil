import { describe, expect, it, vi } from "vitest";
import { goToLandingPage } from "./landing";

describe("landing", () => {
	it("replaces location", () => {
		const replace = vi.fn();
		const original = window.location;
		Object.defineProperty(window, "location", {
			configurable: true,
			value: { ...original, replace },
		});
		try {
			goToLandingPage("/textures/1");
			expect(replace).toHaveBeenCalledWith("/textures/1");
		} finally {
			Object.defineProperty(window, "location", {
				configurable: true,
				value: original,
			});
		}
	});
});
