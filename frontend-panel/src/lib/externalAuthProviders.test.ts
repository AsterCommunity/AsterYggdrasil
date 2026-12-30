import { describe, expect, it } from "vitest";
import {
	externalAuthKindIconPath,
	normalizeExternalAuthIconUrl,
} from "./externalAuthProviders";

describe("externalAuthKindIconPath", () => {
	it("maps every known provider kind to its bundled logo", () => {
		expect(externalAuthKindIconPath("generic_oauth2")).toBe(
			"/static/external-auth/oauth-logo.svg",
		);
		expect(externalAuthKindIconPath("github")).toBe(
			"/static/external-auth/github-logo.svg",
		);
		expect(externalAuthKindIconPath("google")).toBe(
			"/static/external-auth/google-logo.svg",
		);
		expect(externalAuthKindIconPath("microsoft")).toBe(
			"/static/external-auth/microsoft-logo.svg",
		);
		expect(externalAuthKindIconPath("qq")).toBe(
			"/static/external-auth/qq-logo.svg",
		);
		expect(externalAuthKindIconPath("oidc")).toBe(
			"/static/external-auth/openid-seeklogo.svg",
		);
		expect(
			externalAuthKindIconPath(
				"unknown" as Parameters<typeof externalAuthKindIconPath>[0],
			),
		).toBe("/static/external-auth/default-logo.svg");
	});
});

describe("normalizeExternalAuthIconUrl", () => {
	it("returns an empty string for blank or missing values", () => {
		expect(normalizeExternalAuthIconUrl(undefined)).toBe("");
		expect(normalizeExternalAuthIconUrl(null)).toBe("");
		expect(normalizeExternalAuthIconUrl("   ")).toBe("");
	});

	it("keeps trimmed relative paths and https URLs", () => {
		expect(normalizeExternalAuthIconUrl("  /static/logo.svg  ")).toBe(
			"/static/logo.svg",
		);
		expect(
			normalizeExternalAuthIconUrl("https://cdn.example.com/logo.svg"),
		).toBe("https://cdn.example.com/logo.svg");
	});

	it("rejects protocol-relative, non-https, malformed, and hash URLs", () => {
		for (const invalid of [
			"//evil.example/logo.svg",
			"http://cdn.example.com/logo.svg",
			"javascript:alert(1)",
			"data:image/svg+xml,<svg/>",
			"not a url",
			"/logo.svg#fragment",
			"https://cdn.example.com/logo.svg#fragment",
		]) {
			expect(normalizeExternalAuthIconUrl(invalid)).toBe("");
		}
	});

	it("still validates relative URLs when location is unavailable", () => {
		const originalLocation = globalThis.location;
		Object.defineProperty(globalThis, "location", {
			configurable: true,
			value: undefined,
		});
		try {
			expect(normalizeExternalAuthIconUrl("/logo.svg")).toBe("/logo.svg");
			expect(normalizeExternalAuthIconUrl("/logo.svg#frag")).toBe("");
		} finally {
			Object.defineProperty(globalThis, "location", {
				configurable: true,
				value: originalLocation,
			});
		}
	});
});
