import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import {
	UsersTableHeader,
	UsersTableRow,
} from "@/components/admin/admin-users-page/UsersTable";
import { setAuthenticatedUser } from "@/test/authState";
import { createAdminUser, createAuthUser } from "@/test/fixtures";
import type { AdminUserInfo } from "@/types/api";

function user(overrides: Partial<AdminUserInfo> = {}): AdminUserInfo {
	return createAdminUser({
		id: 2,
		profile_count: 1,
		profile: {
			display_name: "Display Cat",
			avatar: {
				source: "upload",
				url_512: "https://example.test/avatar-512.webp",
				url_1024: "https://example.test/avatar-1024.webp",
				version: 3,
			},
		},
		...overrides,
	});
}

function renderRow(target: AdminUserInfo = user()) {
	const onDelete = vi.fn();
	const onEdit = vi.fn();
	const onRevokeSessions = vi.fn();
	const view = render(
		<table>
			<tbody>
				<UsersTableRow
					user={target}
					deletingId={null}
					revokingId={null}
					onDelete={onDelete}
					onEdit={onEdit}
					onRevokeSessions={onRevokeSessions}
				/>
			</tbody>
		</table>,
	);
	return { ...view, onDelete, onEdit, onRevokeSessions };
}

describe("UsersTableRow", () => {
	beforeEach(() => {
		setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
	});

	it("offers an operator the actions on an ordinary user only", () => {
		setAuthenticatedUser(createAuthUser({ id: 9, role: "operator" }));
		const { unmount } = renderRow(user({ role: "admin" }));
		expect(screen.getByRole("button", { name: "Delete user" })).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "Revoke sessions" }),
		).toBeDisabled();
		unmount();

		renderRow(user({ role: "user" }));
		expect(screen.getByRole("button", { name: "Delete user" })).toBeEnabled();
	});

	it("renders the user id in the first table cell", () => {
		renderRow(user({ id: 42 }));

		const cells = screen.getAllByRole("cell");
		expect(cells[0]).toHaveTextContent("42");
	});

	it("renders display name, username, email, and uploaded avatar", () => {
		const { container } = renderRow();

		expect(screen.getByText("Display Cat")).toBeInTheDocument();
		expect(screen.getByText("@alex · alex@example.com")).toBeInTheDocument();
		const img = container.querySelector("img");
		expect(img).toHaveAttribute("src", "https://example.test/avatar-512.webp");
	});

	it("falls back to username initials when display name and avatar are missing", () => {
		renderRow(
			user({
				username: "fallback",
				email: "fallback@example.com",
				profile: {
					display_name: "   ",
					avatar: {
						source: "none",
						url_512: null,
						url_1024: null,
						version: 0,
					},
				},
			}),
		);

		expect(screen.getByText("fallback")).toBeInTheDocument();
		expect(screen.getByText("fallback@example.com")).toBeInTheDocument();
		expect(screen.getByText("FA")).toBeInTheDocument();
	});

	it("renders the operator role badge distinctly", () => {
		renderRow(user({ role: "operator" }));

		expect(screen.getByText("Operator")).toBeInTheDocument();
		expect(screen.queryByText("User")).not.toBeInTheDocument();
	});

	it("shows the user group the account belongs to", () => {
		renderRow(user({ group_id: 2, group_name: "VIP" }));

		expect(screen.getByText("VIP")).toBeInTheDocument();
	});

	it("opens details from row keyboard and click interactions", () => {
		const { onEdit } = renderRow();
		const row = screen.getByRole("row");

		fireEvent.click(row);
		fireEvent.keyDown(row, { key: "Enter" });
		fireEvent.keyDown(row, { key: " " });

		expect(onEdit).toHaveBeenCalledTimes(3);
	});

	it("keeps action clicks out of row navigation", () => {
		const { onDelete, onEdit, onRevokeSessions } = renderRow();

		fireEvent.click(screen.getByRole("button", { name: "Edit user" }));
		fireEvent.click(screen.getByRole("button", { name: "Revoke sessions" }));
		fireEvent.click(screen.getByRole("button", { name: "Delete user" }));

		expect(onEdit).toHaveBeenCalledTimes(1);
		expect(onRevokeSessions).toHaveBeenCalledTimes(1);
		expect(onDelete).toHaveBeenCalledTimes(1);
	});

	it("keeps revoke available and lets the first account be deleted", () => {
		renderRow(
			user({
				id: 1,
				username: "root",
				email: "root@example.com",
			}),
		);

		expect(
			screen.getByRole("button", { name: "Revoke sessions" }),
		).toBeEnabled();
		expect(screen.getByRole("button", { name: "Delete user" })).toBeEnabled();
	});

	it.each([
		["proven", "Email confirmed"],
		["assumed", "Email assumed"],
		["unchecked", "Email unchecked"],
		["awaiting_activation", "Awaiting activation"],
	] as const)("shows the %s email standing", (standing, label) => {
		renderRow(user({ email_standing: standing }));

		expect(screen.getByText(label)).toBeInTheDocument();
	});

	it("shows deleting and revoking spinner states", () => {
		const target = user({ id: 8 });
		render(
			<table>
				<tbody>
					<UsersTableRow
						user={target}
						deletingId={8}
						revokingId={8}
						onDelete={vi.fn()}
						onEdit={vi.fn()}
						onRevokeSessions={vi.fn()}
					/>
				</tbody>
			</table>,
		);

		const row = screen.getByRole("row");
		const buttons = within(row).getAllByRole("button");
		expect(buttons[1]).toBeDisabled();
		expect(buttons[2]).toBeDisabled();
		expect(row.querySelectorAll(".animate-spin")).toHaveLength(2);
	});
});

describe("UsersTableHeader", () => {
	it("renders non-sortable user list columns", () => {
		render(
			<table>
				<UsersTableHeader />
			</table>,
		);

		expect(screen.getByText("ID")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: /ID/ }),
		).not.toBeInTheDocument();
	});
});
