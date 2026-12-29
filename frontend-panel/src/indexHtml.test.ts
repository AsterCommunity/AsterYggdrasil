import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const html = readFileSync(path.resolve("index.html"), "utf8");

describe("index.html startup shell", () => {
	it("does not expose the server version in a meta tag", () => {
		expect(html).not.toContain("asteryggdrasil-version");
		expect(html).not.toContain("%ASTERYGGDRASIL_VERSION%");
	});

	it("preloads the configured wordmark for both color schemes", () => {
		expect(html).toContain(
			'<link rel="preload" as="image" href="%ASTERYGGDRASIL_WORDMARK_DARK_URL%" media="(prefers-color-scheme: light)" />',
		);
		expect(html).toContain(
			'<link rel="preload" as="image" href="%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%" media="(prefers-color-scheme: dark)" />',
		);
	});
});
