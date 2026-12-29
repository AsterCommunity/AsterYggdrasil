import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
	DEFAULT_API_BASE_URL,
	DEFAULT_ROOT_BASE_URL,
	resolveApiBaseUrl,
	resolveRootBaseUrl,
} from "./app";

const API_META = "asteryggdrasil-api-base-url";
const ROOT_META = "asteryggdrasil-root-base-url";

function setMeta(name: string, content: string) {
	const meta = document.createElement("meta");
	meta.name = name;
	meta.content = content;
	document.head.append(meta);
}

describe("runtime endpoint config", () => {
	beforeEach(() => {
		document.head.innerHTML = "";
		vi.unstubAllEnvs();
		vi.resetModules();
	});

	afterEach(() => {
		document.head.innerHTML = "";
		vi.unstubAllEnvs();
	});

	it("prefers meta over build env and defaults for each endpoint", () => {
		expect(
			resolveApiBaseUrl(
				"https://api.example.com/api/v1/",
				"https://env.example.com/api/v1",
			),
		).toBe("https://api.example.com/api/v1");
		expect(
			resolveRootBaseUrl("https://api.example.com/", "https://env.example.com"),
		).toBe("https://api.example.com");
		expect(
			resolveApiBaseUrl(undefined, "https://env.example.com/api/v1/"),
		).toBe("https://env.example.com/api/v1");
		expect(resolveRootBaseUrl(undefined, "/backend/")).toBe("/backend");
		expect(resolveApiBaseUrl(undefined, undefined)).toBe(DEFAULT_API_BASE_URL);
		expect(resolveRootBaseUrl(undefined, undefined)).toBe(
			DEFAULT_ROOT_BASE_URL,
		);
	});

	it("normalizes relative and root-relative base paths", () => {
		expect(resolveApiBaseUrl("/api/v1/")).toBe("/api/v1");
		expect(resolveApiBaseUrl("/")).toBe("");
		expect(resolveRootBaseUrl("/backend/")).toBe("/backend");
		expect(resolveRootBaseUrl("/")).toBe("");
		expect(resolveRootBaseUrl("https://api.example.com//")).toBe(
			"https://api.example.com",
		);
	});

	it.each([
		"",
		"   ",
		"%ASTERYGGDRASIL_API_BASE_URL%",
		"https://api.example.com/%ASTERYGGDRASIL_API_BASE_URL%/",
		"//api.example.com",
		"api/v1",
		"javascript:alert(1)",
		"ftp://api.example.com",
		"https://api.example.com/api/v1?x=1",
		"https://api.example.com/api/v1#hash",
		"https://api.example.com/api v1",
		"/api/v1?x=1",
		"/api/../v1",
	])("ignores invalid meta value %j and falls back to env", (invalid) => {
		expect(resolveApiBaseUrl(invalid, "https://env.example.com/api/v1/")).toBe(
			"https://env.example.com/api/v1",
		);
		expect(resolveRootBaseUrl(invalid, "https://env.example.com/")).toBe(
			"https://env.example.com",
		);
	});

	it("falls back to defaults when both meta and env are invalid", () => {
		expect(resolveApiBaseUrl("javascript:alert(1)", "api/v1")).toBe(
			DEFAULT_API_BASE_URL,
		);
		expect(resolveRootBaseUrl("//evil.example", "ftp://evil.example")).toBe(
			DEFAULT_ROOT_BASE_URL,
		);
	});

	it("reads both meta tags from the document and exposes rebased URLs", async () => {
		setMeta(API_META, "https://api.example.com/api/v1/");
		setMeta(ROOT_META, "https://api.example.com/");
		const { config, resolveApiUrl, resolveRootUrl } = await import("./app");

		expect(config.apiBaseUrl).toBe("https://api.example.com/api/v1");
		expect(config.rootBaseUrl).toBe("https://api.example.com");
		expect(resolveApiUrl("/auth/profile/avatar/512?v=3")).toBe(
			"https://api.example.com/api/v1/auth/profile/avatar/512?v=3",
		);
		expect(resolveRootUrl("/api/v1/texture-images/abc")).toBe(
			"https://api.example.com/api/v1/texture-images/abc",
		);
		expect(resolveRootUrl("https://cdn.example.com/skin.png")).toBe(
			"https://cdn.example.com/skin.png",
		);
		expect(resolveApiUrl("https://gravatar.example/avatar")).toBe(
			"https://gravatar.example/avatar",
		);
	});

	it("ignores placeholder meta tags and uses the build env", async () => {
		setMeta(API_META, "%ASTERYGGDRASIL_API_BASE_URL%");
		setMeta(ROOT_META, "  ");
		vi.stubEnv("VITE_API_BASE_URL", "https://env.example.com/api/v1/");
		vi.stubEnv("VITE_ROOT_BASE_URL", "https://env.example.com/");

		const { config } = await import("./app");

		expect(config.apiBaseUrl).toBe("https://env.example.com/api/v1");
		expect(config.rootBaseUrl).toBe("https://env.example.com");
	});
});
