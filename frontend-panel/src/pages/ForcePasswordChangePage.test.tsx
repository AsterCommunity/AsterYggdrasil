import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
} from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { deferred } from "@/test/deferred";
import type { AuthUserInfo } from "@/types/api";
import ForcePasswordChangePage from "./ForcePasswordChangePage";

const authServiceMock = vi.hoisted(() => ({
	changePassword: vi.fn(),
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

const forcedUser: AuthUserInfo = {
	email: "alex@example.com",
	email_change_pending: false,
	email_standing: "proven",
	has_password: true,
	id: 7,
	must_change_password: true,
	profile: {
		avatar: { source: "none", url_1024: null, url_512: null, version: 0 },
		display_name: "Alex",
	},
	role: "user",
	status: "active",
	username: "alex",
};

function renderPage(initialEntry = "/app/force-password-change") {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/force-password-change"
					element={<ForcePasswordChangePage />}
				/>
				<Route path="/app/login" element={<div>login route</div>} />
				<Route path="/app/account" element={<div>account route</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

function LocationProbe() {
	const location = useLocation();
	return (
		<output data-testid="location">
			{location.pathname}
			{location.search}
			{location.hash}
		</output>
	);
}

function setAuthState(user: AuthUserInfo | null) {
	useAuthStore.setState({
		checking: false,
		error: null,
		errorCode: null,
		expiresAt: Date.now() + 60_000,
		isAdmin: user?.role === "admin",
		isAuthenticated: Boolean(user),
		isAuthStale: false,
		user,
	});
}

describe("ForcePasswordChangePage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.changePassword.mockResolvedValue({
			expires_in: 3600,
			status: "authenticated",
		});
		authServiceMock.logout.mockResolvedValue({ message: "ok" });
		authServiceMock.me.mockResolvedValue({
			...forcedUser,
			must_change_password: false,
		});
	});

	it("redirects unauthenticated users to login", async () => {
		setAuthState(null);

		renderPage();

		expect(await screen.findByText("login route")).toBeInTheDocument();
	});

	it("redirects users who are no longer required to change password", async () => {
		setAuthState({ ...forcedUser, must_change_password: false });

		renderPage();

		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("validates fields while typing and disables submit until valid", async () => {
		setAuthState(forcedUser);
		renderPage();

		const submit = await screen.findByRole("button", {
			name: "Change password",
		});
		expect(submit).toBeDisabled();

		fireEvent.change(screen.getByLabelText("Current password"), {
			target: { value: "old-password" },
		});
		fireEvent.change(screen.getByLabelText("New password"), {
			target: { value: "short" },
		});
		expect(
			screen.getByText(
				"Password must be 8-128 printable ASCII characters (letters, digits, spaces and symbols).",
			),
		).toBeInTheDocument();
		expect(submit).toBeDisabled();

		fireEvent.change(screen.getByLabelText("New password"), {
			target: { value: "old-password" },
		});
		expect(
			screen.getByText("New password cannot match the current password."),
		).toBeInTheDocument();

		fireEvent.change(screen.getByLabelText("New password"), {
			target: { value: "new-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "different" },
		});
		expect(screen.getByText("Passwords do not match.")).toBeInTheDocument();

		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "new-password" },
		});
		expect(submit).not.toBeDisabled();
	});

	it("renders with the shared login entry chrome", async () => {
		setAuthState(forcedUser);
		renderPage();

		expect(await screen.findByText("Change password")).toBeInTheDocument();
		expect(
			screen.getByText("AsterYggdrasil provides secure authentication."),
		).toBeInTheDocument();
		expect(
			screen.getByText("Yggdrasil Authentication Server"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Show password" }),
		).toBeInTheDocument();
	});

	it("shows and clears external auth redirect toast on the forced password change page", async () => {
		setAuthState(forcedUser);
		renderPage(
			"/app/force-password-change?auth_redirect=external_auth_linked&kept=1#required",
		);

		expect(await screen.findByText("Change password")).toBeInTheDocument();
		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("External account linked"),
		);
		expect(screen.getByTestId("location")).toHaveTextContent(
			"/app/force-password-change?kept=1#required",
		);
	});

	it("changes password and navigates to the account page", async () => {
		setAuthState(forcedUser);
		renderPage();

		fireEvent.change(await screen.findByLabelText("Current password"), {
			target: { value: "old-password" },
		});
		fireEvent.change(screen.getByLabelText("New password"), {
			target: { value: "new-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "new-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Change password" }));

		await waitFor(() =>
			expect(authServiceMock.changePassword).toHaveBeenCalledWith({
				current_password: "old-password",
				new_password: "new-password",
			}),
		);
		expect(authServiceMock.me).toHaveBeenCalled();
		expect(toastMock.success).toHaveBeenCalledWith("Password changed");
		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("changes the password with the current password alone, never asking to confirm it's you", async () => {
		setAuthState(forcedUser);
		renderPage();

		fireEvent.change(await screen.findByLabelText("Current password"), {
			target: { value: "old-password" },
		});
		fireEvent.change(screen.getByLabelText("New password"), {
			target: { value: "new-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "new-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Change password" }));

		expect(await screen.findByText("account route")).toBeInTheDocument();
		expect(authServiceMock.changePassword).toHaveBeenCalledTimes(1);
		expect(
			screen.queryByRole("dialog", { name: "Confirm it's you" }),
		).not.toBeInTheDocument();
	});

	it("sets a first password on an account that has none, with the password alone", async () => {
		setAuthState({ ...forcedUser, has_password: false });
		renderPage();

		expect(await screen.findByLabelText("New password")).toBeInTheDocument();
		expect(screen.queryByLabelText("Current password")).not.toBeInTheDocument();
		fireEvent.change(screen.getByLabelText("New password"), {
			target: { value: "new-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "new-password" },
		});
		expect(
			screen.getByRole("button", { name: "Set password" }),
		).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Set password" }));

		await waitFor(() =>
			expect(authServiceMock.changePassword).toHaveBeenCalledWith({
				current_password: null,
				new_password: "new-password",
			}),
		);
		expect(toastMock.success).toHaveBeenCalledWith("Password set");
		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("sends the first password once when the form submits twice before the request settles", async () => {
		setAuthState({ ...forcedUser, has_password: false });
		const pending = deferred<{ expires_in: number; status: "authenticated" }>();
		authServiceMock.changePassword.mockReturnValueOnce(pending.promise);
		renderPage();

		fireEvent.change(await screen.findByLabelText("New password"), {
			target: { value: "new-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "new-password" },
		});
		const form = screen
			.getByRole("button", { name: "Set password" })
			.closest("form");
		expect(form).not.toBeNull();
		act(() => {
			fireEvent.submit(form as HTMLFormElement);
			fireEvent.submit(form as HTMLFormElement);
		});

		expect(authServiceMock.changePassword).toHaveBeenCalledTimes(1);
		expect(authServiceMock.changePassword).toHaveBeenCalledWith({
			current_password: null,
			new_password: "new-password",
		});
		await act(async () => {
			pending.resolve({ expires_in: 3600, status: "authenticated" });
			await pending.promise;
		});
		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith("Password set"),
		);
	});

	it("allows another attempt after a refused first password", async () => {
		setAuthState({ ...forcedUser, has_password: false });
		authServiceMock.changePassword
			.mockRejectedValueOnce(new Error("refused"))
			.mockResolvedValueOnce({ expires_in: 3600, status: "authenticated" });
		renderPage();

		fireEvent.change(await screen.findByLabelText("New password"), {
			target: { value: "new-password" },
		});
		fireEvent.change(screen.getByLabelText("Confirm password"), {
			target: { value: "new-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Set password" }));
		await waitFor(() =>
			expect(authServiceMock.changePassword).toHaveBeenCalledTimes(1),
		);
		await waitFor(() => expect(toastMock.error).toHaveBeenCalled());
		fireEvent.click(screen.getByRole("button", { name: "Set password" }));

		await waitFor(() =>
			expect(authServiceMock.changePassword).toHaveBeenCalledTimes(2),
		);
	});

	it("logs out from the forced password change page", async () => {
		setAuthState(forcedUser);
		renderPage();

		fireEvent.click(await screen.findByRole("button", { name: "Logout" }));

		await waitFor(() => expect(authServiceMock.logout).toHaveBeenCalled());
		expect(await screen.findByText("login route")).toBeInTheDocument();
	});
});
