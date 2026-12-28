import { beforeEach, describe, expect, it, vi } from "vitest";

const IDLE_FALLBACK_MS = 1_200;

/**
 * The runtime i18n instance is a module-level singleton built through
 * top-level await, so each test re-imports "@/i18n" behind vi.resetModules()
 * to get a freshly booted instance with only the startup file set loaded.
 */
describe("i18n lazy locale loading", () => {
	beforeEach(() => {
		vi.resetModules();
		localStorage.clear();
	});

	it("boots with only the initial locale file set", async () => {
		const { i18next } = await import("@/i18n");

		expect(i18next.t("common.cancel", { lng: "en-US" })).toBe("Cancel");
		expect(i18next.t("admin.workspaceTitle", { lng: "en-US" })).toBe(
			"admin.workspaceTitle",
		);
		expect(i18next.t("settings_title", { lng: "en-US" })).toBe(
			"settings_title",
		);
	});

	it("ensureLocaleFiles merges deferred files and is race-safe", async () => {
		const { ensureLocaleFiles, i18next } = await import("@/i18n");

		await Promise.all([
			ensureLocaleFiles("en-US", ["account"]),
			ensureLocaleFiles("en-US", ["account"]),
		]);

		expect(i18next.t("account.profilesValue", { count: 3, lng: "en-US" })).toBe(
			"3 identities",
		);
		expect(i18next.t("account.profilesValue", { count: 1, lng: "en-US" })).toBe(
			"1 identity",
		);
	});

	it("ensureAllLocaleFiles loads every file plus the fallback language", async () => {
		const { ensureAllLocaleFiles, i18next } = await import("@/i18n");

		await ensureAllLocaleFiles("zh-CN");

		expect(i18next.t("admin.workspaceTitle", { lng: "zh-CN" })).not.toBe(
			"admin.workspaceTitle",
		);
		expect(i18next.t("settings_title", { lng: "zh-CN" })).not.toBe(
			"settings_title",
		);
		expect(i18next.t("common.cancel", { lng: "en-US" })).toBe("Cancel");
	});

	it("changeLanguage warms the target language before switching", async () => {
		const { i18next } = await import("@/i18n");

		await i18next.changeLanguage("zh-CN");

		expect(i18next.language).toBe("zh-CN");
		expect(i18next.t("admin.workspaceTitle")).not.toBe("admin.workspaceTitle");
		expect(document.documentElement.lang).toBe("zh-CN");
	});

	it("changeLanguage without an argument keeps the current language", async () => {
		const { i18next } = await import("@/i18n");

		await i18next.changeLanguage();

		expect(i18next.language).toBe("en-US");
	});

	it("detectLanguage normalizes unsupported browser languages to the fallback", async () => {
		const { detectLanguage } = await import("@/i18n");

		const originalLanguages = navigator.languages;
		Object.defineProperty(navigator, "languages", {
			configurable: true,
			value: ["fr-FR", "fr"],
		});

		expect(detectLanguage()).toBe("en-US");

		Object.defineProperty(navigator, "languages", {
			configurable: true,
			value: originalLanguages,
		});
	});

	it("loadLocaleFile throws for a file outside the loader map", async () => {
		const { loadLocaleFile } = await import("@/i18n/resources");

		await expect(loadLocaleFile("en-US", "does-not-exist")).rejects.toThrow(
			/Missing i18n locale module/,
		);
	});

	it("loads the split errors locale files under the errors key", async () => {
		const { loadLocaleFile } = await import("@/i18n/resources");

		const en = await loadLocaleFile("en-US", "errors");
		expect(en.file).toBe("en-US/errors.json");
		expect(en.content).toMatchObject({
			errors: {
				auth_username_exists: "This username is already taken.",
				texture_report_not_found: "Report was not found.",
				unexpected_error: "Something went wrong. Please try again later.",
			},
		});

		const zh = await loadLocaleFile("zh-CN", "errors");
		expect(zh.content).toMatchObject({
			errors: {
				auth_username_exists: "该用户名已被使用",
				texture_report_not_found: "举报记录不存在",
				unexpected_error: "暂时无法完成操作，请稍后再试",
			},
		});
	});

	it("ensureLocaleFilesForArea loads only that area's deferred files", async () => {
		const { ensureLocaleFiles, ensureLocaleFilesForArea, i18next } =
			await import("@/i18n");

		// The i18next store is a process-wide singleton shared with earlier
		// tests, so build the assertion from a known-clean state instead of
		// assuming what previous files loaded. Both languages must go: zh-CN
		// lookups fall back to en-US while any en bundle survives.
		i18next.removeResourceBundle("zh-CN", "frontend");
		i18next.removeResourceBundle("en-US", "frontend");
		await ensureLocaleFiles("zh-CN", [
			"shell",
			"public",
			"errors",
			"pwa",
			"time",
		]);
		expect(i18next.t("account.title", { lng: "zh-CN" })).toBe("account.title");

		await ensureLocaleFilesForArea("account", "zh-CN");
		expect(i18next.t("account.title", { lng: "zh-CN" })).not.toBe(
			"account.title",
		);
		// The admin group belongs to the admin area, not the account one.
		expect(i18next.t("admin.workspaceTitle", { lng: "zh-CN" })).toBe(
			"admin.workspaceTitle",
		);
	});

	it("scheduleLocaleWarmup schedules the warmup through requestIdleCallback", async () => {
		const { scheduleLocaleWarmup } = await import("@/i18n");

		const originalIdle = window.requestIdleCallback;
		let scheduled: (() => void) | undefined;
		window.requestIdleCallback = ((callback: () => void) => {
			scheduled = callback;
			return 1;
		}) as typeof window.requestIdleCallback;

		try {
			scheduleLocaleWarmup();
			expect(scheduled).toBeTypeOf("function");
			// Warm execution itself is covered by ensureAllLocaleFiles tests.
			scheduled?.();
		} finally {
			window.requestIdleCallback = originalIdle;
		}
	});

	it("scheduleLocaleWarmup falls back to setTimeout without idle support", async () => {
		vi.useFakeTimers();
		try {
			const setTimeoutSpy = vi.spyOn(globalThis, "setTimeout");
			const { scheduleLocaleWarmup } = await import("@/i18n");

			const originalIdle = window.requestIdleCallback;
			delete (window as { requestIdleCallback?: unknown }).requestIdleCallback;

			try {
				scheduleLocaleWarmup();
				vi.advanceTimersByTime(1_300);
				expect(setTimeoutSpy).toHaveBeenCalledWith(
					expect.any(Function),
					IDLE_FALLBACK_MS,
				);
			} finally {
				window.requestIdleCallback = originalIdle;
				setTimeoutSpy.mockRestore();
			}
		} finally {
			vi.useRealTimers();
		}
	});
});
