import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { setRecentSignIn } from "@/test/authState";
import type { AuthUserInfo, ExternalAuthLinkDescription } from "@/types/api";
import ExternalAuthLinkPage from "./ExternalAuthLinkPage";

const authServiceMock = vi.hoisted(() => ({
	logout: vi.fn(),
	me: vi.fn(),
	reverify: vi.fn(),
}));

const externalAuthServiceMock = vi.hoisted(() => ({
	completeLink: vi.fn(),
	declineLink: vi.fn(),
	describeLink: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	info: vi.fn(),
	success: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("@/services/externalAuthService", () => ({
	externalAuthService: externalAuthServiceMock,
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

const description: ExternalAuthLinkDescription = {
	address: { email: "alex@example.com", kind: "no_other_account" },
	external_account: "alex-gh",
	provider_display_name: "GitHub",
	provider_icon_url: null,
	provider_kind: "github",
};

function LocationProbe() {
	const location = useLocation();
	return (
		<output data-testid="location">
			{location.pathname}
			{location.search}
		</output>
	);
}

function renderPage(entry = "/app/external-auth/link?pending=pending-1") {
	return render(
		<MemoryRouter initialEntries={[entry]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/external-auth/link"
					element={<ExternalAuthLinkPage />}
				/>
				<Route path="/app/login" element={<div>login route</div>} />
				<Route path="/app/account" element={<div>account route</div>} />
				<Route
					path="/app/account/settings"
					element={<div>settings route</div>}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

function signIn() {
	useAuthStore.setState({
		accessReviewRequired: false,
		checking: false,
		error: null,
		errorCode: null,
		expiresAt: Date.now() + 60_000,
		isAuthenticated: true,
		isAuthStale: false,
		user,
	});
}

describe("ExternalAuthLinkPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		setRecentSignIn();
		authServiceMock.me.mockResolvedValue(user);
		useAuthStore.getState().clear();
		useAuthStore.setState({ checking: false });
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.logout.mockResolvedValue(undefined);
		externalAuthServiceMock.describeLink.mockResolvedValue(description);
		externalAuthServiceMock.declineLink.mockResolvedValue(undefined);
	});

	it("asks a signed-out visitor to sign in and come back", async () => {
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "Sign in to link" }),
		);

		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(screen.getByTestId("location")).toHaveTextContent(
			"/app/login?next=%2Fapp%2Fexternal-auth%2Flink%3Fpending%3Dpending-1",
		);
		expect(externalAuthServiceMock.describeLink).not.toHaveBeenCalled();
	});

	it("lets a signed-out visitor decline", async () => {
		renderPage();

		fireEvent.click(await screen.findByRole("button", { name: "Don't link" }));

		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(externalAuthServiceMock.declineLink).toHaveBeenCalledWith(
			"pending-1",
		);
	});

	it("links for a signed-in account and goes to the settings", async () => {
		externalAuthServiceMock.completeLink.mockResolvedValue({
			status: "linked",
		});
		signIn();
		renderPage();

		expect(
			await screen.findByText(/Link alex-gh from GitHub/),
		).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "Link account" }));

		expect(await screen.findByText("settings route")).toBeInTheDocument();
		expect(externalAuthServiceMock.completeLink).toHaveBeenCalledWith(
			"pending-1",
		);
		expect(screen.getByTestId("location")).toHaveTextContent(
			"auth_redirect=external_auth_linked",
		);
	});

	it("names the reported address and whether another account has it", async () => {
		externalAuthServiceMock.describeLink.mockResolvedValue({
			...description,
			address: { email: "taken@example.com", kind: "another_account" },
		});
		signIn();
		renderPage();

		expect(
			await screen.findByText(
				"Email reported by the provider: taken@example.com",
			),
		).toBeInTheDocument();
		expect(
			screen.getByText("This address belongs to another account here."),
		).toBeInTheDocument();
	});

	it("shows no address when the provider reported none", async () => {
		externalAuthServiceMock.describeLink.mockResolvedValue({
			...description,
			address: { kind: "none" },
		});
		signIn();
		renderPage();

		expect(
			await screen.findByText(/Link alex-gh from GitHub/),
		).toBeInTheDocument();
		expect(
			screen.queryByText(/Email reported by the provider/),
		).not.toBeInTheDocument();
		expect(
			screen.queryByText("This address belongs to another account here."),
		).not.toBeInTheDocument();
	});

	it("confirms a session too old to link in place and links", async () => {
		externalAuthServiceMock.completeLink
			.mockRejectedValueOnce(
				new ApiError("auth.recent_sign_in_required", "confirm it's you"),
			)
			.mockResolvedValueOnce({ status: "linked" });
		authServiceMock.reverify.mockResolvedValue(undefined);
		signIn();
		renderPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "Link account" }),
		);
		await screen.findByRole("dialog", { name: "Confirm it's you" });
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		await waitFor(() =>
			expect(screen.getByTestId("location")).toHaveTextContent(
				"/app/account/settings",
			),
		);
		expect(authServiceMock.reverify).toHaveBeenCalledWith("secret-password");
		expect(externalAuthServiceMock.completeLink).toHaveBeenCalledTimes(2);
		expect(authServiceMock.logout).not.toHaveBeenCalled();
		expect(useAuthStore.getState().isAuthenticated).toBe(true);
	});

	it("asks to start again when the sign-in is gone", async () => {
		externalAuthServiceMock.describeLink.mockRejectedValue(
			new ApiError("external_auth.state_expired", "start again"),
		);
		signIn();
		renderPage();

		expect(
			await screen.findByText("Start the sign-in again"),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Link account" }),
		).not.toBeInTheDocument();
		expect(toastMock.error).not.toHaveBeenCalled();
	});

	it("asks to start again without a pending sign-in", async () => {
		signIn();
		renderPage("/app/external-auth/link");

		expect(
			await screen.findByText("Start the sign-in again"),
		).toBeInTheDocument();
		expect(externalAuthServiceMock.describeLink).not.toHaveBeenCalled();
	});
});
