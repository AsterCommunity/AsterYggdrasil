import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
	AdminPermissionInfo,
	PermissionLocalizationBundle,
} from "@/types/api";

const apiMock = vi.hoisted(() => ({
	get: vi.fn(),
}));

vi.mock("./http", async () => {
	const actual = await vi.importActual<typeof import("./http")>("./http");
	return {
		...actual,
		api: {
			get: apiMock.get,
		},
	};
});

async function loadService() {
	return await import("./permissionService");
}

beforeEach(() => {
	apiMock.get.mockReset();
	vi.resetModules();
});

const permission: AdminPermissionInfo = {
	group: "admin",
	id: "com.astercosm.yggdrasil.permission.admin.users",
	kind: "admin_area",
	label: "Users",
	label_i18n_key: "admin.permissions.users",
};
const bundle: PermissionLocalizationBundle = {
	messages: { "admin.permissions.users": "用户管理" },
	requested_locale: "zh-CN",
	resolved_locale: "zh-CN",
	revision: "rev-1",
};

describe("permissionService", () => {
	it("lists the server permission registry from /me/permissions", async () => {
		apiMock.get.mockResolvedValue({ permissions: [permission] });
		const { permissionService } = await loadService();

		await expect(permissionService.list()).resolves.toEqual({
			permissions: [permission],
		});
		expect(apiMock.get).toHaveBeenCalledTimes(1);
		expect(apiMock.get).toHaveBeenCalledWith("/me/permissions");
	});

	it("reads the backend-owned permission localizations for a locale", async () => {
		apiMock.get.mockResolvedValue(bundle);
		const { permissionService } = await loadService();

		await expect(permissionService.localizations("zh-CN")).resolves.toEqual(
			bundle,
		);
		expect(apiMock.get).toHaveBeenCalledTimes(1);
		expect(apiMock.get).toHaveBeenCalledWith(
			"/me/permissions/localizations?locale=zh-CN",
		);
	});

	it("encodes reserved characters in the locale query parameter", async () => {
		apiMock.get.mockResolvedValue(bundle);
		const { permissionService } = await loadService();

		await permissionService.localizations("zh CN&inject=1");

		expect(apiMock.get).toHaveBeenCalledWith(
			"/me/permissions/localizations?locale=zh+CN%26inject%3D1",
		);
	});

	it("drops an empty locale instead of sending an empty query value", async () => {
		apiMock.get.mockResolvedValue(bundle);
		const { permissionService } = await loadService();

		await permissionService.localizations("");

		expect(apiMock.get).toHaveBeenCalledWith("/me/permissions/localizations");
	});

	it("propagates API failures unchanged", async () => {
		const failure = new Error("permission registry unavailable");
		apiMock.get.mockRejectedValue(failure);
		const { permissionService } = await loadService();

		await expect(permissionService.list()).rejects.toBe(failure);
		await expect(permissionService.localizations("en-US")).rejects.toBe(
			failure,
		);
		expect(apiMock.get).toHaveBeenCalledTimes(2);
	});

	it("propagates request cancellation as an AbortError", async () => {
		const abort = new DOMException("Aborted", "AbortError");
		apiMock.get.mockRejectedValue(abort);
		const { permissionService } = await loadService();

		await expect(permissionService.localizations("en-US")).rejects.toBe(abort);
		await expect(permissionService.list()).rejects.toMatchObject({
			name: "AbortError",
		});
	});
});
