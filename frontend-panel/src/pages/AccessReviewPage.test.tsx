import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { AuthUserInfo } from "@/types/api";
import AccessReviewPage from "./AccessReviewPage";

const authServiceMock = vi.hoisted(() => ({
	finishAccessReview: vi.fn(),
	logout: vi.fn(),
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

const user: AuthUserInfo = {
	email: "alex@example.com",
	email_verified: true,
	id: 7,
	must_change_password: false,
	operator_scopes: [],
	profile: {
		avatar: { source: "none", url_1024: null, url_512: null, version: 0 },
		display_name: "Alex",
	},
	role: "user",
	status: "active",
	username: "alex",
};

function renderPage() {
	return render(
		<MemoryRouter initialEntries={["/app/access-review"]}>
			<Routes>
				<Route path="/app/access-review" element={<AccessReviewPage />} />
				<Route path="/app/login" element={<div>login route</div>} />
				<Route path="/app/account" element={<div>account route</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

function setReviewState(accessReviewRequired: boolean) {
	useAuthStore.setState({
		accessReviewRequired,
		checking: false,
		error: null,
		errorCode: null,
		expiresAt: Date.now() + 60_000,
		isAuthenticated: true,
		isAuthStale: false,
		user,
	});
}

describe("AccessReviewPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.me.mockResolvedValue(user);
		authServiceMock.logout.mockResolvedValue(undefined);
	});

	it("goes to the account when no review is pending", async () => {
		setReviewState(false);
		renderPage();
		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("finishes the review and continues with a full session", async () => {
		authServiceMock.finishAccessReview.mockResolvedValue({
			expires_in: 3600,
			status: "authenticated",
		});
		setReviewState(true);
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "Finish review" }),
		);

		expect(await screen.findByText("account route")).toBeInTheDocument();
		expect(authServiceMock.finishAccessReview).toHaveBeenCalledTimes(1);
		expect(useAuthStore.getState().accessReviewRequired).toBe(false);
		expect(toastMock.success).toHaveBeenCalled();
	});

	it("continues into the app when no review is due", async () => {
		authServiceMock.finishAccessReview.mockRejectedValue(
			new ApiError("auth.access_review_not_due", "no access review is due"),
		);
		setReviewState(true);
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "Finish review" }),
		);

		expect(await screen.findByText("account route")).toBeInTheDocument();
		expect(useAuthStore.getState().accessReviewRequired).toBe(false);
		expect(authServiceMock.me).not.toHaveBeenCalled();
	});

	it("asks to finish from the reset's session when this one is another", async () => {
		authServiceMock.finishAccessReview.mockRejectedValue(
			new ApiError(
				"auth.access_review_not_reset_session",
				"finish the review from the reset's session",
			),
		);
		setReviewState(true);
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "Finish review" }),
		);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"Finish from the session you reset your password in, or reset it again.",
			),
		);
		expect(useAuthStore.getState().accessReviewRequired).toBe(true);
		expect(screen.queryByText("account route")).not.toBeInTheDocument();
	});

	it("sends an ended session to sign in again", async () => {
		authServiceMock.finishAccessReview.mockRejectedValue(
			new ApiError("auth.sign_in_again", "sign in again"),
		);
		setReviewState(true);
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "Finish review" }),
		);

		expect(await screen.findByText("login route")).toBeInTheDocument();
		await waitFor(() =>
			expect(useAuthStore.getState().isAuthenticated).toBe(false),
		);
	});
});
