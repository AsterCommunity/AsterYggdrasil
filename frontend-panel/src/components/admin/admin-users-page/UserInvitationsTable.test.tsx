import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import {
	UserInvitationsTableHeader,
	UserInvitationsTableRow,
} from "@/components/admin/admin-users-page/UserInvitationsTable";
import { i18next } from "@/i18n";
import { createAdminInvitation } from "@/test/fixtures";
import type {
	AdminUserInvitationInfo,
	UserInvitationStatus,
} from "@/types/api";

function invitation(
	overrides: Partial<AdminUserInvitationInfo> = {},
): AdminUserInvitationInfo {
	return createAdminInvitation(overrides);
}

function renderRow(
	target: AdminUserInvitationInfo = invitation(),
	{
		revokingInvitationId = null,
	}: { revokingInvitationId?: number | null } = {},
) {
	const onRevokeInvitation = vi.fn();
	const { container } = render(
		<table>
			<tbody>
				<UserInvitationsTableRow
					invitation={target}
					revokingInvitationId={revokingInvitationId}
					onRevokeInvitation={onRevokeInvitation}
				/>
			</tbody>
		</table>,
	);
	return {
		container,
		onRevokeInvitation,
		row: screen.getByRole("row"),
	};
}

const statusCases: ReadonlyArray<[UserInvitationStatus, string, string[]]> = [
	["pending", "Pending", ["bg-primary-soft", "text-primary"]],
	["accepted", "Accepted", ["bg-success/10", "text-success"]],
	[
		"revoked",
		"Revoked",
		["border-muted-foreground/30", "bg-muted/40", "text-muted-foreground"],
	],
	["expired", "Expired", ["bg-warning/10", "text-warning"]],
];

describe("UserInvitationsTableRow", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("en-US");
	});

	it.each(statusCases)(
		"renders the %s status badge with its tone",
		(status, label, classes) => {
			renderRow(invitation({ status }));

			const badge = screen.getByText(label);
			expect(badge).toHaveClass(...classes);
		},
	);

	it("renders the invitation id, email, and formatted timestamps", () => {
		const target = invitation({
			id: 42,
			email: "invitee@example.com",
			expires_at: "2026-06-25T00:00:00.000Z",
			created_at: "2026-06-18T00:00:00.000Z",
		});
		const { row } = renderRow(target);

		const cells = within(row).getAllByRole("cell");
		expect(cells[0]).toHaveTextContent("42");
		expect(within(row).getByText("invitee@example.com")).toBeInTheDocument();
		expect(within(row).getByTitle("2026-06-25T00:00:00.000Z")).toHaveAttribute(
			"datetime",
			"2026-06-25T00:00:00.000Z",
		);
		expect(within(row).getByTitle("2026-06-18T00:00:00.000Z")).toHaveAttribute(
			"datetime",
			"2026-06-18T00:00:00.000Z",
		);
	});

	it("shows the accepting user and tolerates a missing email", () => {
		renderRow(
			invitation({
				status: "accepted",
				email: null,
				accepted_user_id: 9,
			}),
		);

		expect(screen.getByText("Accepted by user #9")).toBeInTheDocument();
		expect(screen.getByText("Accepted")).toBeInTheDocument();
		expect(screen.queryByText("invitee@example.com")).not.toBeInTheDocument();
	});

	it("renders neither email nor accepted user when both are absent", () => {
		const { row } = renderRow(
			invitation({
				status: "expired",
				email: null,
				accepted_user_id: null,
			}),
		);

		expect(screen.queryByText(/Accepted by user/)).not.toBeInTheDocument();
		expect(within(row).getAllByRole("cell")).toHaveLength(6);
	});

	it("enables revoking pending invitations and invokes the callback", () => {
		const target = invitation({ id: 42, status: "pending" });
		const { onRevokeInvitation } = renderRow(target);

		const button = screen.getByRole("button", { name: "Revoke invitation" });
		expect(button).toBeEnabled();
		fireEvent.click(button);

		expect(onRevokeInvitation).toHaveBeenCalledTimes(1);
		expect(onRevokeInvitation).toHaveBeenCalledWith(target);
	});

	it.each(["accepted", "revoked", "expired"] as const)(
		"disables revoking for %s invitations",
		(status) => {
			const target = invitation({ status });
			const { onRevokeInvitation } = renderRow(target);

			const button = screen.getByRole("button", {
				name: "Revoke invitation",
			});
			expect(button).toBeDisabled();
			fireEvent.click(button);
			expect(onRevokeInvitation).not.toHaveBeenCalled();
		},
	);

	it("shows a spinner and disables the row being revoked", () => {
		const target = invitation({ id: 42, status: "pending" });
		const { onRevokeInvitation, row } = renderRow(target, {
			revokingInvitationId: 42,
		});

		const button = within(row).getByRole("button", {
			name: "Revoke invitation",
		});
		expect(button).toBeDisabled();
		expect(row.querySelectorAll(".animate-spin")).toHaveLength(1);
		fireEvent.click(button);
		expect(onRevokeInvitation).not.toHaveBeenCalled();
	});

	it("keeps another pending row revocable while a different row is busy", () => {
		renderRow(invitation({ id: 42, status: "pending" }), {
			revokingInvitationId: 7,
		});

		expect(
			screen.getByRole("button", { name: "Revoke invitation" }),
		).toBeEnabled();
	});
});

describe("UserInvitationsTableHeader", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("en-US");
	});

	it("renders the invitation table columns", () => {
		render(
			<table>
				<thead>
					<UserInvitationsTableHeader />
				</thead>
			</table>,
		);

		for (const label of [
			"ID",
			"Email",
			"Status",
			"Expires",
			"Created",
			"Actions",
		]) {
			expect(screen.getByText(label)).toBeInTheDocument();
		}
	});
});
