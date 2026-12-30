import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UserDetailPanel } from "@/components/admin/admin-users-page/UserDetailPanel";
import { i18next } from "@/i18n";
import { setAuthenticatedUser } from "@/test/authState";
import {
	createAdminUser,
	createAuthUser,
	createUserBanPage,
	createUserGroup,
} from "@/test/fixtures";
import type { AdminUserInfo } from "@/types/api";

const adminMinecraftProfileServiceMock = vi.hoisted(() => ({
	listByUserPage: vi.fn(),
	listTextures: vi.fn(),
}));

const adminUserServiceMock = vi.hoisted(() => ({
	listBans: vi.fn(),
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
		adminUserService: {
			...actual.adminUserService,
			...adminUserServiceMock,
		},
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
	email_standing: "assumed",
	email_verified_at: null,
	profile_count: 3,
	profile: {
		avatar: { source: "none", url_1024: null, url_512: null, version: 0 },
		display_name: "Alex",
	},
});

function renderPanel(overrides: Partial<AdminUserInfo> = {}) {
	const onBack = vi.fn();
	const onRevokeSessions = vi.fn().mockResolvedValue(undefined);
	const onUpdate = vi.fn().mockResolvedValue(undefined);

	const result = render(
		<MemoryRouter>
			<UserDetailPanel
				user={{ ...user, ...overrides }}
				onBack={onBack}
				onRevokeSessions={onRevokeSessions}
				onUpdate={onUpdate}
			/>
		</MemoryRouter>,
	);

	return {
		container: result.container,
		onBack,
		onRevokeSessions,
		onUpdate,
		rerenderWith: (nextOverrides: Partial<AdminUserInfo>) => {
			result.rerender(
				<MemoryRouter>
					<UserDetailPanel
						user={{ ...user, ...nextOverrides }}
						onBack={onBack}
						onRevokeSessions={onRevokeSessions}
						onUpdate={onUpdate}
					/>
				</MemoryRouter>,
			);
		},
	};
}

function LocationStateProbe() {
	const location = useLocation();
	return <div>{JSON.stringify(location.state)}</div>;
}

describe("UserDetailPanel", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
		await i18next.changeLanguage("zh-CN");
		adminMinecraftProfileServiceMock.listByUserPage.mockResolvedValue({
			items: [],
			limit: 5,
			next_cursor: null,
			total: 0,
		});
		adminMinecraftProfileServiceMock.listTextures.mockResolvedValue([]);
		adminUserServiceMock.listBans.mockResolvedValue(createUserBanPage([]));
		adminUserGroupServiceMock.list.mockResolvedValue([createUserGroup()]);
	});

	it("renders page detail sections without internal session version", () => {
		renderPanel();

		expect(
			screen.getByRole("heading", { level: 1, name: "Alex" }),
		).toBeInTheDocument();
		expect(screen.getByText("账户资料")).toBeInTheDocument();
		expect(screen.getByText("安全操作")).toBeInTheDocument();
		expect(screen.getByText("@alex")).toBeInTheDocument();
		expect(screen.getByText("alex@example.com")).toBeInTheDocument();
		expect(screen.getByText("玩家身份")).toBeInTheDocument();
		expect(screen.getByText("邮箱默认可信")).toBeInTheDocument();
		expect(screen.queryByText("会话版本")).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "保存更改" }),
		).not.toBeInTheDocument();
	});

	it("animates the sidebar and detail sections with the Drive stagger", () => {
		const { container } = renderPanel();

		const aside = container.querySelector("aside");
		expect(aside).toHaveClass("animate-in", "fade-in", "slide-in-from-top-1");
		const delayed = container.querySelectorAll(".delay-75, .delay-150");
		expect(delayed.length).toBeGreaterThanOrEqual(3);
	});

	it("renders localized role and status select values plus the configured avatar", async () => {
		renderPanel({
			id: 1,
			profile: {
				avatar: {
					source: "custom",
					url_1024: "/admin/avatars/users/7/1024",
					url_512: "/admin/avatars/users/7/512",
					version: 2,
				},
				display_name: "ESAP",
			},
			role: "admin",
			status: "active",
		});

		expect(screen.getByRole("img", { name: "ESAP" })).toHaveAttribute(
			"src",
			expect.stringContaining("/api/v1/admin/avatars/users/7/512"),
		);
		expect(screen.getByText("@alex")).toBeInTheDocument();
		expect(screen.getByText("alex@example.com")).toBeInTheDocument();
		expect(
			within(screen.getByRole("combobox", { name: "角色" })).getByText(
				"管理员",
			),
		).toBeInTheDocument();
		expect(
			within(screen.getByRole("combobox", { name: "状态" })).getByText("活跃"),
		).toBeInTheDocument();
		expect(screen.queryByText("admin")).not.toBeInTheDocument();
		expect(screen.queryByText("active")).not.toBeInTheDocument();
	});

	it("loads minecraft profiles with cursor pagination", async () => {
		adminMinecraftProfileServiceMock.listByUserPage
			.mockResolvedValueOnce({
				items: Array.from({ length: 5 }, (_, index) => ({
					id: `profile-${index + 1}`,
					name: `角色 ${index + 1}`,
				})),
				limit: 5,
				next_cursor: { id: 5 },
				total: 6,
			})
			.mockResolvedValueOnce({
				items: [{ id: "profile-6", name: "角色 6" }],
				limit: 5,
				next_cursor: null,
				total: 6,
			});

		renderPanel();

		expect(await screen.findByText("角色 1")).toBeInTheDocument();
		expect(
			adminMinecraftProfileServiceMock.listByUserPage,
		).toHaveBeenCalledWith(
			7,
			{ after_id: undefined, limit: 5 },
			expect.any(AbortSignal),
		);
		fireEvent.click(screen.getByRole("button", { name: "下一页" }));

		expect(await screen.findByText("角色 6")).toBeInTheDocument();
		expect(
			adminMinecraftProfileServiceMock.listByUserPage,
		).toHaveBeenLastCalledWith(
			7,
			{ after_id: 5, limit: 5 },
			expect.any(AbortSignal),
		);
		expect(screen.getByText("共 6 条 · 第 2 / 2 页")).toBeInTheDocument();
	});

	it("renders minecraft profile skin avatars from admin texture metadata", async () => {
		adminMinecraftProfileServiceMock.listByUserPage.mockResolvedValueOnce({
			items: [
				{ id: "profile-one", name: "角色 1" },
				{ id: "profile-two", name: "角色 2" },
			],
			limit: 5,
			next_cursor: null,
			total: 2,
		});
		adminMinecraftProfileServiceMock.listTextures.mockImplementation(
			(uuid: string) => {
				if (uuid === "profile-one") {
					return Promise.resolve([
						{
							source: "bound",
							texture_type: "skin",
							url: "/textures/profile-one-skin.png",
						},
					]);
				}
				return Promise.resolve([
					{
						source: "default",
						texture_type: "skin",
						url: "/textures/default-skin.png",
					},
				]);
			},
		);

		renderPanel();

		const firstAvatarImage = await screen.findByTestId(
			"admin-user-profile-avatar-image-profile-one",
		);
		expect(firstAvatarImage).toHaveAttribute(
			"src",
			"/textures/profile-one-skin.png",
		);
		expect(firstAvatarImage).toHaveAttribute("draggable", "false");
		expect(
			screen.getByTestId("admin-user-profile-avatar-profile-two"),
		).toBeInTheDocument();
		expect(
			screen.queryByTestId("admin-user-profile-avatar-image-profile-two"),
		).not.toBeInTheDocument();
		expect(adminMinecraftProfileServiceMock.listTextures).toHaveBeenCalledWith(
			"profile-one",
			expect.any(AbortSignal),
		);
		expect(adminMinecraftProfileServiceMock.listTextures).toHaveBeenCalledWith(
			"profile-two",
			expect.any(AbortSignal),
		);
	});

	it("keeps long minecraft profile names and ids inside responsive rows", async () => {
		const longUuid = "16eb7a7fa2124230959738ebe4e1b2d0".repeat(2);
		const longName = "VeryLongMinecraftProfileNameWithoutSpaces".repeat(2);
		adminMinecraftProfileServiceMock.listByUserPage.mockResolvedValueOnce({
			items: [{ id: longUuid, name: longName }],
			limit: 5,
			next_cursor: null,
			total: 1,
		});

		renderPanel();

		expect(await screen.findByText(longName)).toHaveClass("truncate");
		expect(screen.getByText(longUuid)).toHaveClass("break-all");
		expect(screen.getByText("打开档案").closest("a")).toHaveClass(
			"w-full",
			"sm:w-auto",
		);
	});

	it("opens minecraft profile details with the current user detail as return target", async () => {
		adminMinecraftProfileServiceMock.listByUserPage.mockResolvedValueOnce({
			items: [{ id: "profile-one", name: "角色 1" }],
			limit: 5,
			next_cursor: null,
			total: 1,
		});

		const onRevokeSessions = vi.fn().mockResolvedValue(undefined);
		const onUpdate = vi.fn().mockResolvedValue(undefined);
		render(
			<MemoryRouter initialEntries={["/app/admin/users/7"]}>
				<Routes>
					<Route
						path="/app/admin/users/:id"
						element={
							<UserDetailPanel
								user={user}
								onRevokeSessions={onRevokeSessions}
								onUpdate={onUpdate}
							/>
						}
					/>
					<Route
						path="/app/admin/minecraft-profiles/:uuid"
						element={<LocationStateProbe />}
					/>
				</Routes>
			</MemoryRouter>,
		);

		expect(await screen.findByText("角色 1")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("link", { name: "打开档案" }));

		expect(
			await screen.findByText('{"returnTo":"/app/admin/users/7"}'),
		).toBeInTheDocument();
	});

	it("falls back when the current minecraft profile page becomes empty", async () => {
		adminMinecraftProfileServiceMock.listByUserPage
			.mockResolvedValueOnce({
				items: Array.from({ length: 5 }, (_, index) => ({
					id: `profile-${index + 1}`,
					name: `角色 ${index + 1}`,
				})),
				limit: 5,
				next_cursor: { id: 5 },
				total: 6,
			})
			.mockResolvedValueOnce({
				items: [],
				limit: 5,
				next_cursor: null,
				total: 5,
			})
			.mockResolvedValueOnce({
				items: [{ id: "profile-5", name: "角色 5" }],
				limit: 5,
				next_cursor: null,
				total: 5,
			});

		renderPanel();

		expect(await screen.findByText("角色 1")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "下一页" }));

		expect(await screen.findByText("角色 5")).toBeInTheDocument();
		expect(
			adminMinecraftProfileServiceMock.listByUserPage,
		).toHaveBeenLastCalledWith(
			7,
			{ after_id: undefined, limit: 5 },
			expect.any(AbortSignal),
		);
		expect(
			await screen.findByText("共 5 条 · 第 1 / 1 页"),
		).toBeInTheDocument();
	});

	it("moves the account to another user group and saves only that change", async () => {
		adminUserGroupServiceMock.list.mockResolvedValue([
			createUserGroup(),
			createUserGroup({ id: 2, name: "VIP", is_default: false }),
		]);
		const { onUpdate } = renderPanel();

		fireEvent.click(screen.getByRole("combobox", { name: "用户组" }));
		const option = await screen.findByRole("option", { name: "VIP" });
		fireEvent.pointerDown(option);
		fireEvent.click(option);
		fireEvent.click(screen.getAllByRole("button", { name: "保存更改" })[0]);

		expect(onUpdate).toHaveBeenCalledWith(7, { user_group_id: 2 });
	});

	it("saves only changed profile fields", async () => {
		const { onUpdate } = renderPanel();

		fireEvent.change(screen.getByDisplayValue("alex"), {
			target: { value: "alex_next" },
		});

		const saveButton = screen.getAllByRole("button", { name: "保存更改" })[0];
		fireEvent.click(saveButton);

		expect(onUpdate).toHaveBeenCalledWith(7, { username: "alex_next" });
	});

	it("saves operator scope changes without rewriting unchanged profile fields", async () => {
		const { onUpdate } = renderPanel({
			role: "operator",
			operator_scopes: ["com.astercosm.yggdrasil.permission.admin.users"],
		});

		fireEvent.click(await screen.findByRole("switch", { name: "材质库" }));
		fireEvent.click(screen.getAllByRole("button", { name: "保存更改" })[0]);

		expect(onUpdate).toHaveBeenCalledWith(7, {
			operator_scopes: [
				"com.astercosm.yggdrasil.permission.admin.users",
				"com.astercosm.yggdrasil.permission.admin.texture_library",
			],
		});
	});

	it("saves the first account's profile fields without role or status payload", () => {
		const { onUpdate } = renderPanel({
			id: 1,
			role: "admin",
			status: "active",
		});

		fireEvent.change(screen.getByDisplayValue("alex@example.com"), {
			target: { value: "root@example.com" },
		});
		fireEvent.click(screen.getAllByRole("button", { name: "保存更改" })[0]);

		expect(onUpdate).toHaveBeenCalledWith(1, { email: "root@example.com" });
	});

	it("does not save profile changes when a required field is blank", () => {
		const { onUpdate } = renderPanel();

		fireEvent.change(screen.getByDisplayValue("alex"), {
			target: { value: " " },
		});

		const saveButton = screen.getAllByRole("button", { name: "保存更改" })[0];
		expect(saveButton).toBeDisabled();
		fireEvent.click(saveButton);

		expect(onUpdate).not.toHaveBeenCalled();
	});

	it("blocks password reset outside the allowed length", () => {
		const { onUpdate } = renderPanel();

		fireEvent.change(screen.getByLabelText("新密码"), {
			target: { value: "1234567" },
		});
		fireEvent.change(screen.getByLabelText("确认密码"), {
			target: { value: "1234567" },
		});
		fireEvent.click(screen.getByRole("button", { name: "重置密码" }));

		expect(
			screen.getByText(
				"密码需为 8-128 个可打印 ASCII 字符（字母、数字、空格和符号）",
			),
		).toBeInTheDocument();
		expect(onUpdate).not.toHaveBeenCalled();

		fireEvent.change(screen.getByLabelText("新密码"), {
			target: { value: "a".repeat(129) },
		});
		fireEvent.change(screen.getByLabelText("确认密码"), {
			target: { value: "a".repeat(129) },
		});
		fireEvent.click(screen.getByRole("button", { name: "重置密码" }));

		expect(
			screen.getByText(
				"密码需为 8-128 个可打印 ASCII 字符（字母、数字、空格和符号）",
			),
		).toBeInTheDocument();
		expect(onUpdate).not.toHaveBeenCalled();
	});

	it("blocks password reset when confirmation does not match", () => {
		const { onUpdate } = renderPanel();

		fireEvent.change(screen.getByLabelText("新密码"), {
			target: { value: "12345678" },
		});
		fireEvent.change(screen.getByLabelText("确认密码"), {
			target: { value: "abcdefgh" },
		});
		fireEvent.click(screen.getByRole("button", { name: "重置密码" }));

		expect(screen.getByText("两次输入的密码不一致")).toBeInTheDocument();
		expect(onUpdate).not.toHaveBeenCalled();
	});

	it("resets password with a password-only update payload", () => {
		const { onUpdate } = renderPanel();

		fireEvent.change(screen.getByLabelText("新密码"), {
			target: { value: "12345678" },
		});
		fireEvent.change(screen.getByLabelText("确认密码"), {
			target: { value: "12345678" },
		});
		fireEvent.click(screen.getByRole("button", { name: "重置密码" }));

		expect(onUpdate).toHaveBeenCalledWith(7, { password: "12345678" });
	});

	it("updates the force password change flag from the security action", () => {
		const { onUpdate } = renderPanel();

		fireEvent.click(
			screen.getByRole("switch", { name: "下次登录必须修改密码" }),
		);

		expect(onUpdate).toHaveBeenCalledWith(7, { must_change_password: true });
	});

	it("clears a required password change from the security action", () => {
		const { onUpdate } = renderPanel({ must_change_password: true });

		const toggle = screen.getByRole("switch", { name: "下次登录必须修改密码" });
		expect(toggle).toBeChecked();
		fireEvent.click(toggle);

		expect(onUpdate).toHaveBeenCalledWith(7, { must_change_password: false });
	});

	it("revokes sessions from the security action", () => {
		const { onRevokeSessions } = renderPanel();
		const securitySection = screen
			.getByText("安全操作")
			.closest("section") as HTMLElement;

		fireEvent.click(
			within(securitySection).getByRole("button", { name: "注销会话" }),
		);

		expect(onRevokeSessions).toHaveBeenCalledWith(7);
	});

	it("keeps session revocation available: the list carries no session count", () => {
		renderPanel();
		const securitySection = screen
			.getByText("安全操作")
			.closest("section") as HTMLElement;

		expect(
			within(securitySection).getByRole("button", { name: "注销会话" }),
		).toBeEnabled();
	});

	it("activates an account awaiting activation from the security action", () => {
		const { onUpdate } = renderPanel({ email_standing: "awaiting_activation" });

		fireEvent.click(screen.getByRole("button", { name: "激活账户" }));

		expect(onUpdate).toHaveBeenCalledWith(7, { activate: true });
	});

	it("offers no activation to an account that is not awaiting it", () => {
		renderPanel();

		expect(
			screen.queryByRole("button", { name: "激活账户" }),
		).not.toBeInTheDocument();
	});

	it("navigates back to the user list from the page action", () => {
		const { onBack } = renderPanel();

		fireEvent.click(screen.getByRole("button", { name: "返回用户列表" }));

		expect(onBack).toHaveBeenCalledTimes(1);
	});

	it("shows an operator an administrator's account read-only", () => {
		setAuthenticatedUser(createAuthUser({ id: 9, role: "operator" }));
		renderPanel({ role: "admin" });

		expect(screen.getByLabelText("新密码")).toBeDisabled();
		expect(
			document.getElementById("admin-user-detail-username"),
		).toBeDisabled();
	});

	it("lets an operator edit an ordinary user but not the role", () => {
		setAuthenticatedUser(createAuthUser({ id: 9, role: "operator" }));
		renderPanel({ role: "user" });

		expect(screen.getByLabelText("新密码")).toBeEnabled();
		expect(document.getElementById("admin-user-detail-username")).toBeEnabled();
		const roleTrigger = screen
			.getAllByRole("combobox")
			.find((element) => element.textContent?.includes("用户"));
		expect(roleTrigger).toBeDisabled();
	});

	it("syncs server updates into the draft without overwriting unsaved edits", async () => {
		const { onUpdate, rerenderWith } = renderPanel({ status: "disabled" });
		fireEvent.change(screen.getByDisplayValue("alex"), {
			target: { value: "alex_dirty" },
		});

		rerenderWith({
			email: "server@example.com",
			status: "active",
		});

		expect(
			await screen.findByDisplayValue("server@example.com"),
		).toBeInTheDocument();
		expect(screen.getByDisplayValue("alex_dirty")).toBeInTheDocument();
		expect(
			within(screen.getByRole("combobox", { name: "状态" })).getByText("活跃"),
		).toBeInTheDocument();

		fireEvent.click(screen.getAllByRole("button", { name: "保存更改" })[0]);
		expect(onUpdate).toHaveBeenCalledWith(7, { username: "alex_dirty" });
	});

	it("replaces the draft when the panel switches to another account", async () => {
		const { rerenderWith } = renderPanel();
		fireEvent.change(screen.getByDisplayValue("alex"), {
			target: { value: "dirty_name" },
		});

		rerenderWith({
			email: "sam@example.com",
			id: 8,
			username: "sam",
		});

		expect(await screen.findByDisplayValue("sam")).toBeInTheDocument();
		expect(screen.getByDisplayValue("sam@example.com")).toBeInTheDocument();
		expect(screen.queryByDisplayValue("dirty_name")).not.toBeInTheDocument();
	});
});
