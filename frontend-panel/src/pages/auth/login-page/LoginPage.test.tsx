import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import LoginPage from "@/pages/LoginPage";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { AuthUserInfo } from "@/types/api";

const authServiceMock = vi.hoisted(() => ({
	check: vi.fn(),
	finishPasskeyLogin: vi.fn(),
	linkExternalAuthWithPassword: vi.fn(),
	login: vi.fn(),
	me: vi.fn(),
	setup: vi.fn(),
	startExternalAuthEmailVerification: vi.fn(),
	startPasskeyLogin: vi.fn(),
}));

const externalAuthServiceMock = vi.hoisted(() => ({
	listPublic: vi.fn(),
	startAuthAlias: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const translationMock = vi.hoisted(() => ({
	i18n: {
		changeLanguage: vi.fn(),
		language: "en-US",
	},
	t: (key: string) => key,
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

vi.mock("react-i18next", () => ({
	initReactI18next: {
		init: vi.fn(),
		type: "3rdParty",
	},
	useTranslation: () => translationMock,
}));

const user: AuthUserInfo = {
	id: 7,
	username: "alex",
	email: "alex@example.com",
	email_verified: true,
	must_change_password: false,
	role: "user",
	status: "active",
	profile: {
		display_name: null,
		avatar: {
			source: "none",
			url_512: null,
			url_1024: null,
			version: 0,
		},
	},
};

function renderLoginPage(initialEntry = "/app/login") {
	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<LocationProbe />
			<LoginPage />
		</MemoryRouter>,
	);
}

function LocationProbe() {
	const location = useLocation();
	return (
		<output data-testid="location">
			{location.pathname}
			{location.search}
		</output>
	);
}

describe("LoginPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.getState().clear();
		useFrontendConfigStore.getState().invalidate();
		authServiceMock.check.mockResolvedValue({ initialized: true });
		authServiceMock.login.mockResolvedValue({
			expires_in: 3600,
			status: "authenticated",
		});
		authServiceMock.setup.mockResolvedValue({
			expires_in: 3600,
			status: "authenticated",
		});
		authServiceMock.finishPasskeyLogin.mockResolvedValue({
			expires_in: 3600,
			status: "authenticated",
		});
		authServiceMock.startExternalAuthEmailVerification.mockResolvedValue({
			message: "ok",
		});
		authServiceMock.linkExternalAuthWithPassword.mockResolvedValue({
			expires_in: 3600,
			flow_token: null,
			return_path: "/app/account",
			status: "authenticated",
		});
		authServiceMock.me.mockResolvedValue(user);
		externalAuthServiceMock.listPublic.mockResolvedValue([]);
		externalAuthServiceMock.startAuthAlias.mockResolvedValue({
			authorization_url: "https://example.com/oauth",
		});
	});

	it("shows a welcome toast after password login succeeds", async () => {
		renderLoginPage();

		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "nav.login" }));

		await waitFor(() =>
			expect(authServiceMock.login).toHaveBeenCalledWith({
				identifier: "alex",
				password: "secret-password",
			}),
		);
		expect(toastMock.success).toHaveBeenCalledWith("login.loginSuccess");
	});

	it("points a sign-in refused for a pending access review to the reset's session", async () => {
		authServiceMock.login.mockRejectedValue(
			new ApiError("auth.access_review_pending", "an access review is pending"),
		);
		renderLoginPage();

		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "nav.login" }));

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"errors.auth_access_review_pending",
			),
		);
		expect(toastMock.success).not.toHaveBeenCalled();
	});

	it("keeps the server's message for other sign-in refusals", async () => {
		authServiceMock.login.mockRejectedValue(
			new ApiError("auth.credentials_failed", "invalid credentials"),
		);
		renderLoginPage();

		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "nav.login" }));

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("invalid credentials"),
		);
	});

	it("links to the password reset only when the site sends mail", async () => {
		renderLoginPage();
		expect(
			await screen.findByRole("link", { name: "login.forgotPassword" }),
		).toBeInTheDocument();
	});

	it("hides the password reset link when the site sends no mail", async () => {
		useFrontendConfigStore.setState({ mailDeliveryConfigured: false });
		renderLoginPage();

		expect(await screen.findByLabelText("login.password")).toBeInTheDocument();
		expect(
			screen.queryByRole("link", { name: "login.forgotPassword" }),
		).not.toBeInTheDocument();
	});

	it("opens external auth recovery from callback query and clears callback params", async () => {
		renderLoginPage(
			"/app/login?external_auth=email_required&flow=flow-1&return_path=%2Fapp%2Faccount%2Fwardrobe&kept=1",
		);

		expect(
			await screen.findByText("login.externalAuthRecoveryTitle"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("tab", { name: "login.externalAuthPasswordTab" }),
		).toBeInTheDocument();
		expect(
			screen.getByRole("tab", { name: "login.externalAuthEmailTab" }),
		).toBeInTheDocument();
		expect(screen.getByLabelText("login.identifier")).toHaveValue("");
		await waitFor(() =>
			expect(screen.getByTestId("location")).toHaveTextContent(
				"/app/login?kept=1",
			),
		);
	});

	it("links an external auth flow to an existing account with password", async () => {
		renderLoginPage(
			"/app/login?external_auth=email_required&flow=flow-1&return_path=%2Fapp%2Faccount%2Fwardrobe",
		);

		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "  alex  " },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(
			screen.getByRole("button", {
				name: "login.externalAuthPasswordSubmit",
			}),
		);

		await waitFor(() =>
			expect(authServiceMock.linkExternalAuthWithPassword).toHaveBeenCalledWith(
				{
					flow_token: "flow-1",
					identifier: "alex",
					password: "secret-password",
				},
			),
		);
		expect(toastMock.success).not.toHaveBeenCalledWith(
			"login.externalAuthPasswordLinked",
		);
		await waitFor(() =>
			expect(screen.getByTestId("location")).toHaveTextContent(
				"/app/account/wardrobe?auth_redirect=external_auth_linked",
			),
		);
	});

	it("does not submit external auth password linking until required fields are present", async () => {
		renderLoginPage("/app/login?external_auth=email_required&flow=flow-1");

		const submitButton = await screen.findByRole("button", {
			name: "login.externalAuthPasswordSubmit",
		});
		expect(submitButton).toBeDisabled();

		fireEvent.change(screen.getByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		expect(submitButton).toBeDisabled();
		expect(authServiceMock.linkExternalAuthWithPassword).not.toHaveBeenCalled();

		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		expect(submitButton).not.toBeDisabled();
	});

	it("sends password-change-required external auth links to force password change", async () => {
		authServiceMock.linkExternalAuthWithPassword.mockResolvedValue({
			expires_in: null,
			flow_token: null,
			return_path: "/app/account",
			status: "password_change_required",
		});
		renderLoginPage(
			"/app/login?external_auth=email_required&flow=flow-1&return_path=%2Fapp%2Faccount",
		);

		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(
			screen.getByRole("button", {
				name: "login.externalAuthPasswordSubmit",
			}),
		);

		await waitFor(() =>
			expect(screen.getByTestId("location")).toHaveTextContent(
				"/app/force-password-change?auth_redirect=external_auth_linked",
			),
		);
	});

	it("validates and requests external auth email verification", async () => {
		renderLoginPage("/app/login?external_auth=email_required&flow=flow-1");

		fireEvent.click(
			await screen.findByRole("tab", { name: "login.externalAuthEmailTab" }),
		);
		const emailInput = screen.getByLabelText("login.email");
		const submitButton = screen.getByRole("button", {
			name: "login.externalAuthEmailSubmit",
		});

		expect(submitButton).toBeDisabled();
		fireEvent.change(emailInput, { target: { value: "not-an-email" } });
		expect(
			screen.getByText("login.validationEmailInvalid"),
		).toBeInTheDocument();
		expect(submitButton).toBeDisabled();

		fireEvent.change(emailInput, { target: { value: " alex@example.com " } });
		expect(
			screen.queryByText("login.validationEmailInvalid"),
		).not.toBeInTheDocument();
		expect(submitButton).not.toBeDisabled();
		fireEvent.click(submitButton);

		await waitFor(() =>
			expect(
				authServiceMock.startExternalAuthEmailVerification,
			).toHaveBeenCalledWith({
				email: "alex@example.com",
				flow_token: "flow-1",
			}),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"login.externalAuthEmailSentToast",
		);
		expect(
			await screen.findByText("login.externalAuthEmailSentTitle"),
		).toBeInTheDocument();
	});

	it.each([
		[
			"/app/login?external_auth=email_verification_missing",
			"login.externalAuthEmailMissing",
		],
		[
			"/app/login?external_auth=email_verification_invalid",
			"login.externalAuthEmailInvalid",
		],
		[
			"/app/login?external_auth=email_verification_expired",
			"login.externalAuthEmailExpired",
		],
		["/app/login?external_auth=error&message=provider%20down", "provider down"],
		["/app/login?external_auth=error", "login.externalAuthFailed"],
	] as const)(
		"shows external auth callback error for %s",
		async (entry, message) => {
			renderLoginPage(entry);

			await waitFor(() =>
				expect(toastMock.error).toHaveBeenCalledWith(message),
			);
			await waitFor(() =>
				expect(screen.getByTestId("location")).toHaveTextContent("/app/login"),
			);
		},
	);

	it("disables password login until required fields are valid", async () => {
		renderLoginPage();

		const submitButton = await screen.findByRole("button", {
			name: "nav.login",
		});
		expect(submitButton).toBeDisabled();

		fireEvent.change(screen.getByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		expect(submitButton).not.toBeDisabled();
	});

	it("links the login form to password reset", async () => {
		renderLoginPage();

		expect(
			await screen.findByRole("link", { name: "login.forgotPassword" }),
		).toHaveAttribute("href", "/app/reset-password");
	});

	it("shows the password reset toast after the reset page returns", async () => {
		renderLoginPage("/app/login?password_reset=success");

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith(
				"login.passwordResetSuccess",
			),
		);
	});

	it("ignores the retired contact verification redirect", async () => {
		renderLoginPage("/app/login?contact_verification=register-activated");

		expect(
			await screen.findByRole("link", { name: "login.forgotPassword" }),
		).toBeInTheDocument();
		expect(toastMock.success).not.toHaveBeenCalled();
		expect(toastMock.error).not.toHaveBeenCalled();
	});

	it("preserves caret position when editing login fields in the middle", async () => {
		renderLoginPage();

		const identifierInput = (await screen.findByLabelText(
			"login.identifier",
		)) as HTMLInputElement;
		fireEvent.change(identifierInput, {
			target: { value: "esap" },
		});
		identifierInput.focus();
		identifierInput.setSelectionRange(2, 2);
		fireEvent.change(identifierInput, {
			target: { selectionEnd: 3, selectionStart: 3, value: "esXap" },
		});

		await waitFor(() => {
			expect(identifierInput).toHaveValue("esXap");
			expect(identifierInput.selectionStart).toBe(3);
			expect(identifierInput.selectionEnd).toBe(3);
		});

		const passwordInput = screen.getByLabelText(
			"login.password",
		) as HTMLInputElement;
		fireEvent.change(passwordInput, {
			target: { value: "secret-password" },
		});
		passwordInput.focus();
		passwordInput.setSelectionRange(6, 6);
		fireEvent.change(passwordInput, {
			target: { selectionEnd: 7, selectionStart: 7, value: "secretX-password" },
		});

		await waitFor(() => {
			expect(passwordInput).toHaveValue("secretX-password");
			expect(passwordInput.selectionStart).toBe(7);
			expect(passwordInput.selectionEnd).toBe(7);
		});
	});
});
