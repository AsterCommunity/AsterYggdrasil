import { render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import { createAdminUser, createUserBanPage } from "@/test/fixtures";
import AdminUserDetailPage from "./AdminUserDetailPage";

const adminUserServiceMock = vi.hoisted(() => ({
	get: vi.fn(),
	listBans: vi.fn(),
	revokeSessions: vi.fn(),
	update: vi.fn(),
}));

const adminMinecraftProfileServiceMock = vi.hoisted(() => ({
	listByUserPage: vi.fn(),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminMinecraftProfileService: adminMinecraftProfileServiceMock,
		adminUserService: adminUserServiceMock,
	};
});

vi.mock("@/services/permissionService", () => ({
	permissionService: {
		list: vi.fn().mockImplementation(async () => {
			const { REGISTRY_PERMISSIONS } = await import("@/test/permissions");
			return { permissions: REGISTRY_PERMISSIONS };
		}),
		localizations: vi.fn().mockImplementation(async (locale: string) => {
			const { permissionLocalizationBundle } = await import(
				"@/test/permissions"
			);
			return permissionLocalizationBundle(locale);
		}),
	},
}));

const user = createAdminUser({
	id: 1,
	username: "esap",
	email: "esap@example.com",
	email_verified_at: null,
	role: "admin",
	profile_count: 1,
	profile: {
		avatar: { source: "none", url_1024: null, url_512: null, version: 0 },
		display_name: "AptS:1547",
	},
});

function renderPage() {
	return render(
		<MemoryRouter initialEntries={["/app/admin/users/1"]}>
			<Routes>
				<Route path="/app/admin/users/:id" element={<AdminUserDetailPage />} />
				<Route path="/app/admin/users" element={<div>users page</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

describe("AdminUserDetailPage", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("zh-CN");
		adminUserServiceMock.get.mockResolvedValue(user);
		adminUserServiceMock.listBans.mockResolvedValue(createUserBanPage([]));
		adminUserServiceMock.revokeSessions.mockResolvedValue({
			message: "Every session of the user ended",
		});
		adminUserServiceMock.update.mockResolvedValue(user);
		adminMinecraftProfileServiceMock.listByUserPage.mockResolvedValue({
			items: [],
			limit: 5,
			total: 0,
		});
	});

	it("uses the account username in the page title", async () => {
		renderPage();

		expect(
			await screen.findByRole("heading", { name: "用户 esap" }),
		).toBeInTheDocument();
		expect(screen.getByText("AptS:1547")).toBeInTheDocument();
		expect(screen.getByText("@esap · esap@example.com")).toBeInTheDocument();
	});

	it("shows when the address was proven beside the standing badge", async () => {
		adminUserServiceMock.get.mockResolvedValue(
			createAdminUser({
				id: 1,
				username: "esap",
				email: "esap@example.com",
				email_standing: "proven",
				email_verified_at: "2026-06-18T00:00:00.000Z",
				role: "admin",
				profile_count: 1,
				profile: {
					avatar: { source: "none", url_1024: null, url_512: null, version: 0 },
					display_name: "AptS:1547",
				},
			}),
		);
		renderPage();

		expect(await screen.findByText("邮箱确认时间")).toBeInTheDocument();
		expect(screen.getByText("邮箱已确认")).toBeInTheDocument();
		// DateTimeText renders the localized text and keeps the ISO value as
		// the title; assert within the metric so the created time cannot satisfy it.
		const metric = screen.getByText("邮箱确认时间").closest("div");
		expect(metric).not.toBeNull();
		expect(
			within(metric as HTMLElement).getByTitle("2026-06-18T00:00:00.000Z"),
		).toBeInTheDocument();
	});

	it("omits the verification time for an unproven address", async () => {
		adminUserServiceMock.get.mockResolvedValue(
			createAdminUser({
				id: 1,
				username: "esap",
				email: "esap@example.com",
				email_standing: "assumed",
				email_verified_at: null,
				role: "admin",
				profile_count: 1,
				profile: {
					avatar: { source: "none", url_1024: null, url_512: null, version: 0 },
					display_name: "AptS:1547",
				},
			}),
		);
		renderPage();

		expect(
			await screen.findByRole("heading", { name: "用户 esap" }),
		).toBeInTheDocument();
		expect(screen.getByText("邮箱默认可信")).toBeInTheDocument();
		expect(screen.queryByText("邮箱确认时间")).not.toBeInTheDocument();
	});
});
