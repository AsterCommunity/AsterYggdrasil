import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const API_META = "asteryggdrasil-api-base-url";
const ROOT_META = "asteryggdrasil-root-base-url";

function setMeta(name: string, content: string) {
	const meta = document.createElement("meta");
	meta.name = name;
	meta.content = content;
	document.head.append(meta);
}

describe("runtime endpoint wiring", () => {
	beforeEach(() => {
		document.head.innerHTML = "";
		vi.unstubAllEnvs();
		vi.resetModules();
	});

	afterEach(() => {
		document.head.innerHTML = "";
		vi.unstubAllEnvs();
	});

	it("points axios clients and Yggdrasil roots at meta endpoints", async () => {
		setMeta(API_META, "https://api.example.com/api/v1/");
		setMeta(ROOT_META, "https://api.example.com/");

		const { api } = await import("./http");
		const { yggdrasilApiRoot } = await import("./yggdrasilService");

		expect(api.client.defaults.baseURL).toBe("https://api.example.com/api/v1");
		expect(api.rootClient.defaults.baseURL).toBe("https://api.example.com");
		expect(yggdrasilApiRoot()).toBe("https://api.example.com/api/yggdrasil");
	});

	it("keeps same-origin defaults when no meta or env is configured", async () => {
		vi.stubEnv("VITE_API_BASE_URL", "");
		vi.stubEnv("VITE_ROOT_BASE_URL", "");

		const { api } = await import("./http");

		expect(api.client.defaults.baseURL).toBe("/api/v1");
		expect(api.rootClient.defaults.baseURL).toBe("");
	});
});
