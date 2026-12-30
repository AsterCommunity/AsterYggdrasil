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
	login: vi.fn(),
	me: vi.fn(),
	setup: vi.fn(),
	startPasskeyLogin: vi.fn(),
}));

const externalAuthServiceMock = vi.hoisted(() => ({
	listPublic: vi.fn(),
	startAuthAlias: vi.fn(),
}));

const landingMock = vi.hoisted(() => ({
	goToLandingPage: vi.fn(),
}));

vi.mock("@/lib/landing", () => landingMock);

const webAuthnMock = vi.hoisted(() => {
	class WebAuthnUnsupportedError extends Error {
		constructor() {
			super("WebAuthn is not supported by this browser");
			this.name = "WebAuthnUnsupportedError";
		}
	}

	class WebAuthnCancelledError extends Error {
		constructor(message = "WebAuthn ceremony was cancelled") {
			super(message);
			this.name = "WebAuthnCancelledError";
		}
	}

	return {
		getPasskeyCredential: vi.fn(),
		isWebAuthnSupported: vi.fn(),
		WebAuthnCancelledError,
		WebAuthnUnsupportedError,
	};
});

vi.mock("@/lib/webauthn", () => webAuthnMock);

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

vi.mock("@/hooks/useApiError", () => ({
	getApiErrorMessage: (error: { code: string }) => `message:${error.code}`,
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
	email_change_pending: false,
	email_standing: "proven",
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
		authServiceMock.me.mockResolvedValue(user);
		externalAuthServiceMock.listPublic.mockResolvedValue([]);
		externalAuthServiceMock.startAuthAlias.mockResolvedValue({
			authorization_url: "https://example.com/oauth",
		});
		webAuthnMock.isWebAuthnSupported.mockReturnValue(false);
		webAuthnMock.getPasskeyCredential.mockResolvedValue({ id: "credential-1" });
		authServiceMock.startPasskeyLogin.mockResolvedValue({
			flow_id: "flow-passkey",
			public_key: { publicKey: { challenge: "challenge" } },
		});
	});

	it("signs in with a passkey without sending the form identifier", async () => {
		webAuthnMock.isWebAuthnSupported.mockReturnValue(true);
		renderLoginPage();

		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "someone-else@example.com" },
		});
		fireEvent.click(screen.getByRole("button", { name: "login.tabPasskey" }));
		fireEvent.click(screen.getByRole("button", { name: "login.passkeyLogin" }));

		await waitFor(() =>
			expect(authServiceMock.finishPasskeyLogin).toHaveBeenCalledWith(
				"flow-passkey",
				{ id: "credential-1" },
			),
		);
		expect(authServiceMock.startPasskeyLogin).toHaveBeenCalledWith({});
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

	async function signInWithPassword() {
		fireEvent.change(await screen.findByLabelText("login.identifier"), {
			target: { value: "alex" },
		});
		fireEvent.change(screen.getByLabelText("login.password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "nav.login" }));
		await waitFor(() => expect(authServiceMock.login).toHaveBeenCalled());
	}

	// The app does not know the landing mode: a library page is left to the
	// server with a full document load, never rendered by the app's router.
	it("returns a sign-in to a texture library page with a full document load", async () => {
		const next = `/app/login?next=${encodeURIComponent("/textures/21")}`;
		renderLoginPage(next);

		await signInWithPassword();

		await waitFor(() =>
			expect(landingMock.goToLandingPage).toHaveBeenCalledWith("/textures/21"),
		);
		expect(screen.getByTestId("location")).toHaveTextContent(next);
	});

	it("returns a sign-in to an app path through the app's router", async () => {
		renderLoginPage(
			`/app/login?next=${encodeURIComponent("/app/account/wardrobe")}`,
		);

		await signInWithPassword();

		await waitFor(() =>
			expect(screen.getByTestId("location")).toHaveTextContent(
				"/app/account/wardrobe",
			),
		);
		expect(landingMock.goToLandingPage).not.toHaveBeenCalled();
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

	it("localizes other sign-in refusals through the shared error formatter", async () => {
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
			expect(toastMock.error).toHaveBeenCalledWith(
				"message:auth.credentials_failed",
			),
		);
	});

	it("links to the password reset only when the site sends mail", async () => {
		renderLoginPage();
		expect(
			await screen.findByRole("link", { name: "login.forgotPassword" }),
		).toBeInTheDocument();
	});

	it("hides the password reset link when the site sends no mail", async () => {
		useFrontendConfigStore.setState({ mailLinksAvailable: false });
		renderLoginPage();

		expect(await screen.findByLabelText("login.password")).toBeInTheDocument();
		expect(
			screen.queryByRole("link", { name: "login.forgotPassword" }),
		).not.toBeInTheDocument();
	});

	it.each([
		[
			"/app/login?external_auth=error&code=external_auth.state_expired",
			"message:external_auth.state_expired",
		],
		[
			"/app/login?external_auth=error&code=mail.not_configured",
			"message:mail.not_configured",
		],
		[
			"/app/login?external_auth=error&code=%3Cnot%20a%20code%3E",
			"login.externalAuthFailed",
		],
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

	it("switches login tabs without losing the password form", async () => {
		renderLoginPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "login.tabExternal" }),
		);
		expect(
			await screen.findByText("login.noExternalProviders"),
		).toBeInTheDocument();
		expect(screen.queryByLabelText("login.password")).not.toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "login.tabAccount" }));
		expect(
			await screen.findByLabelText("login.identifier"),
		).toBeInTheDocument();
		expect(screen.getByLabelText("login.password")).toBeInTheDocument();
	});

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
	it("reports validation errors when the login form is submitted empty", async () => {
		renderLoginPage();

		const identifier = await screen.findByLabelText("login.identifier");
		fireEvent.submit(identifier.closest("form") as HTMLFormElement);

		expect(toastMock.error).toHaveBeenCalledWith("login.validationFailed");
		expect(
			screen.getByText("login.validationIdentifierRequired"),
		).toBeInTheDocument();
		expect(
			screen.getByText("login.validationPasswordRequired"),
		).toBeInTheDocument();
	});

	it("starts an external login and resets loading when the request fails", async () => {
		externalAuthServiceMock.listPublic.mockResolvedValue([
			{ display_name: "GitHub", kind: "github", key: "github-main" },
		]);
		externalAuthServiceMock.startAuthAlias.mockRejectedValue(
			new ApiError("external_auth.disabled", "disabled"),
		);
		renderLoginPage("/app/login?next=%2Fapp%2Faccount%2Fwardrobe");

		fireEvent.click(
			await screen.findByRole("button", { name: "login.tabExternal" }),
		);
		const providerButton = await screen.findByRole("button", {
			name: "login.externalLogin",
		});
		fireEvent.click(providerButton);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"message:external_auth.disabled",
			),
		);
		expect(externalAuthServiceMock.startAuthAlias).toHaveBeenCalledWith(
			"github",
			"github-main",
			{ return_path: "/app/account/wardrobe" },
		);
		await waitFor(() => expect(providerButton).toBeEnabled());
	});

	it("explains and disables passkey login when the browser does not support it", async () => {
		renderLoginPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "login.tabPasskey" }),
		);

		expect(screen.getByText("login.passkeysUnsupported")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "login.passkeyLogin" }),
		).toBeDisabled();
		expect(authServiceMock.startPasskeyLogin).not.toHaveBeenCalled();
	});

	it("reports a cancelled passkey ceremony and allows another attempt", async () => {
		webAuthnMock.isWebAuthnSupported.mockReturnValue(true);
		webAuthnMock.getPasskeyCredential.mockRejectedValue(
			new webAuthnMock.WebAuthnCancelledError(),
		);
		renderLoginPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "login.tabPasskey" }),
		);
		const continueButton = await screen.findByRole("button", {
			name: "login.passkeyLogin",
		});
		fireEvent.click(continueButton);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("login.passkeyCancelled"),
		);
		expect(authServiceMock.finishPasskeyLogin).not.toHaveBeenCalled();
		await waitFor(() => expect(continueButton).toBeEnabled());
	});

	it("reports an unsupported passkey error and a generic passkey refusal", async () => {
		webAuthnMock.isWebAuthnSupported.mockReturnValue(true);
		webAuthnMock.getPasskeyCredential.mockRejectedValueOnce(
			new webAuthnMock.WebAuthnUnsupportedError(),
		);
		const { unmount } = renderLoginPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "login.tabPasskey" }),
		);
		fireEvent.click(
			await screen.findByRole("button", { name: "login.passkeyLogin" }),
		);
		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith("login.passkeyUnsupported"),
		);
		unmount();

		toastMock.error.mockReset();
		webAuthnMock.getPasskeyCredential.mockRejectedValueOnce(
			new ApiError("auth.credentials_failed", "invalid"),
		);
		renderLoginPage();

		fireEvent.click(
			await screen.findByRole("button", { name: "login.tabPasskey" }),
		);
		fireEvent.click(
			await screen.findByRole("button", { name: "login.passkeyLogin" }),
		);
		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"message:auth.credentials_failed",
			),
		);
	});
});
