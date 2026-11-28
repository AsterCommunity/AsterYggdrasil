import { beforeEach, describe, expect, it, vi } from "vitest";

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
			"3 profiles",
		);
		expect(i18next.t("account.profilesValue", { count: 1, lng: "en-US" })).toBe(
			"1 profile",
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
});
