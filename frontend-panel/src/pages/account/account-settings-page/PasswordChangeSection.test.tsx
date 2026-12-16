import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { createAuthUser } from "@/test/fixtures";
import { PasswordChangeSection } from "./PasswordChangeSection";

const authServiceMock = vi.hoisted(() => ({
	changePassword: vi.fn(),
	me: vi.fn(),
	reverify: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

const user = createAuthUser();

function renderSection() {
	useAuthStore.setState({
		checking: false,
		expiresAt: Date.now() + 60_000,
		isAuthStale: false,
		isAuthenticated: true,
		user,
	});
	return render(
		<MemoryRouter>
			<PasswordChangeSection />
		</MemoryRouter>,
	);
}

function fill(current: string, next: string, confirm = next) {
	fireEvent.change(screen.getByLabelText("Current password"), {
		target: { value: current },
	});
	fireEvent.change(screen.getByLabelText("New password"), {
		target: { value: next },
	});
	fireEvent.change(screen.getByLabelText("Confirm password"), {
		target: { value: confirm },
	});
}

function submit() {
	fireEvent.click(screen.getByRole("button", { name: "Change password" }));
}

describe("PasswordChangeSection", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		authServiceMock.changePassword.mockResolvedValue({
			expires_in: 3600,
			status: "authenticated",
		});
		authServiceMock.me.mockResolvedValue(user);
		authServiceMock.reverify.mockResolvedValue(undefined);
	});

	it("changes the password, says other devices signed out and clears the form", async () => {
		renderSection();

		fill("old-password", "new-password");
		submit();

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith(
				"Password changed. Other devices were signed out.",
			),
		);
		expect(authServiceMock.changePassword).toHaveBeenCalledWith({
			current_password: "old-password",
			new_password: "new-password",
		});
		expect(screen.getByLabelText("Current password")).toHaveValue("");
		expect(screen.getByLabelText("New password")).toHaveValue("");
		expect(screen.getByLabelText("Confirm password")).toHaveValue("");
		expect(useAuthStore.getState().isAuthenticated).toBe(true);
	});

	it("points at the current password when the server refuses it", async () => {
		authServiceMock.changePassword.mockRejectedValue(
			new ApiError("auth.credentials_failed", "current password is incorrect"),
		);
		renderSection();

		fill("wrong-password", "new-password");
		submit();

		expect(
			await screen.findByText("The current password is incorrect."),
		).toBeInTheDocument();
		expect(screen.getByLabelText("Current password")).toHaveAttribute(
			"aria-invalid",
			"true",
		);
		expect(screen.getByLabelText("New password")).toHaveValue("new-password");
		expect(toastMock.success).not.toHaveBeenCalled();
		expect(toastMock.error).not.toHaveBeenCalled();
	});

	it("points at the new password when the policy refuses it", async () => {
		authServiceMock.changePassword.mockRejectedValue(
			new ApiError("auth.password_policy_failed", "too common"),
		);
		renderSection();

		fill("old-password", "password123");
		submit();

		expect(
			await screen.findByText(
				"The new password does not meet the password policy.",
			),
		).toBeInTheDocument();
		expect(screen.getByLabelText("New password")).toHaveAttribute(
			"aria-invalid",
			"true",
		);
		expect(toastMock.error).not.toHaveBeenCalled();
	});

	it("stops a confirmation that does not match before asking the server", () => {
		renderSection();

		fill("old-password", "new-password", "other-password");

		expect(screen.getByText("Passwords do not match.")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Change password" }),
		).toBeDisabled();
		submit();
		expect(authServiceMock.changePassword).not.toHaveBeenCalled();
	});

	it("confirms a session too old to change the password and changes it", async () => {
		authServiceMock.changePassword.mockRejectedValueOnce(
			new ApiError("auth.recent_sign_in_required", "confirm it's you"),
		);
		renderSection();

		fill("old-password", "new-password");
		submit();
		await screen.findByRole("dialog", { name: "Confirm it's you" });
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "old-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith(
				"Password changed. Other devices were signed out.",
			),
		);
		expect(authServiceMock.reverify).toHaveBeenCalledWith("old-password");
		expect(authServiceMock.changePassword).toHaveBeenCalledTimes(2);
	});
});
