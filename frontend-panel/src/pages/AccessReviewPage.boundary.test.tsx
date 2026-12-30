import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { DEFAULT_BRANDING } from "@/lib/branding";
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
	email_change_pending: false,
	email_standing: "proven",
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

describe("AccessReviewPage boundary behavior", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.me.mockResolvedValue(user);
		authServiceMock.logout.mockResolvedValue(undefined);
	});

	it("renders the loading state while the session is being checked", async () => {
		setReviewState(true);
		useAuthStore.setState({ checking: true });

		renderPage();

		expect(await screen.findByText("Loading")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Finish review" }),
		).not.toBeInTheDocument();
	});

	it("reports a failed finish, shows the pending state, and recovers", async () => {
		let rejectFinish: (error: Error) => void = () => undefined;
		authServiceMock.finishAccessReview.mockReturnValue(
			new Promise((_resolve, reject) => {
				rejectFinish = reject;
			}),
		);
		setReviewState(true);
		renderPage();

		const finish = await screen.findByRole("button", { name: "Finish review" });
		const logout = screen.getByRole("button", { name: "Logout" });
		fireEvent.click(finish);

		await waitFor(() => expect(finish).toBeDisabled());
		expect(logout).toBeDisabled();

		rejectFinish(new Error("finish offline"));

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("finish offline"),
		);
		expect(
			screen.getByRole("button", { name: "Finish review" }),
		).not.toBeDisabled();
		expect(screen.getByRole("button", { name: "Logout" })).not.toBeDisabled();
	});

	it("signs out, navigates to login, and clears the session", async () => {
		setReviewState(true);
		renderPage();

		fireEvent.click(await screen.findByRole("button", { name: "Logout" }));

		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(authServiceMock.logout).toHaveBeenCalledTimes(1);
		await waitFor(() =>
			expect(useAuthStore.getState().isAuthenticated).toBe(false),
		);
	});

	it("shows the sign-out pending state and reports logout failures without leaving", async () => {
		let rejectLogout: (error: Error) => void = () => undefined;
		authServiceMock.logout.mockReturnValue(
			new Promise((_resolve, reject) => {
				rejectLogout = reject;
			}),
		);
		setReviewState(true);
		renderPage();

		const logout = await screen.findByRole("button", { name: "Logout" });
		const finish = screen.getByRole("button", { name: "Finish review" });
		fireEvent.click(logout);

		await waitFor(() => expect(logout).toBeDisabled());
		expect(finish).toBeDisabled();

		rejectLogout(new Error("logout offline"));

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("logout offline"),
		);
		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(useAuthStore.getState().isAuthenticated).toBe(false);
	});

	it("uses the configured branding title and falls back to the default name", () => {
		setReviewState(true);
		useFrontendConfigStore.setState({
			branding: { ...DEFAULT_BRANDING, title: "" },
		});
		const { unmount } = renderPage();
		expect(screen.getAllByText("AsterYggdrasil").length).toBeGreaterThan(0);
		unmount();

		useFrontendConfigStore.setState({
			branding: { ...DEFAULT_BRANDING, title: "My Skin Site" },
		});
		renderPage();
		expect(screen.getAllByText("My Skin Site").length).toBeGreaterThan(0);
	});
});
