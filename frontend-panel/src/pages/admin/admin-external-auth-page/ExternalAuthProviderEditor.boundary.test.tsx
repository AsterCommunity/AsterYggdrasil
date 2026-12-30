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
import { ExternalAuthProviderEditor } from "./ExternalAuthProviderEditor";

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
			if (key.startsWith("admin.externalAuth.kind.")) {
				return values?.defaultValue ?? key;
			}
			if (key.startsWith("admin.externalAuth.kindDesc.")) {
				return values?.defaultValue ?? key;
			}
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
	getApiErrorMessage: (error: unknown) =>
		error instanceof Error ? error.message : String(error),
	handleApiError: (error: unknown) => {
		toastMock.error(error instanceof Error ? error.message : String(error));
	},
}));

const oidcKind: ExternalAuthProviderKindInfo = {
	authorization_url_required: false,
	default_scopes: "openid email profile",
	description: "OpenID Connect description",
	display_name: "OpenID Connect",
	issuer_url_required: true,
	kind: "oidc",
	manual_endpoint_configuration_supported: true,
	protocol: "oidc",
	supports_discovery: true,
	supports_email_verified_claim: true,
	supports_pkce: true,
	token_url_required: false,
	userinfo_url_required: false,
};

const genericKind: ExternalAuthProviderKindInfo = {
	...oidcKind,
	authorization_url_required: true,
	default_scopes: "email profile",
	description: "Generic OAuth2 description",
	display_name: "Generic OAuth2",
	issuer_url_required: false,
	kind: "generic_oauth2",
	protocol: "oauth2",
	supports_discovery: false,
	token_url_required: true,
	userinfo_url_required: true,
};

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
		scopes: "openid email profile",
		trusted_tenant: null,
		updated_at: "2026-06-21T00:00:00Z",
		...overrides,
	} as AdminExternalAuthProviderInfo;
}

function renderEditor(mode: "create" | "edit", providerId?: number) {
	const router = createMemoryRouter(
		[
			{
				path: "/app/admin/external-auth",
				element: <div>providers list page</div>,
			},
			{
				path: "/app/admin/external-auth/new",
				element: <ExternalAuthProviderEditor mode="create" />,
			},
			{
				path: "/app/admin/external-auth/:providerId",
				element:
					mode === "edit" && providerId != null ? (
						<ExternalAuthProviderEditor mode="edit" providerId={providerId} />
					) : (
						<div>detail page</div>
					),
			},
		],
		{
			initialEntries: [
				mode === "create"
					? "/app/admin/external-auth/new"
					: `/app/admin/external-auth/${providerId}`,
			],
		},
	);
	render(<RouterProvider router={router} />);
	return router;
}

function fieldInput(label: string) {
	const labelElement = screen.getByText(label, { selector: "label" });
	const container = labelElement.parentElement as HTMLElement;
	return within(container).getByRole("textbox") as
		| HTMLInputElement
		| HTMLTextAreaElement;
}

beforeEach(() => {
	vi.clearAllMocks();
	adminExternalAuthServiceMock.kinds.mockResolvedValue([genericKind, oidcKind]);
	adminExternalAuthServiceMock.get.mockResolvedValue(provider());
	adminExternalAuthServiceMock.testParams.mockResolvedValue({
		checks: [{ name: "discovery", success: true, detail: null }],
		ok: true,
		summary: null,
	});
	clipboardMock.copy.mockResolvedValue(true);
	useFrontendConfigStore.setState({
		mailConfigured: true,
		mailLinksAvailable: true,
	});
});

describe("ExternalAuthProviderEditor create wizard", () => {
	it("navigates steps, tests the connection, and creates a provider", async () => {
		const created = provider({ id: 9 });
		adminExternalAuthServiceMock.create.mockResolvedValue(created);
		renderEditor("create");

		expect(
			(await screen.findAllByText("admin.externalAuth.steps.type.title"))
				.length,
		).toBeGreaterThan(0);

		// Default selected kind is the first after sorting (oidc).
		const oidcCard = screen.getByRole("button", {
			name: /OpenID Connect description/,
		});
		expect(oidcCard).toHaveAttribute("aria-pressed", "true");
		fireEvent.click(oidcCard);
		expect(
			await screen.findByText("admin.externalAuth.dialog.connectionTitle"),
		).toBeInTheDocument();

		// Going back returns to the kind chooser and forward again to step 1.
		fireEvent.click(screen.getByRole("button", { name: "common.back" }));
		expect(
			(await screen.findAllByText("admin.externalAuth.steps.type.title"))
				.length,
		).toBeGreaterThan(0);
		fireEvent.click(
			screen.getByRole("button", { name: /OpenID Connect description/ }),
		);
		expect(
			await screen.findByText("admin.externalAuth.dialog.connectionTitle"),
		).toBeInTheDocument();

		fireEvent.change(fieldInput("admin.externalAuth.displayName"), {
			target: { value: "New Provider" },
		});
		fireEvent.change(fieldInput("admin.externalAuth.clientId"), {
			target: { value: "new-client" },
		});
		fireEvent.change(fieldInput("admin.externalAuth.issuerUrl"), {
			target: { value: "https://issuer.example.com" },
		});

		const testButtons = screen.getAllByRole("button", {
			name: "admin.externalAuth.test",
		});
		fireEvent.click(testButtons[0]);
		await waitFor(() => {
			expect(adminExternalAuthServiceMock.testParams).toHaveBeenCalled();
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.externalAuth.testComplete",
		);
		expect(
			await screen.findByText(/admin\.externalAuth\.testSuccess/),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "common.next" }));
		expect(
			await screen.findByText("admin.externalAuth.dialog.accessTitle"),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "common.create" }));

		await waitFor(() => {
			expect(adminExternalAuthServiceMock.create).toHaveBeenCalledWith(
				expect.objectContaining({
					client_id: "new-client",
					display_name: "New Provider",
					issuer_url: "https://issuer.example.com",
					provider_kind: "oidc",
				}),
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.externalAuth.created",
		);
		expect(await screen.findByText("detail page")).toBeInTheDocument();
	});

	it("blocks next while required fields are missing and reports create and test errors", async () => {
		adminExternalAuthServiceMock.testParams.mockRejectedValueOnce(
			new Error("probe failed"),
		);
		adminExternalAuthServiceMock.create.mockRejectedValueOnce(
			new Error("create failed"),
		);
		renderEditor("create");

		await screen.findAllByText("admin.externalAuth.steps.type.title");
		fireEvent.click(
			screen.getByRole("button", { name: /OpenID Connect description/ }),
		);
		await screen.findByText("admin.externalAuth.dialog.connectionTitle");

		// Connection test requires issuer URL for oidc, so the button is disabled.
		const testButtons = screen.getAllByRole("button", {
			name: "admin.externalAuth.test",
		});
		expect(testButtons[0]).toBeDisabled();

		// Next on step 1 with missing required fields stays on step 1.
		fireEvent.click(screen.getByRole("button", { name: "common.next" }));
		expect(
			screen.getByText("admin.externalAuth.dialog.connectionTitle"),
		).toBeInTheDocument();

		// Submitting the form programmatically follows the same guard.
		const form = document.getElementById(
			"external-auth-provider-form",
		) as HTMLFormElement;
		fireEvent.submit(form);
		expect(
			screen.getByText("admin.externalAuth.dialog.connectionTitle"),
		).toBeInTheDocument();

		fireEvent.change(fieldInput("admin.externalAuth.displayName"), {
			target: { value: "New Provider" },
		});
		fireEvent.change(fieldInput("admin.externalAuth.clientId"), {
			target: { value: "new-client" },
		});
		fireEvent.change(fieldInput("admin.externalAuth.issuerUrl"), {
			target: { value: "https://issuer.example.com" },
		});
		fireEvent.click(
			screen.getAllByRole("button", { name: "admin.externalAuth.test" })[0],
		);
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("probe failed");
		});

		fireEvent.click(screen.getByRole("button", { name: "common.next" }));
		await screen.findByText("admin.externalAuth.dialog.accessTitle");
		fireEvent.click(screen.getByRole("button", { name: "common.create" }));
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("create failed");
		});
		expect(
			screen.getByText("admin.externalAuth.dialog.accessTitle"),
		).toBeInTheDocument();
	});

	it("guards dirty create navigation with beforeunload and the discard dialog", async () => {
		renderEditor("create");
		await screen.findAllByText("admin.externalAuth.steps.type.title");

		const beforeUnload = new Event("beforeunload", { cancelable: true });
		window.dispatchEvent(beforeUnload);
		expect(beforeUnload.defaultPrevented).toBe(false);

		fireEvent.click(
			screen.getByRole("button", { name: /OpenID Connect description/ }),
		);
		await screen.findByText("admin.externalAuth.dialog.connectionTitle");
		fireEvent.change(fieldInput("admin.externalAuth.displayName"), {
			target: { value: "Dirty Provider" },
		});

		const dirtyBeforeUnload = new Event("beforeunload", {
			cancelable: true,
		});
		window.dispatchEvent(dirtyBeforeUnload);
		expect(dirtyBeforeUnload.defaultPrevented).toBe(true);

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.externalAuth.backToProviders",
			}),
		);
		expect(
			await screen.findByText("admin.externalAuth.discardTitle"),
		).toBeInTheDocument();
		fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
		await waitFor(() => {
			expect(
				screen.queryByText("admin.externalAuth.discardTitle"),
			).not.toBeInTheDocument();
		});
		expect(
			screen.getByText("admin.externalAuth.dialog.connectionTitle"),
		).toBeInTheDocument();

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.externalAuth.backToProviders",
			}),
		);
		await screen.findByText("admin.externalAuth.discardTitle");
		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.externalAuth.discardConfirm",
			}),
		);
		expect(await screen.findByText("providers list page")).toBeInTheDocument();
	});
});

describe("ExternalAuthProviderEditor edit mode", () => {
	it("copies the callback URL and reports clipboard failures", async () => {
		renderEditor("edit", 5);
		await screen.findByDisplayValue("Corporate OIDC");

		const copyButton = screen.getByRole("button", {
			name: "admin.externalAuth.copyCallback",
		});
		fireEvent.click(copyButton);
		await waitFor(() => {
			expect(toastMock.success).toHaveBeenCalledWith("common.copied");
		});
		expect(clipboardMock.copy).toHaveBeenCalledWith(
			"https://ygg.example.com/api/v1/auth/external-auth/callback",
		);

		clipboardMock.copy.mockResolvedValueOnce(false);
		fireEvent.click(copyButton);
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("errors.unexpected_error");
		});
	});

	it("shows partial connection test results and handles test failures", async () => {
		adminExternalAuthServiceMock.testParams
			.mockResolvedValueOnce({
				checks: [
					{ name: "discovery", success: true, detail: null },
					{ name: "token", success: false, detail: "bad token endpoint" },
				],
				ok: false,
				summary: null,
			})
			.mockRejectedValueOnce(new Error("test boom"));
		renderEditor("edit", 5);
		await screen.findByDisplayValue("Corporate OIDC");

		fireEvent.click(
			screen.getAllByRole("button", { name: "admin.externalAuth.test" })[0],
		);
		expect(
			await screen.findByText(/admin\.externalAuth\.testPartial/),
		).toBeInTheDocument();

		fireEvent.click(
			screen.getAllByRole("button", { name: "admin.externalAuth.test" })[0],
		);
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("test boom");
		});
	});

	it("blocks saving missing required fields and surfaces update errors", async () => {
		renderEditor("edit", 5);
		await screen.findByDisplayValue("Corporate OIDC");
		const displayName = fieldInput("admin.externalAuth.displayName");
		fireEvent.change(displayName, { target: { value: "" } });

		const saveButton = screen.getByRole("button", { name: "common.save" });
		expect(saveButton).toBeDisabled();

		const form = document.getElementById(
			"external-auth-provider-form",
		) as HTMLFormElement;
		fireEvent.submit(form);
		expect(adminExternalAuthServiceMock.update).not.toHaveBeenCalled();
		expect(fieldInput("admin.externalAuth.displayName")).toHaveAttribute(
			"aria-invalid",
			"true",
		);

		fireEvent.change(displayName, { target: { value: "Renamed" } });
		adminExternalAuthServiceMock.update.mockRejectedValueOnce(
			new Error("update failed"),
		);
		fireEvent.click(saveButton);
		await waitFor(() => {
			expect(toastMock.error).toHaveBeenCalledWith("update failed");
		});
	});

	it("saves an update and resets the form from the server response", async () => {
		adminExternalAuthServiceMock.update.mockResolvedValue(
			provider({ display_name: "Renamed OIDC" }),
		);
		renderEditor("edit", 5);
		await screen.findByDisplayValue("Corporate OIDC");

		fireEvent.change(fieldInput("admin.externalAuth.displayName"), {
			target: { value: "Renamed OIDC" },
		});
		fireEvent.click(screen.getByRole("button", { name: "common.save" }));

		await waitFor(() => {
			expect(adminExternalAuthServiceMock.update).toHaveBeenCalledWith(
				5,
				expect.objectContaining({ display_name: "Renamed OIDC" }),
			);
		});
		expect(toastMock.success).toHaveBeenCalledWith(
			"admin.externalAuth.updated",
		);
	});

	it("shows the not-found state when loading fails and navigates back", async () => {
		adminExternalAuthServiceMock.get.mockRejectedValueOnce(
			new Error("provider missing"),
		);
		renderEditor("edit", 5);

		expect(
			(await screen.findAllByText("admin.externalAuth.notFoundTitle")).length,
		).toBeGreaterThan(0);
		expect(toastMock.error).toHaveBeenCalledWith("provider missing");
		expect(
			screen.getByText("admin.externalAuth.notFoundDescription"),
		).toBeInTheDocument();

		fireEvent.click(
			screen.getAllByRole("button", {
				name: "admin.externalAuth.backToProviders",
			})[0],
		);
		expect(await screen.findByText("providers list page")).toBeInTheDocument();
	});
});
