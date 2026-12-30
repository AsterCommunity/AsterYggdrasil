import { afterEach, describe, expect, it } from "vitest";
import {
	applyBranding,
	DEFAULT_BRANDING,
	formatDocumentTitle,
	resolveBranding,
} from "./branding";

afterEach(() => {
	document.head.innerHTML = "";
	document.title = "";
});

describe("resolveBranding", () => {
	it("falls back to defaults when no branding is provided", () => {
		expect(resolveBranding()).toEqual(DEFAULT_BRANDING);
		expect(resolveBranding(null)).toEqual(DEFAULT_BRANDING);
	});

	it("normalizes text and rejects unresolved placeholders", () => {
		expect(
			resolveBranding({
				description: "  Custom description  ",
				title: "  My Server  ",
			}),
		).toMatchObject({
			description: "Custom description",
			title: "My Server",
		});

		expect(
			resolveBranding({
				description: "   ",
				title: "%ASTERYGGDRASIL_TITLE%",
			}),
		).toMatchObject({
			description: DEFAULT_BRANDING.description,
			title: DEFAULT_BRANDING.title,
		});
	});

	it("accepts relative and secure absolute asset URLs only", () => {
		const resolved = resolveBranding({
			favicon_url: " /custom-icon.svg ",
			wordmark_dark_url: "https://cdn.example.com/dark.svg",
			wordmark_light_url: "http://cdn.example.com/light.svg",
		});
		expect(resolved.faviconUrl).toBe("/custom-icon.svg");
		expect(resolved.wordmarkDarkUrl).toBe("https://cdn.example.com/dark.svg");
		expect(resolved.wordmarkLightUrl).toBe("http://cdn.example.com/light.svg");

		for (const invalid of [
			"//evil.example/icon.svg",
			"javascript:alert(1)",
			"data:image/svg+xml,abc",
			"/has space.svg",
			"relative.svg",
			"%ASTERYGGDRASIL_FAVICON%",
		]) {
			expect(resolveBranding({ favicon_url: invalid }).faviconUrl).toBe(
				DEFAULT_BRANDING.faviconUrl,
			);
		}
	});
});

describe("applyBranding", () => {
	it("creates and then updates document metadata tags", () => {
		const branding = {
			description: "First description",
			faviconUrl: "/icon-one.svg",
			title: "First title",
			wordmarkDarkUrl: "/dark.svg",
			wordmarkLightUrl: "/light.svg",
		};

		applyBranding(branding);

		expect(document.title).toBe("First title");
		expect(
			document.head.querySelector<HTMLMetaElement>('meta[name="description"]')
				?.content,
		).toBe("First description");
		expect(
			document.head.querySelector<HTMLLinkElement>('link[rel="icon"]')?.href,
		).toContain("/icon-one.svg");
		expect(
			document.head.querySelector<HTMLLinkElement>(
				'link[rel="apple-touch-icon"]',
			)?.href,
		).toContain("/icon-one.svg");

		const existingIcon =
			document.head.querySelector<HTMLLinkElement>('link[rel="icon"]');
		existingIcon?.setAttribute("type", "image/svg+xml");

		applyBranding({
			...branding,
			description: "Second description",
			faviconUrl: "/icon-two.svg",
			title: "Second title",
		});

		expect(document.title).toBe("Second title");
		expect(
			document.head.querySelectorAll('meta[name="description"]'),
		).toHaveLength(1);
		expect(document.head.querySelectorAll('link[rel="icon"]')).toHaveLength(1);
		expect(
			document.head
				.querySelector<HTMLLinkElement>('link[rel="icon"]')
				?.getAttribute("href"),
		).toBe("/icon-two.svg");
		expect(existingIcon?.hasAttribute("type")).toBe(false);
		expect(
			document.head.querySelector<HTMLMetaElement>('meta[name="description"]')
				?.content,
		).toBe("Second description");
	});
});

describe("formatDocumentTitle", () => {
	it("combines page and app titles when they differ", () => {
		expect(formatDocumentTitle("My Server", "Sign in")).toBe(
			"Sign in · My Server",
		);
	});

	it("returns only the app title for empty or duplicate page titles", () => {
		expect(formatDocumentTitle("My Server", undefined)).toBe("My Server");
		expect(formatDocumentTitle("My Server", "   ")).toBe("My Server");
		expect(formatDocumentTitle("My Server", "My Server")).toBe("My Server");
		expect(formatDocumentTitle(undefined, undefined)).toBe(
			DEFAULT_BRANDING.title,
		);
		expect(formatDocumentTitle("   ", "Home")).toBe(
			`Home · ${DEFAULT_BRANDING.title}`,
		);
	});
});
