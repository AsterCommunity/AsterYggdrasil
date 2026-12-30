import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { setAuthenticatedUser } from "@/test/authState";
import { createAuthUser } from "@/test/fixtures";
import type { PermissionId } from "@/types/api";

vi.mock("./OperatorScopeSelector", () => ({
	AdminScopePolicyNote: () => <div>admin-scope-policy</div>,
	OperatorScopeSelector: ({
		onChange,
		value,
	}: {
		onChange: (value: PermissionId[]) => void;
		value: PermissionId[];
	}) => (
		<button
			type="button"
			onClick={() =>
				onChange([
					"com.astercosm.yggdrasil.permission.admin.users",
				] as PermissionId[])
			}
		>
			scopes-{value.length}
		</button>
	),
}));

import { UserDialog } from "./UserDialog";

function renderDialog(overrides: { submitting?: boolean } = {}) {
	const onOpenChange = vi.fn();
	const onSubmit = vi.fn();
	render(
		<UserDialog
			onOpenChange={onOpenChange}
			onSubmit={onSubmit}
			open
			submitting={overrides.submitting ?? false}
		/>,
	);
	return { onOpenChange, onSubmit };
}

function fillRequiredFields() {
	fireEvent.change(screen.getByLabelText(/^Username/), {
		target: { value: "alex-1" },
	});
	fireEvent.change(screen.getByLabelText(/^Email/), {
		target: { value: "alex@example.com" },
	});
}

beforeEach(() => {
	vi.clearAllMocks();
	setAuthenticatedUser(createAuthUser({ id: 1, role: "admin" }));
});

describe("UserDialog boundary cases", () => {
	it("shows operator scopes and submits selected scopes and status", async () => {
		const { onSubmit } = renderDialog();
		fillRequiredFields();

		fireEvent.click(screen.getAllByRole("combobox")[0] as HTMLElement);
		const operator = await screen.findByRole("option", { name: "Operator" });
		fireEvent.pointerDown(operator);
		fireEvent.click(operator);

		expect(
			screen.getByRole("button", { name: "scopes-0" }),
		).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "scopes-0" }));
		expect(
			screen.getByRole("button", { name: "scopes-1" }),
		).toBeInTheDocument();

		fireEvent.click(screen.getAllByRole("combobox")[1] as HTMLElement);
		const disabled = await screen.findByRole("option", { name: "Disabled" });
		fireEvent.pointerDown(disabled);
		fireEvent.click(disabled);

		fireEvent.click(screen.getByRole("button", { name: /Create/ }));
		expect(onSubmit).toHaveBeenCalledWith({
			email: "alex@example.com",
			must_change_password: false,
			operator_scopes: ["com.astercosm.yggdrasil.permission.admin.users"],
			password: null,
			role: "operator",
			status: "disabled",
			username: "alex-1",
		});
	});

	it("shows the admin policy note for the admin role", async () => {
		renderDialog();

		fireEvent.click(screen.getAllByRole("combobox")[0] as HTMLElement);
		const admin = await screen.findByRole("option", { name: "Admin" });
		fireEvent.pointerDown(admin);
		fireEvent.click(admin);

		expect(screen.getByText("admin-scope-policy")).toBeInTheDocument();
		expect(screen.queryByRole("button", { name: /^scopes-/ })).toBeNull();
	});

	it("validates username and email inline and blocks invalid submissions", () => {
		const { onSubmit } = renderDialog();
		const username = screen.getByLabelText(/^Username/);
		const email = screen.getByLabelText(/^Email/);

		fireEvent.change(username, { target: { value: "ab" } });
		expect(
			screen.getByText("Username must be 4-16 characters."),
		).toBeInTheDocument();

		fireEvent.change(email, { target: { value: "not-an-email" } });
		expect(
			screen.getByText("Enter a valid email address."),
		).toBeInTheDocument();
		expect(screen.getByRole("button", { name: /Create/ })).toBeDisabled();

		fireEvent.submit(username.closest("form") as HTMLFormElement);
		expect(onSubmit).not.toHaveBeenCalled();
	});

	it("disables role selection for operators and disables actions while submitting", () => {
		setAuthenticatedUser(createAuthUser({ id: 2, role: "operator" }));
		const { onOpenChange } = renderDialog();
		expect(screen.getAllByRole("combobox")[0]).toBeDisabled();
		fireEvent.click(screen.getByRole("button", { name: /Cancel/ }));
		expect(onOpenChange).toHaveBeenCalledWith(false);
	});

	it("shows the submitting spinner and disables buttons", () => {
		renderDialog({ submitting: true });
		expect(screen.getByRole("button", { name: /Cancel/ })).toBeDisabled();
		expect(screen.getByRole("button", { name: /Create/ })).toBeDisabled();
		expect(document.querySelector(".animate-spin")).toBeInTheDocument();
	});

	it("trims username and email on submit", async () => {
		const { onSubmit } = renderDialog();
		fireEvent.change(screen.getByLabelText(/^Username/), {
			target: { value: "  alex-2  " },
		});
		fireEvent.change(screen.getByLabelText(/^Email/), {
			target: { value: "  alex2@example.com  " },
		});
		fireEvent.click(screen.getByRole("button", { name: /Create/ }));
		await waitFor(() =>
			expect(onSubmit).toHaveBeenCalledWith(
				expect.objectContaining({
					email: "alex2@example.com",
					username: "alex-2",
				}),
			),
		);
	});
});
