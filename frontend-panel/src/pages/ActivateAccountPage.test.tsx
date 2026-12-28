import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { createAuthUser } from "@/test/fixtures";
import ActivateAccountPage from "./ActivateAccountPage";

const authServiceMock = vi.hoisted(() => ({
	activateAccount: vi.fn(),
	me: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
	invalidateAuthServiceCaches: vi.fn(),
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

function renderPage(initialEntry: string) {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route path="/app/activate" element={<ActivateAccountPage />} />
				<Route path="/app/account" element={<div>account home</div>} />
				<Route path="/app/login" element={<div>login route</div>} />
				<Route path="/app/register" element={<div>register route</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

describe("ActivateAccountPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.activateAccount.mockResolvedValue({
			expires_in: 900,
			status: "authenticated",
		});
		authServiceMock.me.mockResolvedValue(createAuthUser());
	});

	it("activates with the link and the password, then signs in", async () => {
		renderPage("/app/activate#token=activation-token");

		fireEvent.change(await screen.findByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(
			screen.getByRole("button", { name: "Activate and sign in" }),
		);

		await waitFor(() =>
			expect(authServiceMock.activateAccount).toHaveBeenCalledWith({
				token: "activation-token",
				password: "secret-password",
			}),
		);
		expect(await screen.findByText("account home")).toBeInTheDocument();
		expect(useAuthStore.getState().user?.username).toBe("alex");
		expect(toastMock.success).toHaveBeenCalledWith(
			"Account activated. Sign in to continue.",
		);
	});

	it("keeps the button disabled until a password is entered", async () => {
		renderPage("/app/activate#token=activation-token");

		expect(
			await screen.findByRole("button", { name: "Activate and sign in" }),
		).toBeDisabled();
	});

	it("shows the dead-link state when the server answers link_not_valid", async () => {
		authServiceMock.activateAccount.mockRejectedValueOnce(
			new ApiError("auth.link_not_valid", "the link is not valid any more"),
		);
		renderPage("/app/activate#token=spent-token");

		fireEvent.change(await screen.findByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(
			screen.getByRole("button", { name: "Activate and sign in" }),
		);

		expect(
			await screen.findByText("Activation link not valid"),
		).toBeInTheDocument();
		expect(screen.queryByLabelText("Password")).not.toBeInTheDocument();
		expect(useAuthStore.getState().user).toBeNull();
	});

	it("keeps the form after a wrong password and says why", async () => {
		authServiceMock.activateAccount.mockRejectedValueOnce(
			new ApiError("auth.credentials_failed", "invalid credentials"),
		);
		renderPage("/app/activate#token=activation-token");

		fireEvent.change(await screen.findByLabelText("Password"), {
			target: { value: "wrong-password" },
		});
		fireEvent.click(
			screen.getByRole("button", { name: "Activate and sign in" }),
		);

		await waitFor(() => expect(toastMock.error).toHaveBeenCalled());
		expect(screen.getByLabelText("Password")).toBeInTheDocument();
	});

	it("shows the dead-link state without a token", async () => {
		renderPage("/app/activate");

		expect(
			await screen.findByText("Activation link not valid"),
		).toBeInTheDocument();
		expect(authServiceMock.activateAccount).not.toHaveBeenCalled();
	});
});
