import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import AccountSettingsPage from "@/pages/account/AccountSettingsPage";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { setRecentSignIn } from "@/test/authState";
import { createAuthUser } from "@/test/fixtures";
import type {
	AuthSessionPage,
	AuthUserInfo,
	ExternalAuthLinkPage,
} from "@/types/api";

const authServiceMock = vi.hoisted(() => ({
	cancelEmailChange: vi.fn(),
	me: vi.fn(),
	requestEmailChange: vi.fn(),
	resendEmailChange: vi.fn(),
	reverify: vi.fn(),
	revokeOtherSessions: vi.fn(),
	revokeSession: vi.fn(),
	sessions: vi.fn(),
	sessionsPage: vi.fn(),
	setAvatarSource: vi.fn(),
	updateProfile: vi.fn(),
	uploadAvatar: vi.fn(),
}));

const externalAuthServiceMock = vi.hoisted(() => ({
	deleteLink: vi.fn(),
	listLinksPage: vi.fn(),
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

vi.mock("@/components/settings/SecurityPasskeysSection", () => ({
	SecurityPasskeysSection: () => <div data-testid="passkeys-section" />,
}));

vi.mock("@/components/settings/AvatarCropDialog", () => ({
	AvatarCropDialog: ({
		file,
		onConfirm,
		open,
	}: {
		file: File | null;
		onConfirm: (file: File) => Promise<boolean>;
		open: boolean;
	}) =>
		open ? (
			<button
				type="button"
				onClick={() =>
					void onConfirm(
						file ??
							new File(["cropped"], "cropped.webp", { type: "image/webp" }),
					)
				}
			>
				mock-crop-confirm
			</button>
		) : null,
}));

const baseUser: AuthUserInfo = createAuthUser();

const emptyAuthSessionPage: AuthSessionPage = {
	items: [],
	limit: 50,
	total: 0,
};

const emptyExternalAuthLinkPage: ExternalAuthLinkPage = {
	items: [],
	limit: 20,
	total: 0,
};

function renderPage(
	user: AuthUserInfo = baseUser,
	initialEntry = "/app/account/settings",
) {
	useAuthStore.setState({
		user,
		checking: false,
		error: null,
		expiresAt: Date.now() + 60_000,
		isAuthStale: false,
		isAuthenticated: true,
		isAdmin: false,
	});

	return render(
		<MemoryRouter initialEntries={[initialEntry]}>
			<AccountSettingsPage />
		</MemoryRouter>,
	);
}

describe("AccountSettingsPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		setRecentSignIn();
		useAuthStore.getState().clear();
		useFrontendConfigStore.setState({ mailLinksAvailable: true });
		authServiceMock.me.mockResolvedValue(baseUser);
		authServiceMock.requestEmailChange.mockResolvedValue("sent");
		authServiceMock.resendEmailChange.mockResolvedValue("sent");
		authServiceMock.cancelEmailChange.mockResolvedValue({
			message: "No email change is pending",
		});
		authServiceMock.revokeOtherSessions.mockResolvedValue({ removed: 0 });
		authServiceMock.revokeSession.mockResolvedValue(undefined);
		authServiceMock.sessions.mockResolvedValue([]);
		authServiceMock.sessionsPage.mockResolvedValue(emptyAuthSessionPage);
		authServiceMock.updateProfile.mockResolvedValue(baseUser.profile);
		authServiceMock.setAvatarSource.mockResolvedValue(baseUser.profile);
		authServiceMock.uploadAvatar.mockResolvedValue(baseUser.profile);
		externalAuthServiceMock.deleteLink.mockResolvedValue(undefined);
		externalAuthServiceMock.listLinksPage.mockResolvedValue(
			emptyExternalAuthLinkPage,
		);
	});

	it("saves display name changes into the shared auth state", async () => {
		const nextProfile = {
			...baseUser.profile,
			display_name: "Aster",
		};
		authServiceMock.updateProfile.mockResolvedValue(nextProfile);
		renderPage();

		fireEvent.change(screen.getByRole("textbox", { name: "Display name" }), {
			target: { value: "Aster" },
		});
		fireEvent.click(screen.getByRole("button", { name: /Save/ }));

		await waitFor(() =>
			expect(authServiceMock.updateProfile).toHaveBeenCalledWith({
				display_name: "Aster",
			}),
		);
		expect(authServiceMock.me).not.toHaveBeenCalled();
		expect(useAuthStore.getState().user?.profile).toEqual(nextProfile);
		expect(toastMock.success).toHaveBeenCalledWith("Profile saved");
	});

	it("switches to Gravatar through the avatar source endpoint", async () => {
		const nextProfile = {
			...baseUser.profile,
			avatar: {
				source: "gravatar",
				url_512: "https://www.gravatar.com/avatar/hash?s=512",
				url_1024: "https://www.gravatar.com/avatar/hash?s=1024",
				version: 1,
			},
		} as const;
		authServiceMock.setAvatarSource.mockResolvedValue(nextProfile);
		renderPage();

		fireEvent.click(
			screen.getByRole("button", {
				name: /Use Gravatar/,
			}),
		);

		await waitFor(() =>
			expect(authServiceMock.setAvatarSource).toHaveBeenCalledWith({
				source: "gravatar",
			}),
		);
		expect(authServiceMock.me).not.toHaveBeenCalled();
		expect(useAuthStore.getState().user?.profile).toEqual(nextProfile);
		expect(toastMock.success).toHaveBeenCalledWith("Avatar source updated");
	});

	it("uploads the cropped avatar file selected by the hidden file input", async () => {
		const nextProfile = {
			...baseUser.profile,
			avatar: {
				source: "upload",
				url_512: "/auth/profile/avatar/512?v=2",
				url_1024: "/auth/profile/avatar/1024?v=2",
				version: 2,
			},
		} as const;
		authServiceMock.uploadAvatar.mockResolvedValue(nextProfile);
		const { container } = renderPage();
		const input = container.querySelector(
			'input[type="file"]',
		) as HTMLInputElement;
		const file = new File(["raw"], "raw.png", { type: "image/png" });

		fireEvent.change(input, { target: { files: [file] } });
		fireEvent.click(screen.getByRole("button", { name: "mock-crop-confirm" }));

		await waitFor(() =>
			expect(authServiceMock.uploadAvatar).toHaveBeenCalledWith(file),
		);
		expect(authServiceMock.me).not.toHaveBeenCalled();
		expect(useAuthStore.getState().user?.profile).toEqual(nextProfile);
		expect(toastMock.success).toHaveBeenCalledWith("Avatar updated");
	});

	it("renders login devices inline in the security section", async () => {
		renderPage();

		expect(
			screen.getByRole("heading", { name: "Login devices" }),
		).toBeInTheDocument();
		expect(await screen.findByText("No browser sessions")).toBeInTheDocument();
	});

	it("requests an email change and shows where the link went", async () => {
		renderPage();

		fireEvent.change(screen.getByRole("textbox", { name: "New email" }), {
			target: { value: "  next@example.com  " },
		});
		fireEvent.click(screen.getByRole("button", { name: "Send confirmation" }));

		await waitFor(() =>
			expect(authServiceMock.requestEmailChange).toHaveBeenCalledWith({
				new_email: "next@example.com",
			}),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"Confirmation email sent. Check the new inbox.",
		);
		expect(
			await screen.findByText(
				/A confirmation link was sent to next@example.com/,
			),
		).toBeInTheDocument();
		// The address does not change until the link is confirmed.
		expect(authServiceMock.me).not.toHaveBeenCalled();
		expect(useAuthStore.getState().user?.email).toBe(baseUser.email);
	});

	it("confirms a session too old to change the email and sends the link", async () => {
		authServiceMock.requestEmailChange.mockRejectedValueOnce(
			new ApiError("auth.recent_sign_in_required", "confirm it's you"),
		);
		authServiceMock.reverify.mockResolvedValue(undefined);
		renderPage();

		fireEvent.change(screen.getByRole("textbox", { name: "New email" }), {
			target: { value: "next@example.com" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Send confirmation" }));
		await screen.findByRole("dialog", { name: "Confirm it's you" });
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith(
				"Confirmation email sent. Check the new inbox.",
			),
		);
		expect(authServiceMock.reverify).toHaveBeenCalledWith("secret-password");
		expect(authServiceMock.requestEmailChange).toHaveBeenCalledTimes(2);
	});

	it("says so when the address is already the account's own", async () => {
		authServiceMock.requestEmailChange.mockResolvedValueOnce("same_address");
		renderPage();

		fireEvent.change(screen.getByRole("textbox", { name: "New email" }), {
			target: { value: "ALEX@example.org" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Send confirmation" }));

		await waitFor(() =>
			expect(toastMock.info).toHaveBeenCalledWith(
				"That is already your confirmed address.",
			),
		);
		expect(toastMock.success).not.toHaveBeenCalled();
	});

	it("blocks email change submission for invalid and current emails", async () => {
		renderPage();

		const input = screen.getByRole("textbox", { name: "New email" });
		const submit = screen.getByRole("button", { name: "Send confirmation" });

		expect(submit).toBeDisabled();
		fireEvent.change(input, { target: { value: "bad-email" } });
		expect(submit).toBeDisabled();

		fireEvent.change(input, { target: { value: "alex@example.com" } });
		expect(submit).toBeDisabled();

		fireEvent.change(input, { target: { value: "next@example.com" } });
		expect(submit).not.toBeDisabled();
		expect(authServiceMock.requestEmailChange).not.toHaveBeenCalled();
	});

	it("resends a pending email change confirmation", async () => {
		renderPage();

		fireEvent.click(
			screen.getByRole("button", { name: "Resend confirmation" }),
		);

		await waitFor(() =>
			expect(authServiceMock.resendEmailChange).toHaveBeenCalledTimes(1),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"Confirmation email resent.",
		);
	});

	it("offers no email change when the site sends no mail", () => {
		useFrontendConfigStore.setState({ mailLinksAvailable: false });
		renderPage();

		expect(
			screen.getByText(
				"This site does not send mail, so the address can't be changed here: the new address has to be confirmed by mail. Ask an administrator to change it.",
			),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("textbox", { name: "New email" }),
		).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Resend confirmation" }),
		).not.toBeInTheDocument();
		// Cancelling a change started earlier mails nothing: it stays.
		expect(
			screen.getByRole("button", { name: "Cancel change" }),
		).toBeInTheDocument();
	});

	it("cancels a pending email change", async () => {
		renderPage();

		fireEvent.click(screen.getByRole("button", { name: "Cancel change" }));

		await waitFor(() =>
			expect(authServiceMock.cancelEmailChange).toHaveBeenCalledTimes(1),
		);
		expect(toastMock.success).toHaveBeenCalledWith(
			"No email change is pending.",
		);
	});

	it("renders the personal settings page with account details and session entry", () => {
		renderPage();

		expect(
			screen.getByRole("heading", {
				level: 1,
				name: "Personal settings",
			}),
		).toBeInTheDocument();
		expect(screen.getAllByText("alex").length).toBeGreaterThan(0);
		expect(screen.getAllByText("alex@example.com").length).toBeGreaterThan(0);
		expect(
			screen.getByRole("heading", { name: "Login devices" }),
		).toBeInTheDocument();
	});
});
