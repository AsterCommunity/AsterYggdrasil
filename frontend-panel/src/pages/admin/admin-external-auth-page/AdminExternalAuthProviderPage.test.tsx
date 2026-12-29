import {
	fireEvent,
	render,
	screen,
	waitFor,
	within,
} from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type {
	AdminExternalAuthProviderInfo,
	ExternalAuthProviderKindInfo,
} from "@/types/api";
import AdminExternalAuthCreatePage from "./AdminExternalAuthCreatePage";
import AdminExternalAuthDetailPage from "./AdminExternalAuthDetailPage";

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const clipboardMock = vi.hoisted(() => ({
	copy: vi.fn(),
	copied: false,
}));

const adminExternalAuthServiceMock = vi.hoisted(() => ({
	create: vi.fn(),
	delete: vi.fn(),
	get: vi.fn(),
	kinds: vi.fn(),
	list: vi.fn(),
	test: vi.fn(),
	testParams: vi.fn(),
	update: vi.fn(),
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => {
			const suffix =
				values && Object.keys(values).length > 0
					? ` ${JSON.stringify(values)}`
					: "";
			return `${key}${suffix}`;
		},
	}),
}));

vi.mock("sonner", () => ({
	toast: toastMock,
}));

vi.mock("@/hooks/useClipboard", () => ({
	useClipboard: () => clipboardMock,
}));

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminExternalAuthService: adminExternalAuthServiceMock,
	};
});

vi.mock("@/hooks/useApiError", () => ({
	handleApiError: (error: unknown) => {
		toastMock.error(error instanceof Error ? error.message : String(error));
	},
}));

const oidcKind = {
	authorization_url_required: false,
	default_scopes: "openid email profile",
	description: "Any OpenID Connect provider",
	display_name: "OpenID Connect",
	issuer_url_required: true,
	kind: "oidc",
	manual_endpoint_configuration_supported: false,
	protocol: "oidc",
	supports_discovery: true,
	supports_email_verified_claim: true,
	supports_pkce: false,
	token_url_required: false,
	userinfo_url_required: false,
} satisfies ExternalAuthProviderKindInfo;

const genericKind = {
	...oidcKind,
	default_scopes: "email profile",
	description: "Any OAuth 2.0 provider",
	display_name: "Generic OAuth2",
	issuer_url_required: false,
	kind: "generic_oauth2",
	manual_endpoint_configuration_supported: true,
	protocol: "oauth2",
	supports_discovery: false,
} satisfies ExternalAuthProviderKindInfo;

function provider(
	overrides: Partial<AdminExternalAuthProviderInfo> = {},
): AdminExternalAuthProviderInfo {
	return {
		account_creation: "immediate",
		allowed_domains: [],
		authoritative_domains: [],
		callback_url: "https://ygg.example.com/api/v1/auth/external-auth/callback",
		client_id: "client-123",
		client_secret_configured: true,
		created_at: "2026-06-20T00:00:00Z",
		display_name: "Corporate OIDC",
		enabled: true,
		id: 5,
		issuer_url: "https://id.example.com",
		key: "corporate",
		options: {},
		options_unreadable: false,
		protocol: "oidc",
		provider_kind: "oidc",
		trusted_tenant: null,
		scopes: "openid email profile",
		updated_at: "2026-06-21T00:00:00Z",
		...overrides,
	};
}

function renderEditor(initialEntry: string) {
	const router = createMemoryRouter(
		[
			{
				path: "/app/admin/external-auth",
				element: <div>providers list page</div>,
			},
			{
				path: "/app/admin/external-auth/new",
				element: <AdminExternalAuthCreatePage />,
			},
			{
				path: "/app/admin/external-auth/:providerId",
				element: <AdminExternalAuthDetailPage />,
			},
		],
		{ initialEntries: [initialEntry] },
	);
	render(<RouterProvider router={router} />);
	return router;
}

describe("AdminExternalAuthProviderPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminExternalAuthServiceMock.kinds.mockResolvedValue([
			oidcKind,
			genericKind,
		]);
		adminExternalAuthServiceMock.get.mockResolvedValue(provider());
		clipboardMock.copy.mockResolvedValue(true);
		useFrontendConfigStore.setState({
			mailConfigured: true,
			mailLinksAvailable: true,
		});
	});

	it("runs the create wizard on a dedicated page and creates the provider", async () => {
		const created = provider({ id: 9 });
		adminExternalAuthServiceMock.create.mockResolvedValue(created);
		adminExternalAuthServiceMock.get.mockResolvedValue(created);
		renderEditor("/app/admin/external-auth/new");

		expect(
			await screen.findByText("admin.externalAuth.dialog.createTitle"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.backToProviders"),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: /Generic OAuth2/ }));
		expect(
			await screen.findByText("admin.externalAuth.dialog.connectionTitle"),
		).toBeInTheDocument();

		for (const label of [
			"admin.externalAuth.displayName",
			"admin.externalAuth.clientId",
		]) {
			const field = screen.getByText(label, { selector: "label" })
				.parentElement as HTMLElement;
			fireEvent.change(within(field).getByRole("textbox"), {
				target: { value: "New Provider" },
			});
		}
		fireEvent.click(screen.getByRole("button", { name: "common.next" }));
		expect(
			await screen.findByText("admin.externalAuth.dialog.accessTitle"),
		).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "common.create" }));

		await waitFor(() => {
			expect(adminExternalAuthServiceMock.create).toHaveBeenCalled();
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.externalAuth.created",
		);
	});

	it("edits an existing provider on its own page", async () => {
		adminExternalAuthServiceMock.get.mockResolvedValue(
			provider({ client_secret: "***REDACTED***" }),
		);
		adminExternalAuthServiceMock.update.mockResolvedValue(
			provider({ display_name: "Renamed OIDC" }),
		);
		renderEditor("/app/admin/external-auth/5");

		expect(
			await screen.findByDisplayValue("Corporate OIDC"),
		).toBeInTheDocument();
		expect(
			screen.getByPlaceholderText("admin.externalAuth.secretKeepPlaceholder"),
		).toHaveValue("");
		fireEvent.click(screen.getByRole("button", { name: "common.save" }));

		await waitFor(() => {
			expect(adminExternalAuthServiceMock.update).toHaveBeenCalled();
		});
		const updatePayload =
			adminExternalAuthServiceMock.update.mock.calls[0]?.[1];
		expect(updatePayload).not.toHaveProperty("client_secret");
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.externalAuth.updated",
		);
	});

	it("shows the account creation mail notice when mail delivery is unconfigured", async () => {
		useFrontendConfigStore.setState({
			mailConfigured: false,
			mailLinksAvailable: false,
		});
		renderEditor("/app/admin/external-auth/5");

		expect(
			await screen.findByText("admin.externalAuth.accountCreationNeedsMail"),
		).toBeInTheDocument();
	});

	it("redirects an invalid provider id back to the providers list", async () => {
		renderEditor("/app/admin/external-auth/not-a-number");
		expect(await screen.findByText("providers list page")).toBeInTheDocument();
	});
});
