import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import ResetPasswordPage from "./ResetPasswordPage";

const authServiceMock = vi.hoisted(() => ({
	confirmPasswordReset: vi.fn(),
	previewPasswordReset: vi.fn(),
	requestPasswordReset: vi.fn(),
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

function renderResetPasswordPage(initialEntry = "/app/reset-password") {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route path="/app/reset-password" element={<ResetPasswordPage />} />
				<Route path="/app/login" element={<div>login route</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

describe("ResetPasswordPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.requestPasswordReset.mockResolvedValue({
			message: "accepted",
		});
		authServiceMock.previewPasswordReset.mockResolvedValue("keeps_credentials");
		authServiceMock.confirmPasswordReset.mockResolvedValue({ session: null });
	});

	it("requests a reset email with a normalized address", async () => {
		renderResetPasswordPage();

		fireEvent.change(await screen.findByLabelText("Email"), {
			target: { value: "  alex@example.com  " },
		});
		fireEvent.click(screen.getByRole("button", { name: "Send reset email" }));

		await waitFor(() =>
			expect(authServiceMock.requestPasswordReset).toHaveBeenCalledWith({
				email: "alex@example.com",
			}),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"If the email exists, a reset message will be sent to that address.",
		);
		expect(await screen.findByText("login route")).toBeInTheDocument();
	});

	it("offers no reset by mail when the site sends no mail", async () => {
		useFrontendConfigStore.setState({ mailLinksAvailable: false });
		renderResetPasswordPage();

		expect(
			await screen.findByText(
				"This site does not send mail, so a password can't be reset by mail. Ask an administrator to set a temporary password for you.",
			),
		).toBeInTheDocument();
		expect(screen.queryByLabelText("Email")).not.toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Back to login" }));
		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(authServiceMock.requestPasswordReset).not.toHaveBeenCalled();
	});

	it("blocks reset email requests until the email is valid", async () => {
		renderResetPasswordPage();

		const submit = await screen.findByRole("button", {
			name: "Send reset email",
		});
		expect(submit).toBeDisabled();

		fireEvent.change(screen.getByLabelText("Email"), {
			target: { value: "bad-email" },
		});
		expect(submit).toBeDisabled();
		expect(authServiceMock.requestPasswordReset).not.toHaveBeenCalled();

		fireEvent.change(screen.getByLabelText("Email"), {
			target: { value: "alex@example.com" },
		});
		expect(submit).not.toBeDisabled();
	});

	it("shows API failures while requesting a reset email", async () => {
		authServiceMock.requestPasswordReset.mockRejectedValueOnce(
			new ApiError("rate_limited", "too many requests"),
		);
		renderResetPasswordPage();

		fireEvent.change(await screen.findByLabelText("Email"), {
			target: { value: "alex@example.com" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Send reset email" }));

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"Too many requests. Please try again shortly.",
			),
		);
		expect(screen.queryByText("login route")).not.toBeInTheDocument();
	});

	it("confirms a password reset token and returns to login", async () => {
		renderResetPasswordPage("/app/reset-password#token=reset-token");

		fireEvent.change(await screen.findByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Update password" }));

		await waitFor(() =>
			expect(authServiceMock.confirmPasswordReset).toHaveBeenCalledWith({
				token: "reset-token",
				new_password: "secret-password",
			}),
		);
		expect(await screen.findByText("login route")).toBeInTheDocument();
	});

	it("validates password reset confirmation fields", async () => {
		renderResetPasswordPage("/app/reset-password#token=reset-token");

		const submit = await screen.findByRole("button", {
			name: "Update password",
		});
		expect(submit).toBeDisabled();

		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "short" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "different" },
		});
		expect(
			screen.getByText(
				"Password must be 8-128 printable ASCII characters (letters, digits, spaces and symbols).",
			),
		).toBeInTheDocument();
		expect(screen.getByText("Passwords do not match.")).toBeInTheDocument();
		expect(submit).toBeDisabled();
		expect(authServiceMock.confirmPasswordReset).not.toHaveBeenCalled();

		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "secret-password" },
		});
		expect(submit).not.toBeDisabled();
	});

	it("validates password reset length boundaries", async () => {
		renderResetPasswordPage("/app/reset-password#token=reset-token");

		const submit = await screen.findByRole("button", {
			name: "Update password",
		});
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "a".repeat(129) },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "a".repeat(129) },
		});
		expect(
			screen.getByText(
				"Password must be 8-128 printable ASCII characters (letters, digits, spaces and symbols).",
			),
		).toBeInTheDocument();
		expect(submit).toBeDisabled();

		const maxPassword = "a".repeat(128);
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: maxPassword },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: maxPassword },
		});
		expect(
			screen.queryByText(
				"Password must be 8-128 printable ASCII characters (letters, digits, spaces and symbols).",
			),
		).not.toBeInTheDocument();
		expect(submit).not.toBeDisabled();
	});

	it("shows the invalid state when the confirmation answers link_not_valid", async () => {
		authServiceMock.confirmPasswordReset.mockRejectedValueOnce(
			new ApiError("auth.link_not_valid", "the link is not valid any more"),
		);
		renderResetPasswordPage("/app/reset-password#token=spent-token");

		fireEvent.change(await screen.findByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Update password" }));

		expect(await screen.findByText("Invalid reset link")).toBeInTheDocument();
	});

	it("previews the link: a dead link never shows the form", async () => {
		authServiceMock.previewPasswordReset.mockResolvedValueOnce(
			"link_not_valid",
		);
		renderResetPasswordPage("/app/reset-password#token=dead-token");

		expect(await screen.findByText("Invalid reset link")).toBeInTheDocument();
		expect(authServiceMock.previewPasswordReset).toHaveBeenCalledWith(
			"dead-token",
		);
		expect(screen.queryByLabelText("Password")).not.toBeInTheDocument();
	});

	it("warns before a reset that removes the account's other ways in", async () => {
		authServiceMock.previewPasswordReset.mockResolvedValueOnce(
			"removes_credentials",
		);
		renderResetPasswordPage("/app/reset-password#token=unproven-token");

		expect(
			await screen.findByText(/also removes its passkeys/),
		).toBeInTheDocument();
		expect(screen.getByLabelText("Password")).toBeInTheDocument();
	});

	it("keeps the warning away when the address is proven", async () => {
		renderResetPasswordPage("/app/reset-password#token=reset-token");

		expect(await screen.findByLabelText("Password")).toBeInTheDocument();
		expect(
			screen.queryByText(/also removes its passkeys/),
		).not.toBeInTheDocument();
	});
});
