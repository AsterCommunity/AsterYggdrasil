import { beforeEach, describe, expect, it, vi } from "vitest";
import { permissionLocalizationBundle } from "@/test/permissions";
import type { PermissionLocalizationBundle } from "@/types/api";

const mockedLocalizations = vi.hoisted(() => vi.fn());

vi.mock("@/services/permissionService", () => ({
	permissionService: {
		localizations: mockedLocalizations,
	},
}));

async function loadModule() {
	vi.resetModules();
	return import("@/lib/permissionLocalizations");
}

function runtime(language = "zh-CN") {
	return {
		addResourceBundle: vi.fn(),
		language,
		removeResourceBundle: vi.fn(),
	};
}

function bundleWith(messages: unknown): PermissionLocalizationBundle {
	return {
		...permissionLocalizationBundle("zh-CN"),
		messages: messages as Record<string, string>,
	};
}

describe("installPermissionLocalizations", () => {
	it("replaces the namespace with a prototype-free copy of safe keys", async () => {
		const {
			installPermissionLocalizations,
			PERMISSION_LOCALIZATION_NAMESPACE,
		} = await loadModule();
		const i18n = runtime();
		const messages = JSON.parse(
			'{"__proto__": {"polluted": "yes"}, "constructor": "x", "prototype": "x", "frontend:admin.title": "x", "admin.users.bans.scope.texture_upload": "材质上传与衣柜管理"}',
		);
		// Every value is type-checked, including values under unsafe keys.
		expect(() =>
			installPermissionLocalizations(bundleWith(messages), "zh-CN", i18n),
		).toThrow("Invalid permission localization message");
		expect(i18n.addResourceBundle).not.toHaveBeenCalled();

		const safe = JSON.parse(
			'{"__proto__": "x", "constructor": "x", "prototype": "x", "frontend:admin.title": "x", "admin.users.bans.scope.texture_upload": "材质上传与衣柜管理"}',
		);
		installPermissionLocalizations(bundleWith(safe), "zh-CN", i18n);

		expect(i18n.removeResourceBundle).toHaveBeenCalledWith(
			"zh-CN",
			PERMISSION_LOCALIZATION_NAMESPACE,
		);
		expect(i18n.addResourceBundle).toHaveBeenCalledTimes(1);
		const [language, namespace, installed, deep, overwrite] =
			i18n.addResourceBundle.mock.calls[0];
		expect([language, namespace, deep, overwrite]).toEqual([
			"zh-CN",
			PERMISSION_LOCALIZATION_NAMESPACE,
			false,
			false,
		]);
		expect(Object.getPrototypeOf(installed)).toBeNull();
		expect(Object.keys(installed)).toEqual([
			"admin.users.bans.scope.texture_upload",
		]);
		expect(({} as Record<string, unknown>).polluted).toBeUndefined();
		expect(i18n.removeResourceBundle.mock.invocationCallOrder[0]).toBeLessThan(
			i18n.addResourceBundle.mock.invocationCallOrder[0],
		);
	});

	it("rejects malformed payloads without touching i18n", async () => {
		const { installPermissionLocalizations } = await loadModule();
		for (const messages of [null, undefined, "text", ["a"], { key: 1 }]) {
			const i18n = runtime();
			expect(() =>
				installPermissionLocalizations(bundleWith(messages), "zh-CN", i18n),
			).toThrow();
			expect(i18n.addResourceBundle).not.toHaveBeenCalled();
			expect(i18n.removeResourceBundle).not.toHaveBeenCalled();
		}
	});

	it("enforces the message and character budget", async () => {
		const {
			installPermissionLocalizations,
			MAX_PERMISSION_LOCALIZATION_CHARACTERS,
			MAX_PERMISSION_LOCALIZATION_MESSAGES,
		} = await loadModule();

		const atLimit = Object.fromEntries(
			Array.from({ length: MAX_PERMISSION_LOCALIZATION_MESSAGES }, (_, i) => [
				`k${i}`,
				"v",
			]),
		);
		const accepted = runtime();
		installPermissionLocalizations(bundleWith(atLimit), "zh-CN", accepted);
		expect(accepted.addResourceBundle).toHaveBeenCalledTimes(1);

		const tooMany = { ...atLimit, overflow: "v" };
		const rejectedCount = runtime();
		expect(() =>
			installPermissionLocalizations(
				bundleWith(tooMany),
				"zh-CN",
				rejectedCount,
			),
		).toThrow("exceeds budget");
		expect(rejectedCount.addResourceBundle).not.toHaveBeenCalled();

		const tooLong = {
			key: "x".repeat(MAX_PERMISSION_LOCALIZATION_CHARACTERS),
		};
		const rejectedSize = runtime();
		expect(() =>
			installPermissionLocalizations(
				bundleWith(tooLong),
				"zh-CN",
				rejectedSize,
			),
		).toThrow("exceeds budget");
		expect(rejectedSize.addResourceBundle).not.toHaveBeenCalled();

		// Same boundary data as the backend's
		// `enforces_bundle_size_in_utf16_units`: 64 × (3 + 4093) units fill
		// the cap; an astral character in the last text adds one unit too many.
		const backendBoundary = (lastText: string) =>
			Object.fromEntries(
				Array.from({ length: 64 }, (_, i) => [
					`k${String(i).padStart(2, "0")}`,
					i === 63 ? lastText : "x".repeat(4_093),
				]),
			);
		expect(64 * (3 + 4_093)).toBe(MAX_PERMISSION_LOCALIZATION_CHARACTERS);
		const atCap = runtime();
		installPermissionLocalizations(
			bundleWith(backendBoundary("x".repeat(4_093))),
			"zh-CN",
			atCap,
		);
		expect(atCap.addResourceBundle).toHaveBeenCalledTimes(1);
		expect(() =>
			installPermissionLocalizations(
				bundleWith(backendBoundary(`${"x".repeat(4_092)}😀`)),
				"zh-CN",
				runtime(),
			),
		).toThrow("exceeds budget");

		// Unsafe keys still count toward the budget, so they cannot be used
		// to smuggle an oversized payload past it.
		const unsafeHeavy = {
			"ns:key": "x".repeat(MAX_PERMISSION_LOCALIZATION_CHARACTERS),
		};
		expect(() =>
			installPermissionLocalizations(
				bundleWith(unsafeHeavy),
				"zh-CN",
				runtime(),
			),
		).toThrow("exceeds budget");
	});
});

describe("ensurePermissionLocalizations", () => {
	beforeEach(() => {
		mockedLocalizations.mockReset();
	});

	it("fetches once per language and installs under the active language", async () => {
		const { ensurePermissionLocalizations } = await loadModule();
		mockedLocalizations.mockImplementation(async (locale: string) =>
			permissionLocalizationBundle(locale),
		);
		const zh = runtime("zh-CN");

		await Promise.all([
			ensurePermissionLocalizations(zh),
			ensurePermissionLocalizations(zh),
		]);
		await ensurePermissionLocalizations(zh);
		expect(mockedLocalizations).toHaveBeenCalledTimes(1);
		expect(mockedLocalizations).toHaveBeenCalledWith("zh-CN");
		expect(zh.addResourceBundle).toHaveBeenCalledTimes(1);
		expect(zh.addResourceBundle.mock.calls[0][0]).toBe("zh-CN");

		const en = runtime("en-US");
		await ensurePermissionLocalizations(en);
		expect(mockedLocalizations).toHaveBeenCalledTimes(2);
		expect(mockedLocalizations).toHaveBeenLastCalledWith("en-US");
		expect(en.addResourceBundle.mock.calls[0][2]).toMatchObject({
			"admin.users.bans.scope.texture_upload": "Texture upload and wardrobe",
		});
	});

	it("skips fetching without an active language", async () => {
		const { ensurePermissionLocalizations } = await loadModule();
		await ensurePermissionLocalizations(runtime(""));
		expect(mockedLocalizations).not.toHaveBeenCalled();
	});

	it("does not cache failures and logs them", async () => {
		const { ensurePermissionLocalizations } = await loadModule();
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		mockedLocalizations.mockRejectedValueOnce(new Error("offline"));
		const i18n = runtime("zh-CN");

		await expect(ensurePermissionLocalizations(i18n)).resolves.toBeUndefined();
		expect(i18n.addResourceBundle).not.toHaveBeenCalled();
		expect(warn).toHaveBeenCalled();

		mockedLocalizations.mockResolvedValueOnce(
			permissionLocalizationBundle("zh-CN"),
		);
		await ensurePermissionLocalizations(i18n);
		expect(mockedLocalizations).toHaveBeenCalledTimes(2);
		expect(i18n.addResourceBundle).toHaveBeenCalledTimes(1);
		warn.mockRestore();
	});

	it("treats an over-budget bundle as a failed load", async () => {
		const {
			ensurePermissionLocalizations,
			MAX_PERMISSION_LOCALIZATION_MESSAGES,
		} = await loadModule();
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const oversized = Object.fromEntries(
			Array.from(
				{ length: MAX_PERMISSION_LOCALIZATION_MESSAGES + 1 },
				(_, i) => [`k${i}`, "v"],
			),
		);
		mockedLocalizations.mockResolvedValue(bundleWith(oversized));
		const i18n = runtime("zh-CN");

		await ensurePermissionLocalizations(i18n);
		expect(i18n.addResourceBundle).not.toHaveBeenCalled();
		expect(warn).toHaveBeenCalled();
		warn.mockRestore();
	});
});
