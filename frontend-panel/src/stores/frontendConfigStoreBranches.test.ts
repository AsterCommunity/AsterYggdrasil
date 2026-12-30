import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { STORAGE_KEYS } from "@/lib/storage";
import { deferred } from "@/test/deferred";
import type { PublicFrontendConfig } from "@/types/api";

const frontendConfigServiceMock = vi.hoisted(() => ({
	get: vi.fn(),
}));

vi.mock("@/services/frontendConfigService", () => ({
	frontendConfigService: frontendConfigServiceMock,
}));

const frontendConfig = {
	branding: {
		allow_user_registration: true,
		description: "A test Yggdrasil server",
		favicon_url: "/test-icon.svg",
		mail_configured: true,
		mail_links_available: true,
		passkey_login_enabled: true,
		site_urls: ["https://example.test"],
		title: "TestYggdrasil",
		wordmark_dark_url: "/wordmark-dark.svg",
		wordmark_light_url: "/wordmark-light.svg",
	},
	captcha: {
		enabled: true,
		invitation_accept_required: false,
		login_required: true,
		register_activation_resend_required: false,
		register_required: false,
	},
	csrf_cookie_name: "ygg-csrf",
	texture_library: {
		enabled: true,
		review_required: true,
	},
	version: 1,
	yggdrasil: {
		allow_cape_upload: true,
		allow_profile_name_login: true,
		allow_skin_upload: true,
		max_texture_pixels: 4096 * 4096,
		max_texture_upload_bytes: 4 * 1024 * 1024,
		public_base_urls: ["https://example.test/yggdrasil"],
		server_name: "TestYggdrasil",
		skin_domains: ["textures.example.test"],
	},
} satisfies PublicFrontendConfig;

function cachedPayload(title: string) {
	return JSON.stringify({
		cachedAt: 123,
		config: {
			...frontendConfig,
			branding: { ...frontendConfig.branding, title },
		},
	});
}

async function loadStore() {
	vi.resetModules();
	return await import("@/stores/frontendConfigStore");
}

let warnSpy: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
	localStorage.clear();
	frontendConfigServiceMock.get.mockReset();
	frontendConfigServiceMock.get.mockResolvedValue(frontendConfig);
	document.title = "";
	document.head.innerHTML = "";
	warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
});

afterEach(() => {
	warnSpy.mockRestore();
});

describe("frontendConfigStore runtime and cache lifecycle", () => {
	it("initFrontendConfigRuntime applies the cached branding to the document", async () => {
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			cachedPayload("Cached Yggdrasil"),
		);
		const { initFrontendConfigRuntime } = await loadStore();

		initFrontendConfigRuntime();

		expect(document.title).toBe("Cached Yggdrasil");
		expect(document.head.querySelector('link[rel="icon"]')).toHaveAttribute(
			"href",
			"/test-icon.svg",
		);
	});

	it("invalidate clears memory and local cache and lets the next load refetch", async () => {
		frontendConfigServiceMock.get
			.mockResolvedValueOnce(frontendConfig)
			.mockResolvedValueOnce({
				...frontendConfig,
				branding: { ...frontendConfig.branding, title: "Second Config" },
			});
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load({ force: true });
		expect(useFrontendConfigStore.getState().isLoaded).toBe(true);
		expect(
			localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig),
		).not.toBeNull();

		useFrontendConfigStore.getState().invalidate();
		expect(useFrontendConfigStore.getState()).toMatchObject({
			allowUserRegistration: true,
			branding: expect.objectContaining({ title: "AsterYggdrasil" }),
			config: null,
			isLoaded: false,
			yggdrasil: null,
		});
		expect(localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig)).toBeNull();

		await useFrontendConfigStore.getState().load();
		expect(frontendConfigServiceMock.get).toHaveBeenCalledTimes(2);
		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"Second Config",
		);
	});

	it("throttles non-forced revalidation and refreshes after the interval", async () => {
		vi.useFakeTimers();
		vi.setSystemTime(new Date("2026-06-15T00:00:00.000Z"));
		frontendConfigServiceMock.get
			.mockResolvedValueOnce(frontendConfig)
			.mockResolvedValueOnce({
				...frontendConfig,
				branding: { ...frontendConfig.branding, title: "Refreshed" },
			});
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load({ force: true });
		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"TestYggdrasil",
		);
		expect(document.title).toBe("TestYggdrasil");

		await useFrontendConfigStore.getState().load();
		vi.advanceTimersByTime(29_999);
		await useFrontendConfigStore.getState().load();
		expect(frontendConfigServiceMock.get).toHaveBeenCalledTimes(1);

		vi.advanceTimersByTime(2);
		await useFrontendConfigStore.getState().load();
		expect(frontendConfigServiceMock.get).toHaveBeenCalledTimes(2);
		expect(useFrontendConfigStore.getState().branding.title).toBe("Refreshed");
	});

	it("deduplicates concurrent initial loads into a single request", async () => {
		const gate = deferred<typeof frontendConfig>();
		frontendConfigServiceMock.get.mockReturnValue(gate.promise);
		const { useFrontendConfigStore } = await loadStore();

		const first = useFrontendConfigStore.getState().load();
		const second = useFrontendConfigStore.getState().load();
		expect(frontendConfigServiceMock.get).toHaveBeenCalledTimes(1);

		gate.resolve(frontendConfig);
		await Promise.all([first, second]);

		expect(useFrontendConfigStore.getState()).toMatchObject({
			isLoaded: true,
			textureLibrary: frontendConfig.texture_library,
			yggdrasil: frontendConfig.yggdrasil,
		});
		expect(useFrontendConfigStore.getState().captcha).toEqual(
			frontendConfig.captcha,
		);
	});

	it("keeps a valid cached config when revalidation fails", async () => {
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			cachedPayload("Cached Yggdrasil"),
		);
		frontendConfigServiceMock.get.mockRejectedValue(new Error("offline"));
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load({ force: true });

		expect(useFrontendConfigStore.getState()).toMatchObject({
			config: expect.objectContaining({ csrf_cookie_name: "ygg-csrf" }),
			isLoaded: true,
		});
		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"Cached Yggdrasil",
		);
		expect(localStorage.getItem(STORAGE_KEYS.cachedFrontendConfig)).toContain(
			"Cached Yggdrasil",
		);
		expect(warnSpy).toHaveBeenCalledTimes(1);
	});

	it("keeps state when a revalidation returns an invalid config", async () => {
		localStorage.setItem(
			STORAGE_KEYS.cachedFrontendConfig,
			cachedPayload("Cached Yggdrasil"),
		);
		frontendConfigServiceMock.get.mockResolvedValue({ version: 1 });
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load({ force: true });

		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"Cached Yggdrasil",
		);
		expect(useFrontendConfigStore.getState().isLoaded).toBe(true);
	});

	it("falls back to defaults when the first load fails without a cache", async () => {
		frontendConfigServiceMock.get.mockRejectedValue(new Error("offline"));
		const { useFrontendConfigStore } = await loadStore();

		await useFrontendConfigStore.getState().load({ force: true });

		expect(useFrontendConfigStore.getState()).toMatchObject({
			allowUserRegistration: true,
			captcha: {
				enabled: false,
				invitation_accept_required: false,
				login_required: false,
				register_activation_resend_required: false,
				register_required: false,
			},
			config: null,
			isLoaded: true,
			mailConfigured: true,
			mailLinksAvailable: true,
			passkeyLoginEnabled: true,
			textureLibrary: { enabled: true, review_required: true },
			yggdrasil: null,
		});
		expect(useFrontendConfigStore.getState().branding.title).toBe(
			"AsterYggdrasil",
		);
		expect(warnSpy).toHaveBeenCalledTimes(1);
	});

	it("aborts an in-flight config request when invalidated and falls back", async () => {
		let requestSignal: AbortSignal | undefined;
		frontendConfigServiceMock.get.mockImplementation((signal?: AbortSignal) => {
			requestSignal = signal;
			return new Promise(() => {});
		});
		const { useFrontendConfigStore } = await loadStore();

		const pending = useFrontendConfigStore.getState().load();
		await Promise.resolve();
		expect(requestSignal).toBeDefined();

		useFrontendConfigStore.getState().invalidate();
		await pending;

		expect(requestSignal?.aborted).toBe(true);
		expect(useFrontendConfigStore.getState()).toMatchObject({
			config: null,
			isLoaded: true,
			yggdrasil: null,
		});
	});
});
