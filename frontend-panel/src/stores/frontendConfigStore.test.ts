import { beforeEach, describe, expect, it, vi } from "vitest";
import { STORAGE_KEYS } from "@/lib/storage";
import type { PublicFrontendConfig } from "@/types/api";

const frontendConfigServiceMock = vi.hoisted(() => ({
	get: vi.fn(),
}));

vi.mock("@/services/frontendConfigService", () => ({
	frontendConfigService: frontendConfigServiceMock,
}));

const frontendConfig = {
	version: 1,
	csrf_cookie_name: "ygg-csrf",
	branding: {
		allow_user_registration: true,
		mail_configured: false,
		mail_links_available: false,
		passkey_login_enabled: false,
		description: "A test Yggdrasil server",
		favicon_url: "/test-icon.svg",
		site_urls: ["https://example.test"],
		title: "TestYggdrasil",
		wordmark_dark_url: "/wordmark-dark.svg",
		wordmark_light_url: "/wordmark-light.svg",
	},
	yggdrasil: {
		allow_cape_upload: true,
		allow_profile_name_login: true,
		allow_skin_upload: true,
		max_texture_pixels: 4096 * 4096,
		max_texture_upload_bytes: 4 * 1024 * 1024,
		public_base_urls: ["https://example.test/api/yggdrasil"],
		server_name: "TestYggdrasil",
		skin_domains: ["textures.example.test"],
	},
} satisfies PublicFrontendConfig;

async function loadStore() {
	vi.resetModules();
	return await import("@/stores/frontendConfigStore");
}

describe("frontendConfigStore cache", () => {
	beforeEach(() => {
		localStorage.clear();
		frontendConfigServiceMock.get.mockReset();
		frontendConfigServiceMock.get.mockResolvedValue(frontendConfig);
		document.title = "";
		document.head.innerHTML = "";
	});

	it("hydrates initial state from a valid cached config", async () => {
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			JSON.stringify({
				config: frontendConfig,
				cachedAt: 123,
			}),
		);

		const { useFrontendConfigStore } = await loadStore();

		expect(useFrontendConfigStore.getState()).toMatchObject({
			allowUserRegistration: true,
			mailConfigured: false,
			mailLinksAvailable: false,
			passkeyLoginEnabled: false,
			isLoaded: true,
			yggdrasil: {
				server_name: "TestYggdrasil",
			},
		});
		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"TestYggdrasil",
		);
	});

	it("offers the mail entry points and assumes mail delivery when a cached config predates the mail flags", async () => {
		const {
			mail_configured: _,
			mail_links_available: _links,
			...olderBranding
		} = frontendConfig.branding;
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			JSON.stringify({
				config: { ...frontendConfig, branding: olderBranding },
				cachedAt: 123,
			}),
		);

		const { useFrontendConfigStore } = await loadStore();

		expect(useFrontendConfigStore.getState().mailLinksAvailable).toBe(true);
		expect(useFrontendConfigStore.getState().mailConfigured).toBe(true);
	});

	it("reads mail delivery and mailed links as separate signals", async () => {
		frontendConfigServiceMock.get.mockResolvedValue({
			...frontendConfig,
			branding: {
				...frontendConfig.branding,
				mail_configured: true,
				mail_links_available: false,
			},
		});
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load();

		expect(useFrontendConfigStore.getState()).toMatchObject({
			mailConfigured: true,
			mailLinksAvailable: false,
		});
	});

	it("removes malformed JSON cache entries during startup", async () => {
		localStorage.setItem(STORAGE_KEYS.cachedFrontendConfig, "{");

		const { useFrontendConfigStore } = await loadStore();

		expect(useFrontendConfigStore.getState().isLoaded).toBe(false);
		expect(localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig)).toBeNull();
	});

	it("removes invalid cache shapes during startup", async () => {
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			JSON.stringify({
				config: {
					version: 1,
				},
			}),
		);

		const { useFrontendConfigStore } = await loadStore();

		expect(useFrontendConfigStore.getState().isLoaded).toBe(false);
		expect(localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig)).toBeNull();
	});

	it("drops a cached config from before the server named its CSRF cookie", async () => {
		const { csrf_cookie_name: _, ...beforeUpgrade } = frontendConfig;
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			JSON.stringify({ config: beforeUpgrade, cachedAt: 123 }),
		);

		const { useFrontendConfigStore } = await loadStore();

		expect(useFrontendConfigStore.getState().isLoaded).toBe(false);
		expect(localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig)).toBeNull();
	});

	it("sends the CSRF token from the cookie the config names", async () => {
		const { useFrontendConfigStore } = await loadStore();
		const { getCsrfToken } = await import("@/services/csrf");
		// biome-ignore lint/suspicious/noDocumentCookie: jsdom tests need direct cookie mutation.
		document.cookie = "ygg-csrf=token-from-cookie; path=/";

		await useFrontendConfigStore.getState().load({ force: true });

		expect(getCsrfToken()).toBe("token-from-cookie");
		// biome-ignore lint/suspicious/noDocumentCookie: jsdom tests need direct cookie mutation.
		document.cookie =
			"ygg-csrf=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/";
	});

	it("lets a refresh without a cached config wait for the CSRF cookie name", async () => {
		// No cached config, and the access token has expired: the refresh the
		// first request triggers runs while the config is still loading.
		let resolveConfig: (config: typeof frontendConfig) => void = () => {};
		frontendConfigServiceMock.get.mockReturnValue(
			new Promise((resolve) => {
				resolveConfig = resolve;
			}),
		);
		const { useFrontendConfigStore } = await loadStore();
		const { api } = await import("@/services/http");
		// biome-ignore lint/suspicious/noDocumentCookie: jsdom tests need direct cookie mutation.
		document.cookie = "ygg-csrf=token-from-cookie; path=/";
		const loading = useFrontendConfigStore.getState().load();
		let refreshHeader: string | null | undefined;
		api.client.defaults.adapter = (config) => {
			refreshHeader =
				config.headers && typeof config.headers.get === "function"
					? (config.headers.get("X-CSRF-Token") as string | null)
					: null;
			return Promise.resolve({
				config,
				data: { code: "success", msg: "", data: { expires_in: 900 } },
				headers: {},
				status: 200,
				statusText: "OK",
			});
		};

		const refresh = api.post("/auth/refresh");
		resolveConfig(frontendConfig);
		await Promise.all([loading, refresh]);

		expect(refreshHeader).toBe("token-from-cookie");
		expect(frontendConfigServiceMock.get).toHaveBeenCalledTimes(1);
		// biome-ignore lint/suspicious/noDocumentCookie: jsdom tests need direct cookie mutation.
		document.cookie =
			"ygg-csrf=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/";
	});

	it("writes fetched configs to cache", async () => {
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load({ force: true });

		expect(frontendConfigServiceMock.get).toHaveBeenCalledTimes(1);
		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"TestYggdrasil",
		);
		expect(localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig)).toContain(
			"TestYggdrasil",
		);
	});

	it("applies fetched configs when cache writes fail", async () => {
		const setItemSpy = vi
			.spyOn(Storage.prototype, "setItem")
			.mockImplementation(() => {
				throw new Error("cache write blocked");
			});

		try {
			const { useFrontendConfigStore } = await loadStore();

			await useFrontendConfigStore.getState().load({ force: true });

			expect(useFrontendConfigStore.getState()).toMatchObject({
				isLoaded: true,
				passkeyLoginEnabled: false,
			});
			expect(useFrontendConfigStore.getState().branding.title).toBe(
				"TestYggdrasil",
			);
		} finally {
			setItemSpy.mockRestore();
		}
	});

	it("falls back to defaults when the fetched config is invalid", async () => {
		frontendConfigServiceMock.get.mockResolvedValue({
			version: 1,
		});
		const warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});

		try {
			const { useFrontendConfigStore } = await loadStore();

			await useFrontendConfigStore.getState().load({ force: true });

			expect(useFrontendConfigStore.getState()).toMatchObject({
				allowUserRegistration: true,
				config: null,
				isLoaded: true,
				yggdrasil: null,
			});
		} finally {
			warnSpy.mockRestore();
		}
	});
});
