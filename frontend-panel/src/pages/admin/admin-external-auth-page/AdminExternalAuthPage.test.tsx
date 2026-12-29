import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import AdminExternalAuthPage from "@/pages/admin/admin-external-auth-page/AdminExternalAuthPage";
import type {
	AdminExternalAuthProviderInfo,
	ExternalAuthProviderKindInfo,
} from "@/types/api";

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

const CALLBACK_URL =
	"https://ygg.example.com/api/v1/auth/external-auth/callback";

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

function provider(
	overrides: Partial<AdminExternalAuthProviderInfo> = {},
): AdminExternalAuthProviderInfo {
	return {
		account_creation: "immediate",
		allowed_domains: [],
		authoritative_domains: [],
		callback_url: CALLBACK_URL,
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

function providerPage(items: AdminExternalAuthProviderInfo[]) {
	return {
		items,
		limit: 20,
		next_cursor: null,
		total: items.length,
	};
}

function renderPage() {
	return render(
		<MemoryRouter initialEntries={["/app/admin/external-auth"]}>
			<Routes>
				<Route
					path="/app/admin/external-auth"
					element={<AdminExternalAuthPage />}
				/>
				<Route
					path="/app/admin/external-auth/new"
					element={<div>create page</div>}
				/>
				<Route
					path="/app/admin/external-auth/:providerId"
					element={<div>detail page</div>}
				/>
			</Routes>
		</MemoryRouter>,
	);
}

async function renderLoadedPage() {
	const result = renderPage();
	await screen.findByText("Corporate OIDC");
	return result;
}

describe("AdminExternalAuthPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		adminExternalAuthServiceMock.kinds.mockResolvedValue([oidcKind]);
		adminExternalAuthServiceMock.list.mockResolvedValue(
			providerPage([provider()]),
		);
		adminExternalAuthServiceMock.test.mockResolvedValue({
			checks: [],
			ok: true,
			summary: null,
		});
		clipboardMock.copy.mockResolvedValue(true);
	});

	it("loads providers and provider kinds into the table", async () => {
		await renderLoadedPage();

		expect(adminExternalAuthServiceMock.list).toHaveBeenCalledWith(
			{
				after_display_name: undefined,
				after_id: undefined,
				limit: 20,
			},
			expect.any(AbortSignal),
		);
		expect(adminExternalAuthServiceMock.kinds).toHaveBeenCalledTimes(1);
		expect(screen.getByText("Corporate OIDC")).toBeInTheDocument();
		expect(screen.getByText("corporate")).toBeInTheDocument();
		expect(
			screen.getByText(/admin\.externalAuth\.kind\.oidc/),
		).toBeInTheDocument();
	});

	it("marks a provider whose stored options are unreadable", async () => {
		adminExternalAuthServiceMock.list.mockResolvedValue(
			providerPage([provider({ options_unreadable: true })]),
		);
		await renderLoadedPage();

		expect(
			screen.getByText("admin.externalAuth.optionsUnreadable"),
		).toBeInTheDocument();
	});

	it("opens the create page from the header action", async () => {
		await renderLoadedPage();

		fireEvent.click(
			screen.getAllByRole("button", {
				name: /admin\.externalAuth\.create/,
			})[0],
		);

		expect(await screen.findByText("create page")).toBeInTheDocument();
	});

	it("opens the provider detail page when a row is clicked", async () => {
		await renderLoadedPage();

		fireEvent.click(screen.getByText("Corporate OIDC"));

		expect(await screen.findByText("detail page")).toBeInTheDocument();
	});

	it("copies the callback URL the server answers", async () => {
		await renderLoadedPage();

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.copyCallback" }),
		);

		await waitFor(() => {
			expect(clipboardMock.copy).toHaveBeenCalledWith(CALLBACK_URL);
		});
	});

	it("disables callback copy while no public site URL is configured", async () => {
		adminExternalAuthServiceMock.list.mockResolvedValue(
			providerPage([provider({ callback_url: null })]),
		);
		await renderLoadedPage();

		const copy = screen.getByRole("button", {
			name: "admin.externalAuth.copyCallback",
		});
		expect(copy).toBeDisabled();
	});

	it("tests a provider from the row action", async () => {
		await renderLoadedPage();

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.test" }),
		);

		await waitFor(() => {
			expect(adminExternalAuthServiceMock.test).toHaveBeenCalledWith(5);
		});
	});

	it("deletes a provider after confirmation", async () => {
		await renderLoadedPage();

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.delete" }),
		);
		fireEvent.click(screen.getByRole("button", { name: "common.delete" }));

		await waitFor(() => {
			expect(adminExternalAuthServiceMock.delete).toHaveBeenCalledWith(5);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.externalAuth.deleted",
		);
	});
});
