import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import { useAuthStore } from "@/stores/authStore";
import {
	createAdminUser,
	createAuthUser,
	createUserBanPage,
	createUserGroup,
} from "@/test/fixtures";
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

const adminUserGroupServiceMock = vi.hoisted(() => ({
	list: vi.fn(),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminMinecraftProfileService: adminMinecraftProfileServiceMock,
		adminUserGroupService: adminUserGroupServiceMock,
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
		adminUserGroupServiceMock.list.mockResolvedValue([createUserGroup()]);
	});

	it("does not remount detail sections or replay the reveal animation after a save", async () => {
		useAuthStore.setState({ user: createAuthUser({ role: "admin" }) });
		adminUserServiceMock.update.mockResolvedValue(
			createAdminUser({
				...user,
				username: "esap_next",
				email: "esap_next@example.com",
			}),
		);
		const { container } = renderPage();

		const usernameInput = await screen.findByDisplayValue("esap");
		const aside = container.querySelector("aside");
		expect(aside).toHaveClass("animate-in");
		expect(adminUserServiceMock.listBans).toHaveBeenCalledTimes(1);

		fireEvent.change(usernameInput, { target: { value: "esap_next" } });
		fireEvent.click(screen.getAllByRole("button", { name: "保存更改" })[0]);

		expect(await screen.findByText("@esap_next")).toBeInTheDocument();
		expect(container.querySelector("aside")).toBe(aside);
		expect(adminUserServiceMock.listBans).toHaveBeenCalledTimes(1);
	});

	it("keeps the detail panel mounted while sessions are revoked and reloaded", async () => {
		useAuthStore.setState({ user: createAuthUser({ role: "admin" }) });
		let resolveReload!: (value: ReturnType<typeof createAdminUser>) => void;
		const reloadPromise = new Promise<ReturnType<typeof createAdminUser>>(
			(resolve) => {
				resolveReload = resolve;
			},
		);
		adminUserServiceMock.get
			.mockResolvedValueOnce(user)
			.mockReturnValueOnce(reloadPromise);
		const { container } = renderPage();

		await screen.findByDisplayValue("esap");
		const aside = container.querySelector("aside");
		expect(aside).toHaveClass("animate-in");
		expect(adminUserServiceMock.listBans).toHaveBeenCalledTimes(1);

		const revoke = screen.getByRole("button", { name: "注销会话" });
		fireEvent.click(revoke);

		expect(revoke).toBeDisabled();
		await waitFor(() => {
			expect(adminUserServiceMock.get).toHaveBeenCalledTimes(2);
		});
		expect(container.querySelector("aside")).toBe(aside);

		await act(async () => {
			resolveReload(
				createAdminUser({
					...user,
					session_version: user.session_version + 1,
				}),
			);
			await reloadPromise;
		});
		await waitFor(() => {
			expect(screen.getByRole("button", { name: "注销会话" })).toBeEnabled();
		});
		expect(container.querySelector("aside")).toBe(aside);
		expect(adminUserServiceMock.listBans).toHaveBeenCalledTimes(1);
	});

	it("uses the account display name in the page title", async () => {
		renderPage();

		expect(
			await screen.findByRole("heading", {
				level: 1,
				name: "AptS:1547",
			}),
		).toBeInTheDocument();
		expect(screen.getByText("@esap")).toBeInTheDocument();
		expect(screen.getByText("esap@example.com")).toBeInTheDocument();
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

	it("offers prove for an unproven address and sends the explicit action", async () => {
		useAuthStore.setState({ user: createAuthUser({ role: "admin" }) });
		adminUserServiceMock.get.mockResolvedValue(
			createAdminUser({
				id: 7,
				username: "alex",
				email: "alex@example.com",
				email_standing: "assumed",
				email_verified_at: null,
				role: "user",
				profile_count: 0,
			}),
		);
		renderPage();

		const prove = await screen.findByRole("button", { name: "确认邮箱" });
		expect(prove).toBeEnabled();
		expect(screen.getByRole("button", { name: "撤销邮箱确认" })).toBeDisabled();
		fireEvent.click(prove);

		expect(adminUserServiceMock.update).toHaveBeenCalledWith(7, {
			email_standing: "prove",
		});
	});

	it("offers the withdrawal for a proven address", async () => {
		useAuthStore.setState({ user: createAuthUser({ role: "admin" }) });
		adminUserServiceMock.get.mockResolvedValue(
			createAdminUser({
				id: 7,
				username: "alex",
				email: "alex@example.com",
				email_standing: "proven",
				email_verified_at: "2026-06-18T00:00:00.000Z",
				role: "user",
				profile_count: 0,
			}),
		);
		renderPage();

		const unprove = await screen.findByRole("button", {
			name: "撤销邮箱确认",
		});
		expect(unprove).toBeEnabled();
		expect(screen.getByRole("button", { name: "确认邮箱" })).toBeDisabled();
		fireEvent.click(unprove);

		// The withdrawal is destructive (every session ends): it commits only
		// after the destructive ConfirmDialog's own confirm button is pressed.
		const dialog = await screen.findByRole("dialog");
		fireEvent.click(
			within(dialog).getByRole("button", { name: "撤销邮箱确认" }),
		);

		expect(adminUserServiceMock.update).toHaveBeenCalledWith(7, {
			email_standing: "unprove",
		});
	});

	it("disables the withdrawal for the initial administrator", async () => {
		useAuthStore.setState({ user: createAuthUser({ role: "admin" }) });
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

		expect(
			await screen.findByRole("button", { name: "撤销邮箱确认" }),
		).toBeDisabled();
		expect(
			screen.getByText("初始管理员的邮箱确认不可撤销：它是找回实例的锚点"),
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
			await screen.findByRole("heading", {
				level: 1,
				name: "AptS:1547",
			}),
		).toBeInTheDocument();
		expect(screen.getByText("邮箱默认可信")).toBeInTheDocument();
		expect(screen.queryByText("邮箱确认时间")).not.toBeInTheDocument();
	});

	it("keeps the loaded panel and draft when a session-revoke reload fails", async () => {
		useAuthStore.setState({ user: createAuthUser({ role: "admin" }) });
		adminUserServiceMock.get
			.mockResolvedValueOnce(user)
			.mockRejectedValueOnce(new Error("reload failed"));
		const { container } = renderPage();
		await screen.findByDisplayValue("esap");
		const aside = container.querySelector("aside");
		fireEvent.change(screen.getByDisplayValue("esap"), {
			target: { value: "draft_name" },
		});

		fireEvent.click(screen.getByRole("button", { name: "注销会话" }));

		await waitFor(() => {
			expect(adminUserServiceMock.get).toHaveBeenCalledTimes(2);
		});
		await waitFor(() => {
			expect(screen.getByRole("button", { name: "注销会话" })).toBeEnabled();
		});
		expect(container.querySelector("aside")).toBe(aside);
		expect(screen.getByDisplayValue("draft_name")).toBeInTheDocument();
	});
});
