import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DEFAULT_BRANDING } from "@/lib/branding";
import { BrandMark } from "./BrandMark";

let resolvedTheme: "light" | "dark" = "light";

vi.mock("@/stores/themeStore", () => ({
	useThemeStore: (selector: (state: { resolvedTheme: string }) => unknown) =>
		selector({ resolvedTheme }),
}));

const branding = {
	...DEFAULT_BRANDING,
	wordmarkDarkUrl: "/wordmark-dark.svg",
	wordmarkLightUrl: "/wordmark-light.svg",
};

describe("BrandMark", () => {
	it("uses the dark-ink wordmark on light surfaces", () => {
		resolvedTheme = "light";
		render(<BrandMark branding={branding} />);
		expect(screen.getByRole("img", { name: "AsterYggdrasil" })).toHaveAttribute(
			"src",
			"/wordmark-dark.svg",
		);
	});

	it("uses the light-ink wordmark on dark surfaces", () => {
		resolvedTheme = "dark";
		render(<BrandMark branding={branding} />);
		expect(screen.getByRole("img", { name: "AsterYggdrasil" })).toHaveAttribute(
			"src",
			"/wordmark-light.svg",
		);
	});

	it("falls back to the bundled favicon when no wordmark is configured", () => {
		resolvedTheme = "light";
		render(<BrandMark branding={DEFAULT_BRANDING} />);
		expect(screen.getByRole("img", { name: "AsterYggdrasil" })).toHaveAttribute(
			"src",
			"/favicon.svg",
		);
	});
});
