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
	AccountUserBanInfo,
	AuthSessionPage,
	AuthUserInfo,
	ExternalAuthLinkPage,
} from "@/types/api";

const accountServiceMock = vi.hoisted(() => ({
	listBans: vi.fn(),
}));

const authServiceMock = vi.hoisted(() => ({
	cancelEmailChange: vi.fn(),
	listPasskeysPage: vi.fn(),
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

vi.mock("@/services/accountService", () => ({
	accountService: accountServiceMock,
}));

vi.mock("@/services/permissionService", () => ({
	permissionService: {
		list: vi.fn().mockImplementation(async () => {
			const { REGISTRY_PERMISSIONS } = await import("@/test/permissions");
			return { permissions: REGISTRY_PERMISSIONS };
		}),
		localizations: vi.fn().mockImplementation(async (locale: string) => {
			const { permissionLocalizationBundle } = await import(
				"@/test/permissions"
			);
			return permissionLocalizationBundle(locale);
		}),
	},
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
const pendingUser: AuthUserInfo = { ...baseUser, email_change_pending: true };
const assumedUser: AuthUserInfo = { ...baseUser, email_standing: "assumed" };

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
	initialEntry = "/app/account/settings#security",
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
		authServiceMock.listPasskeysPage.mockResolvedValue({
			items: [],
			limit: 1,
			next_cursor: null,
			total: 0,
		});
		authServiceMock.requestEmailChange.mockResolvedValue("sent");
		authServiceMock.resendEmailChange.mockResolvedValue("sent");
		authServiceMock.cancelEmailChange.mockResolvedValue({ cancelled: true });
		authServiceMock.revokeOtherSessions.mockResolvedValue({ removed: 0 });
		authServiceMock.revokeSession.mockResolvedValue(undefined);
		authServiceMock.sessions.mockResolvedValue([]);
		authServiceMock.sessionsPage.mockResolvedValue(emptyAuthSessionPage);
		authServiceMock.updateProfile.mockResolvedValue(baseUser.profile);
		authServiceMock.setAvatarSource.mockResolvedValue(baseUser.profile);
		authServiceMock.uploadAvatar.mockResolvedValue(baseUser.profile);
		accountServiceMock.listBans.mockResolvedValue({
			items: [],
			limit: 8,
			next_cursor: null,
			total: 0,
		});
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
		renderPage(baseUser, "/app/account/settings#profile");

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
		renderPage(baseUser, "/app/account/settings#profile");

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
		const { container } = renderPage(baseUser, "/app/account/settings#profile");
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

	it("renders login devices on the sessions tab", async () => {
		renderPage(baseUser, "/app/account/settings#sessions");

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
		renderPage(pendingUser);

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
		renderPage(pendingUser);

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
		renderPage(pendingUser);

		fireEvent.click(screen.getByRole("button", { name: "Cancel change" }));

		await waitFor(() =>
			expect(authServiceMock.cancelEmailChange).toHaveBeenCalledTimes(1),
		);
		expect(toastMock.success).toHaveBeenCalledWith("Email change cancelled.");
		expect(authServiceMock.me).toHaveBeenCalled();
	});

	it("says so when a cancel found nothing pending any more", async () => {
		authServiceMock.cancelEmailChange.mockResolvedValueOnce({
			cancelled: false,
		});
		renderPage(pendingUser);

		fireEvent.click(screen.getByRole("button", { name: "Cancel change" }));

		await waitFor(() =>
			expect(toastMock.info).toHaveBeenCalledWith(
				"No email change is pending.",
			),
		);
		expect(toastMock.success).not.toHaveBeenCalled();
	});

	it("names a resend without a pending change", async () => {
		authServiceMock.resendEmailChange.mockRejectedValueOnce(
			new ApiError(
				"auth.email_change_not_pending",
				"no email change is pending",
			),
		);
		renderPage(pendingUser);

		fireEvent.click(
			screen.getByRole("button", { name: "Resend confirmation" }),
		);

		await waitFor(() =>
			expect(toastMock.error).toHaveBeenCalledWith(
				"No email change is pending.",
			),
		);
	});

	it("offers resend and cancel only while a change is pending", () => {
		renderPage();

		expect(
			screen.queryByRole("button", { name: "Resend confirmation" }),
		).not.toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Cancel change" }),
		).not.toBeInTheDocument();
	});

	it.each([
		["proven", "Verified"],
		["assumed", "Assumed"],
		["unchecked", "Unchecked"],
	] as const)("shows a %s address as %s", (standing, label) => {
		renderPage({ ...baseUser, email_standing: standing });

		expect(screen.getAllByText(label).length).toBeGreaterThan(0);
	});

	it("offers to verify the current address only while it is not proven and mail goes out", () => {
		const { unmount } = renderPage();
		expect(
			screen.queryByRole("button", { name: "Verify current email" }),
		).not.toBeInTheDocument();
		unmount();

		useFrontendConfigStore.setState({ mailLinksAvailable: false });
		const noMail = renderPage(assumedUser);
		expect(
			screen.queryByRole("button", { name: "Verify current email" }),
		).not.toBeInTheDocument();
		noMail.unmount();

		useFrontendConfigStore.setState({ mailLinksAvailable: true });
		renderPage(assumedUser);
		expect(
			screen.getByRole("button", { name: "Verify current email" }),
		).toBeInTheDocument();
	});

	it("sends a link to the current address without asking to confirm it's you", async () => {
		// The recent window is over: a new address would ask first, the own one never does.
		setRecentSignIn(null);
		renderPage(assumedUser);

		fireEvent.click(
			screen.getByRole("button", { name: "Verify current email" }),
		);

		await waitFor(() =>
			expect(toastMock.success).toHaveBeenCalledWith(
				"Verification email sent to your current address.",
			),
		);
		expect(authServiceMock.requestEmailChange).toHaveBeenCalledWith({
			new_email: "alex@example.com",
		});
		expect(
			screen.queryByRole("dialog", { name: "Confirm it's you" }),
		).not.toBeInTheDocument();
		expect(authServiceMock.me).toHaveBeenCalled();
		expect(
			await screen.findByText(
				"A verification link was sent to alex@example.com. Open it while signed in to verify the address.",
			),
		).toBeInTheDocument();
	});

	it("renders the personal settings page with the security summary and tabs", async () => {
		renderPage();

		expect(
			screen.getByRole("heading", {
				level: 1,
				name: "Account & security",
			}),
		).toBeInTheDocument();
		expect(screen.getByText("Security status")).toBeInTheDocument();
		expect(screen.getAllByText("alex@example.com").length).toBeGreaterThan(0);
		fireEvent.click(screen.getByRole("tab", { name: "Sessions" }));
		expect(
			await screen.findByRole("heading", { name: "Login devices" }),
		).toBeInTheDocument();
	});

	it("shows the clear capability status on the settings page", async () => {
		renderPage();

		expect(
			await screen.findByText("Capability ban status"),
		).toBeInTheDocument();
		expect(
			screen.getByText("No capability restrictions are currently active."),
		).toBeInTheDocument();
	});

	it("lists active capability bans on the settings page", async () => {
		const activeBan: AccountUserBanInfo = {
			created_at: "2026-06-18T00:00:00.000Z",
			effective: true,
			effective_status: "active",
			expires_at: null,
			id: 11,
			reason: "Visible policy reason",
			revoked_at: null,
			scopes: ["com.astercosm.yggdrasil.capability.texture.upload"],
			starts_at: "2026-06-18T00:00:00.000Z",
			status: "active",
			updated_at: "2026-06-18T00:00:00.000Z",
		};
		accountServiceMock.listBans.mockResolvedValue({
			items: [activeBan],
			limit: 8,
			next_cursor: null,
			total: 1,
		});
		renderPage();

		expect(
			await screen.findByText("1 capability is currently restricted."),
		).toBeInTheDocument();
		expect(
			await screen.findByText("Texture upload and wardrobe"),
		).toBeInTheDocument();
		expect(screen.getByText("Visible policy reason")).toBeInTheDocument();
		expect(accountServiceMock.listBans).toHaveBeenCalledWith(
			{ effective_only: true, limit: 8 },
			expect.any(AbortSignal),
		);
	});

	it("reports an unavailable capability status instead of claiming it is clear", async () => {
		accountServiceMock.listBans.mockRejectedValue(new Error("blocked"));
		renderPage();

		expect(
			await screen.findByText(
				"Capability ban status is temporarily unavailable.",
			),
		).toBeInTheDocument();
		expect(
			screen.queryByText("No capability restrictions are currently active."),
		).not.toBeInTheDocument();
	});
});
