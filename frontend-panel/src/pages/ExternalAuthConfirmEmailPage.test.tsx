import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { AuthUserInfo } from "@/types/api";
import ExternalAuthConfirmEmailPage from "./ExternalAuthConfirmEmailPage";

const authServiceMock = vi.hoisted(() => ({
	me: vi.fn(),
}));

const externalAuthServiceMock = vi.hoisted(() => ({
	confirmMailStep: vi.fn(),
	requestMailStep: vi.fn(),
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

const landingMock = vi.hoisted(() => ({
	goToLandingPage: vi.fn(),
}));

vi.mock("@/lib/landing", () => landingMock);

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

function LocationProbe() {
	const location = useLocation();
	return (
		<output data-testid="location">
			{location.pathname}
			{location.search}
		</output>
	);
}

function renderPage(entry: string) {
	return render(
		<MemoryRouter initialEntries={[entry]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/external-auth/confirm-email"
					element={<ExternalAuthConfirmEmailPage />}
				/>
				<Route path="/app/external-auth/link" element={<div>link route</div>} />
				<Route path="/app/login" element={<div>login route</div>} />
				<Route path="/app/account" element={<div>account route</div>} />
				<Route
					path="/app/account/wardrobe"
					element={<div>wardrobe route</div>}
				/>
				<Route
					path="/app/force-password-change"
					element={<div>password change route</div>}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

describe("ExternalAuthConfirmEmailPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.me.mockResolvedValue(user);
		externalAuthServiceMock.requestMailStep.mockResolvedValue(undefined);
	});

	it("asks to start again without a pending sign-in", async () => {
		renderPage("/app/external-auth/confirm-email");

		expect(
			await screen.findByText("Start the sign-in again"),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Send confirmation link" }),
		).not.toBeInTheDocument();
	});

	it("reads the mailed secret from the fragment only", async () => {
		renderPage(
			"/app/external-auth/confirm-email?pending=pending-1&token=token-1",
		);

		expect(await screen.findByLabelText("Email")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Confirm and sign in" }),
		).not.toBeInTheDocument();
	});

	it("mails a link for a valid address only", async () => {
		renderPage("/app/external-auth/confirm-email?pending=pending-1");

		const email = await screen.findByLabelText("Email");
		const submit = screen.getByRole("button", {
			name: "Send confirmation link",
		});
		fireEvent.change(email, { target: { value: "not-an-email" } });
		fireEvent.click(submit);
		expect(externalAuthServiceMock.requestMailStep).not.toHaveBeenCalled();

		fireEvent.change(email, { target: { value: " alex@example.com " } });
		fireEvent.click(submit);

		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(toastMock.success).toHaveBeenCalledWith(
			"Confirmation mail sent. Open the mailed link in this browser.",
		);
		expect(externalAuthServiceMock.requestMailStep).toHaveBeenCalledWith({
			pending: "pending-1",
			email: "alex@example.com",
		});
	});

	it("signs in with the mailed link and returns to the start's page", async () => {
		externalAuthServiceMock.confirmMailStep.mockResolvedValue({
			expires_in: 3600,
			return_path: "/app/account/wardrobe",
			status: "authenticated",
		});
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		expect(await screen.findByText("wardrobe route")).toBeInTheDocument();
		expect(externalAuthServiceMock.confirmMailStep).toHaveBeenCalledWith({
			pending: "pending-1",
			token: "token-1",
		});
		expect(useAuthStore.getState().isAuthenticated).toBe(true);
	});

	it("returns to a texture library page with a full document load", async () => {
		externalAuthServiceMock.confirmMailStep.mockResolvedValue({
			expires_in: 3600,
			return_path: "/textures/21",
			status: "authenticated",
		});
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		await waitFor(() =>
			expect(landingMock.goToLandingPage).toHaveBeenCalledWith("/textures/21"),
		);
	});

	it("never follows a return path outside the app", async () => {
		externalAuthServiceMock.confirmMailStep.mockResolvedValue({
			expires_in: 3600,
			return_path: "https://elsewhere.example/",
			status: "authenticated",
		});
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		expect(await screen.findByText("account route")).toBeInTheDocument();
	});

	it("goes to the password change a signed-in session is held to", async () => {
		externalAuthServiceMock.confirmMailStep.mockResolvedValue({
			expires_in: 3600,
			return_path: "/app/account/wardrobe",
			status: "password_change_required",
		});
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		expect(
			await screen.findByText("password change route"),
		).toBeInTheDocument();
	});

	it("sends the owner of a taken address to the link page", async () => {
		externalAuthServiceMock.confirmMailStep.mockResolvedValue({
			expires_in: null,
			return_path: null,
			status: "sign_in_to_link",
		});
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		expect(await screen.findByText("link route")).toBeInTheDocument();
		expect(screen.getByTestId("location")).toHaveTextContent(
			"/app/external-auth/link?pending=pending-1",
		);
		expect(useAuthStore.getState().isAuthenticated).toBe(false);
		expect(authServiceMock.me).not.toHaveBeenCalled();
	});

	it("asks to paste the link where the sign-in started", async () => {
		externalAuthServiceMock.confirmMailStep.mockResolvedValue({
			expires_in: null,
			return_path: null,
			status: "paste_in_starting_window",
		});
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		expect(
			await screen.findByRole("heading", {
				name: "Open the link where you started",
			}),
		).not.toHaveClass("sr-only");
		expect(useAuthStore.getState().isAuthenticated).toBe(false);
	});

	it("asks to start again when the sign-in is gone", async () => {
		externalAuthServiceMock.confirmMailStep.mockRejectedValue(
			new ApiError("external_auth.state_expired", "start again"),
		);
		renderPage(
			"/app/external-auth/confirm-email#token=token-1&pending=pending-1",
		);

		fireEvent.click(
			await screen.findByRole("button", { name: "Confirm and sign in" }),
		);

		expect(
			await screen.findByText("Start the sign-in again"),
		).toBeInTheDocument();
		await waitFor(() => expect(toastMock.error).not.toHaveBeenCalled());
	});
});
