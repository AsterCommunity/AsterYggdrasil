import { beforeAll, describe, expect, it } from "vitest";
import { ensureAllLocaleFiles, i18next } from "@/i18n";
import { ApiErrorCode } from "@/types/apiErrorCode";

const LOCALES = ["en-US", "zh-CN"] as const;

/**
 * Frontend keys that are produced by the transport layer rather than the
 * backend `AsterErrorCode` enum.
 */
const TRANSPORT_ERROR_KEYS = new Set([
	"network_error",
	"request_timeout",
	"unexpected_error",
]);

const BACKEND_ERROR_KEYS = Object.values(ApiErrorCode)
	.filter((code) => code !== ApiErrorCode.Success)
	.map((code) => code.replaceAll(".", "_"));

function errorKey(code: string) {
	return `errors.${code.replaceAll(".", "_")}`;
}

describe("backend error message i18n", () => {
	beforeAll(async () => {
		await ensureAllLocaleFiles("en-US");
		await ensureAllLocaleFiles("zh-CN");
	});

	it.each(LOCALES)(
		"translates every backend AsterErrorCode in %s",
		(language) => {
			const missing = BACKEND_ERROR_KEYS.filter((key) => {
				const value = i18next.t(`errors.${key}`, { lng: language });
				return value === `errors.${key}` || value.trim() === "";
			});

			expect(missing).toEqual([]);
		},
	);

	it.each(LOCALES)(
		"keeps the transport and fallback error keys translated in %s",
		(language) => {
			for (const key of TRANSPORT_ERROR_KEYS) {
				const value = i18next.t(`errors.${key}`, { lng: language });
				expect(value, key).not.toBe(`errors.${key}`);
				expect(value.trim(), key).not.toBe("");
			}
		},
	);

	it("maps dot-separated codes to the underscored errors key", () => {
		expect(errorKey(ApiErrorCode.AuthUsernameExists)).toBe(
			"errors.auth_username_exists",
		);
		expect(errorKey(ApiErrorCode.WardrobeTextureNameTaken)).toBe(
			"errors.wardrobe_texture_name_taken",
		);
		expect(errorKey(ApiErrorCode.ConfigPublicSiteUrlRequired)).toBe(
			"errors.config_public_site_url_required",
		);
	});

	it.each(LOCALES)(
		"has no error locale keys outside the backend codes and fallback keys in %s",
		(language) => {
			const bundle = i18next.getResourceBundle(language, "frontend") as
				| { errors?: Record<string, unknown> }
				| undefined;
			const known = new Set([...BACKEND_ERROR_KEYS, ...TRANSPORT_ERROR_KEYS]);
			const orphans = Object.keys(bundle?.errors ?? {}).filter(
				(key) => !known.has(key),
			);

			expect(orphans).toEqual([]);
		},
	);
});
