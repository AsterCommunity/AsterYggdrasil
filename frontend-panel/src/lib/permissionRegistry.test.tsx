import { act, render, screen } from "@testing-library/react";
import { useTranslation } from "react-i18next";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { i18next } from "@/i18n";
import {
	installPermissionLocalizations,
	PERMISSION_LOCALIZATION_NAMESPACE,
} from "@/lib/permissionLocalizations";
import * as staticRegistry from "@/lib/permissionRegistry";
import {
	permissionLabel,
	type RegistryPermissions,
} from "@/lib/permissionRegistry";
import {
	PERMISSION_TRANSLATIONS,
	permissionLocalizationBundle,
	REGISTRY_PERMISSIONS,
} from "@/test/permissions";
import type { AdminPermissionInfo } from "@/types/api";

const mockedList = vi.hoisted(() => vi.fn());
const mockedLocalizations = vi.hoisted(() => vi.fn());

vi.mock("@/services/permissionService", () => ({
	permissionService: {
		list: mockedList,
		localizations: mockedLocalizations,
	},
}));

const TEXTURE_UPLOAD = "admin.users.bans.scope.texture_upload";

/** Server bundles whose texts differ from the static frontend copy. */
function backendBundle(locale: string) {
	const base = permissionLocalizationBundle(locale);
	const prefix = base.resolved_locale === "zh" ? "后端·" : "Backend ";
	return permissionLocalizationBundle(
		locale,
		Object.fromEntries(
			Object.entries(base.messages).map(([key, text]) => [
				key,
				`${prefix}${text}`,
			]),
		),
	);
}

function removeServerBundles() {
	for (const language of ["en-US", "zh-CN"]) {
		i18next.removeResourceBundle(language, PERMISSION_LOCALIZATION_NAMESPACE);
	}
}

function Probe({ registry }: { registry: RegistryPermissions }) {
	return (
		<div>
			<span data-testid="status">{registry.status}</span>
			{registry.status === "ready" ? (
				<span data-testid="count">{registry.permissions.length}</span>
			) : null}
		</div>
	);
}

/** A registry module instance; fresh ones isolate the module-level caches. */
type RegistryModule = Pick<
	typeof staticRegistry,
	"permissionLabel" | "useRegistryPermissions"
>;

function RegistryProbe({ module }: { module: RegistryModule }) {
	return <Probe registry={module.useRegistryPermissions("capability")} />;
}

function LabelList({ module }: { module: RegistryModule }) {
	const { t } = useTranslation();
	const registry = module.useRegistryPermissions("capability");
	if (registry.status !== "ready") return null;
	return (
		<ul>
			{registry.permissions.map((permission) => (
				<li key={permission.id}>{module.permissionLabel(permission, t)}</li>
			))}
		</ul>
	);
}

async function loadRegistry() {
	vi.resetModules();
	return import("@/lib/permissionRegistry");
}

beforeEach(async () => {
	mockedList.mockReset();
	mockedLocalizations.mockReset();
	mockedList.mockResolvedValue({ permissions: REGISTRY_PERMISSIONS });
	mockedLocalizations.mockImplementation(async (locale: string) =>
		permissionLocalizationBundle(locale),
	);
	removeServerBundles();
	await i18next.changeLanguage("en-US");
});

afterEach(() => {
	removeServerBundles();
});

describe("useRegistryPermissions", () => {
	it("serves remounts from the process cache without refetching", async () => {
		const module = await loadRegistry();

		const { unmount } = render(<RegistryProbe module={module} />);
		expect(await screen.findByText("ready")).toBeInTheDocument();
		expect(mockedList).toHaveBeenCalledTimes(1);
		expect(screen.getByText("5")).toBeInTheDocument();
		unmount();

		render(<RegistryProbe module={module} />);
		expect(screen.getByText("ready")).toBeInTheDocument();
		expect(screen.getByText("5")).toBeInTheDocument();
		expect(mockedList).toHaveBeenCalledTimes(1);
	});

	it("renders every label from the backend bundle in both locales", async () => {
		mockedLocalizations.mockImplementation(async (locale: string) =>
			backendBundle(locale),
		);
		render(<LabelList module={await loadRegistry()} />);
		const capabilities = REGISTRY_PERMISSIONS.filter(
			(item) => item.kind === "capability",
		);
		for (const item of capabilities) {
			expect(
				await screen.findByText(
					`Backend ${PERMISSION_TRANSLATIONS.en[item.label_i18n_key]}`,
				),
			).toBeInTheDocument();
		}
		expect(mockedLocalizations).toHaveBeenCalledWith("en-US");

		await act(async () => {
			await i18next.changeLanguage("zh-CN");
		});
		for (const item of capabilities) {
			expect(
				await screen.findByText(
					`后端·${PERMISSION_TRANSLATIONS.zh[item.label_i18n_key as keyof typeof PERMISSION_TRANSLATIONS.zh]}`,
				),
			).toBeInTheDocument();
		}
		expect(mockedLocalizations).toHaveBeenCalledWith("zh-CN");

		// Switching back reuses the installed bundle instead of refetching.
		await act(async () => {
			await i18next.changeLanguage("en-US");
		});
		expect(
			await screen.findByText("Backend Texture upload and wardrobe"),
		).toBeInTheDocument();
		expect(mockedLocalizations).toHaveBeenCalledTimes(2);
	});

	it("keeps static labels when the bundle fails and recovers on a later mount", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		mockedLocalizations.mockRejectedValueOnce(new Error("offline"));
		mockedLocalizations.mockImplementation(async (locale: string) =>
			backendBundle(locale),
		);
		await i18next.changeLanguage("zh-CN");

		const { unmount } = render(<LabelList module={staticRegistry} />);
		expect(
			await screen.findByText("材质上传与材质衣柜管理"),
		).toBeInTheDocument();
		await vi.waitFor(() => expect(warn).toHaveBeenCalled());
		unmount();

		render(<LabelList module={staticRegistry} />);
		expect(
			await screen.findByText("后端·材质上传与衣柜管理"),
		).toBeInTheDocument();
		expect(mockedLocalizations).toHaveBeenCalledTimes(2);
		warn.mockRestore();
	});
});

describe("permissionLabel", () => {
	const t = i18next.t.bind(i18next) as unknown as Parameters<
		typeof permissionLabel
	>[1];
	const textureUpload = REGISTRY_PERMISSIONS.find(
		(item) => item.label_i18n_key === TEXTURE_UPLOAD,
	) as AdminPermissionInfo;
	const pluginPermission: AdminPermissionInfo = {
		group: "plugin",
		id: "com.example.plugin.capability.rendering.export",
		kind: "capability",
		label: "Export renders",
		label_i18n_key: "com.example.plugin.rendering.export",
	};

	it("prefers the backend bundle over the static key", async () => {
		await i18next.changeLanguage("zh-CN");
		installPermissionLocalizations(backendBundle("zh-CN"), "zh-CN", i18next);
		expect(permissionLabel(textureUpload, t)).toBe("后端·材质上传与衣柜管理");
	});

	it("falls back to the static key, never to another language's bundle", async () => {
		installPermissionLocalizations(backendBundle("en-US"), "en-US", i18next);
		await i18next.changeLanguage("zh-CN");
		expect(permissionLabel(textureUpload, t)).toBe("材质上传与材质衣柜管理");
	});

	it("falls back to the descriptor label when no translation exists", async () => {
		await i18next.changeLanguage("zh-CN");
		expect(permissionLabel(pluginPermission, t)).toBe("Export renders");
	});

	it("translates keys that only the backend ships", async () => {
		await i18next.changeLanguage("zh-CN");
		installPermissionLocalizations(
			permissionLocalizationBundle("zh-CN", {
				[pluginPermission.label_i18n_key]: "导出渲染图",
			}),
			"zh-CN",
			i18next,
		);
		expect(permissionLabel(pluginPermission, t)).toBe("导出渲染图");
	});
});
