import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AdminUserInvitationInfo } from "@/types/api";

const configState = vi.hoisted(() => ({ mailLinksAvailable: true }));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => (values ? `${key} ${JSON.stringify(values)}` : key),
	}),
}));

vi.mock("@/stores/frontendConfigStore", () => ({
	useFrontendConfigStore: (
		selector: (state: { mailLinksAvailable: boolean }) => unknown,
	) => selector(configState),
}));

import { InviteUserDialog } from "./InviteUserDialog";

const invitation = {
	email: "new@example.com",
} as AdminUserInvitationInfo;

function renderDialog(
	overrides: Partial<Parameters<typeof InviteUserDialog>[0]> = {},
) {
	const props = {
		createdInvitation: null,
		error: null,
		form: { email: "new@example.com" },
		inviting: false,
		onFieldChange: vi.fn(),
		onOpenChange: vi.fn(),
		onSubmit: vi.fn((event: { preventDefault: () => void }) => {
			event.preventDefault();
		}),
		open: true,
		...overrides,
	};
	return { ...render(<InviteUserDialog {...props} />), props };
}

beforeEach(() => {
	configState.mailLinksAvailable = true;
});

describe("InviteUserDialog", () => {
	it("submits the email form and edits the email field", () => {
		const { props } = renderDialog();
		const input = screen.getByLabelText("admin.users.inviteEmail");

		expect(input).toHaveValue("new@example.com");
		expect(input).not.toHaveAttribute("aria-invalid", "true");
		expect(
			screen.getByRole("button", { name: "admin.users.sendInvitation" }),
		).toBeEnabled();

		fireEvent.change(input, { target: { value: "other@example.com" } });
		expect(props.onFieldChange).toHaveBeenCalledWith("other@example.com");

		fireEvent.submit(input.closest("form") as HTMLFormElement);
		expect(props.onSubmit).toHaveBeenCalledTimes(1);
	});

	it("shows the validation error with accessible association", () => {
		renderDialog({ error: "Enter a valid email" });
		const input = screen.getByLabelText("admin.users.inviteEmail");
		expect(input).toHaveAttribute("aria-invalid", "true");
		expect(input).toHaveAttribute(
			"aria-describedby",
			"invite-user-email-error",
		);
		expect(screen.getByText("Enter a valid email")).toHaveAttribute(
			"id",
			"invite-user-email-error",
		);
	});

	it("shows the mail prerequisite and disables submission without mail", () => {
		configState.mailLinksAvailable = false;
		renderDialog();
		expect(screen.getByText("admin.users.inviteNeedsMail")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "admin.users.sendInvitation" }),
		).toBeDisabled();
	});

	it("renders the created invitation summary with email fallback", () => {
		const { unmount } = renderDialog({ createdInvitation: invitation });
		expect(
			screen.getByText("admin.users.invitationCreated"),
		).toBeInTheDocument();
		expect(
			screen.getByText(
				/admin\.users\.invitationMailed \{"email":"new@example\.com"\}/,
			),
		).toBeInTheDocument();
		unmount();

		renderDialog({
			createdInvitation: { email: null } as AdminUserInvitationInfo,
			form: { email: "fallback@example.com" },
		});
		expect(
			screen.getByText(
				/admin\.users\.invitationMailed \{"email":"fallback@example\.com"\}/,
			),
		).toBeInTheDocument();
	});

	it("disables cancel while inviting", () => {
		const { props } = renderDialog({ inviting: true });
		const cancel = screen.getByRole("button", { name: "common.cancel" });
		expect(cancel).toBeDisabled();

		fireEvent.click(cancel);
		expect(props.onOpenChange).not.toHaveBeenCalled();
	});

	it("closes through cancel and dialog open-change when idle", () => {
		const { props } = renderDialog();
		fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
		expect(props.onOpenChange).toHaveBeenCalledWith(false);
	});
});
