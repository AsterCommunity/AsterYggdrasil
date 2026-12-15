import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { InviteUserDialog } from "@/components/admin/admin-users-page/InviteUserDialog";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { createAdminInvitation } from "@/test/fixtures";
import type { AdminUserInvitationInfo } from "@/types/api";

function renderDialog(
	createdInvitation: AdminUserInvitationInfo | null = null,
) {
	render(
		<InviteUserDialog
			open
			createdInvitation={createdInvitation}
			error={null}
			form={{ email: "invitee@example.com" }}
			inviting={false}
			onFieldChange={vi.fn()}
			onOpenChange={vi.fn()}
			onSubmit={vi.fn()}
		/>,
	);
}

describe("InviteUserDialog", () => {
	afterEach(() => {
		useFrontendConfigStore.setState({ mailLinksAvailable: true });
	});

	it("says where the link went and offers no link to copy", () => {
		useFrontendConfigStore.setState({ mailLinksAvailable: true });
		renderDialog(createAdminInvitation());

		expect(screen.getByText("Invitation created")).toBeInTheDocument();
		expect(
			screen.getByText("Its link was mailed to invitee@example.com."),
		).toBeInTheDocument();
		// The address field only: no field shows the invitation's link.
		expect(screen.getAllByRole("textbox")).toHaveLength(1);
		expect(
			screen.queryByRole("button", { name: /copy/i }),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Send invitation" }),
		).toBeEnabled();
	});

	it("refuses to send while a mailed link cannot go out", () => {
		useFrontendConfigStore.setState({ mailLinksAvailable: false });
		renderDialog();

		expect(
			screen.getByText(
				"Configure mail delivery and the public site URL to invite users: an invitation is sent by mail only.",
			),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Send invitation" }),
		).toBeDisabled();
	});
});
