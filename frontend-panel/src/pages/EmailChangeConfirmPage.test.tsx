import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { createAuthUser } from "@/test/fixtures";
import EmailChangeConfirmPage from "./EmailChangeConfirmPage";

const authServiceMock = vi.hoisted(() => ({
	confirmEmailChange: vi.fn(),
	me: vi.fn(),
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

function renderPage(initialEntry: string) {
	useAuthStore.setState({
		user: createAuthUser(),
		checking: false,
		error: null,
		expiresAt: Date.now() + 60_000,
		isAuthStale: false,
		isAuthenticated: true,
		isAdmin: false,
	});
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<Routes>
				<Route
					path="/app/email-change/confirm"
					element={<EmailChangeConfirmPage />}
				/>
				<Route path="/app/account/settings" element={<div>settings</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

describe("EmailChangeConfirmPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.confirmEmailChange.mockResolvedValue("changed");
		authServiceMock.me.mockResolvedValue(
			createAuthUser({ email: "next@example.com" }),
		);
	});

	it("changes nothing until the user confirms", async () => {
		renderPage("/app/email-change/confirm?token=change-token");

		expect(
			await screen.findByRole("button", { name: "Confirm new email" }),
		).toBeInTheDocument();
		expect(authServiceMock.confirmEmailChange).not.toHaveBeenCalled();
	});

	it("confirms, refreshes the user and returns to settings", async () => {
		renderPage("/app/email-change/confirm?token=change-token");

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm new email" }),
		);

		await waitFor(() =>
			expect(authServiceMock.confirmEmailChange).toHaveBeenCalledWith(
				"change-token",
			),
		);
		expect(await screen.findByText("settings")).toBeInTheDocument();
		expect(useAuthStore.getState().user?.email).toBe("next@example.com");
		expect(toastMock.success).toHaveBeenCalledWith("Email updated.");
	});

	it("asks for another address when it was taken meanwhile", async () => {
		authServiceMock.confirmEmailChange.mockResolvedValueOnce("choose_another");
		renderPage("/app/email-change/confirm?token=change-token");

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm new email" }),
		);

		expect(
			await screen.findByText(/can't be used any more/),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Confirm new email" }),
		).not.toBeInTheDocument();
		expect(authServiceMock.me).not.toHaveBeenCalled();
	});

	it("shows the dead-link state for link_not_valid and without a token", async () => {
		authServiceMock.confirmEmailChange.mockRejectedValueOnce(
			new ApiError("auth.link_not_valid", "the link is not valid any more"),
		);
		const { unmount } = renderPage(
			"/app/email-change/confirm?token=spent-token",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm new email" }),
		);
		expect(
			await screen.findByText(/already used, has expired, was cancelled/),
		).toBeInTheDocument();
		unmount();

		renderPage("/app/email-change/confirm");
		expect(
			await screen.findByText(/already used, has expired, was cancelled/),
		).toBeInTheDocument();
	});
});
