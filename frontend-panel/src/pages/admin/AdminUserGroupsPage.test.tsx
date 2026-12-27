import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18next } from "@/i18n";
import { createUserGroup } from "@/test/fixtures";
import AdminUserGroupsPage from "./AdminUserGroupsPage";

const adminUserGroupServiceMock = vi.hoisted(() => ({
	create: vi.fn(),
	delete: vi.fn(),
	list: vi.fn(),
	update: vi.fn(),
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminUserGroupService: adminUserGroupServiceMock,
	};
});

function renderPage() {
	return render(
		<MemoryRouter>
			<AdminUserGroupsPage />
		</MemoryRouter>,
	);
}

describe("AdminUserGroupsPage", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("zh-CN");
		adminUserGroupServiceMock.list.mockResolvedValue([
			createUserGroup(),
			createUserGroup({
				id: 2,
				name: "VIP",
				max_profiles: 2,
				max_textures: 3,
				is_default: false,
				member_count: 4,
			}),
			createUserGroup({
				id: 3,
				name: "Empty",
				is_default: false,
				member_count: 0,
			}),
		]);
		adminUserGroupServiceMock.create.mockResolvedValue(
			createUserGroup({ id: 3, name: "Staff", is_default: false }),
		);
		adminUserGroupServiceMock.delete.mockResolvedValue(
			createUserGroup({ id: 2, name: "VIP", is_default: false }),
		);
	});

	it("lists groups with limits, members and a non-deletable default group", async () => {
		renderPage();

		expect(await screen.findByText("VIP")).toBeInTheDocument();
		expect(screen.getByText("默认组")).toBeInTheDocument();
		expect(screen.getAllByText("不限制").length).toBeGreaterThanOrEqual(2);
		expect(screen.getByText("4 人")).toBeInTheDocument();

		const defaultRow = screen.getByText("默认组").closest("tr");
		expect(defaultRow).not.toBeNull();
		expect(
			within(defaultRow as HTMLElement).queryByRole("button", {
				name: "删除",
			}),
		).not.toBeInTheDocument();
	});

	it("creates a group with numeric quotas", async () => {
		renderPage();
		fireEvent.click(
			(await screen.findByRole("button", { name: "新建用户组" })).closest(
				"button",
			) as HTMLElement,
		);
		const dialog = await screen.findByRole("dialog");
		fireEvent.change(within(dialog).getByLabelText("用户组名称"), {
			target: { value: "Staff" },
		});
		fireEvent.change(within(dialog).getByLabelText("角色档案上限"), {
			target: { value: "2" },
		});
		fireEvent.change(within(dialog).getByLabelText("材质上传上限"), {
			target: { value: "5" },
		});
		fireEvent.click(within(dialog).getByRole("button", { name: "创建" }));

		expect(adminUserGroupServiceMock.create).toHaveBeenCalledWith({
			name: "Staff",
			max_profiles: 2,
			max_textures: 5,
		});
	});

	it("refuses to delete a group with members and deletes an empty one after confirmation", async () => {
		renderPage();
		const vipRow = (await screen.findByText("VIP")).closest("tr");
		expect(vipRow).not.toBeNull();
		expect(
			within(vipRow as HTMLElement).getByRole("button", { name: "删除" }),
		).toBeDisabled();

		const emptyRow = screen.getByText("Empty").closest("tr");
		expect(emptyRow).not.toBeNull();
		fireEvent.click(
			within(emptyRow as HTMLElement).getByRole("button", { name: "删除" }),
		);
		const dialog = await screen.findByRole("dialog");
		expect(
			within(dialog).getByText("只有没有成员的用户组才能删除。"),
		).toBeInTheDocument();
		fireEvent.click(within(dialog).getByRole("button", { name: "删除" }));

		expect(adminUserGroupServiceMock.delete).toHaveBeenCalledWith(3);
	});
});
