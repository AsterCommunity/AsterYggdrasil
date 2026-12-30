import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
	AdminExternalAuthProviderInfo,
	ExternalAuthProviderKindInfo,
} from "@/types/api";

const configState = vi.hoisted(() => ({ mailConfigured: true }));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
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
			return key;
		},
	}),
}));

vi.mock("@/stores/frontendConfigStore", () => ({
	useFrontendConfigStore: (
		selector: (state: { mailConfigured: boolean }) => unknown,
	) => selector(configState),
}));

import {
	AccessPanel,
	ProviderFormFields,
	ProviderKindPanel,
	ProviderSummaryPanel,
} from "./ExternalAuthProviderFormPanels";
import {
	type ExternalAuthProviderFormData,
	emptyExternalAuthForm,
	MICROSOFT_CUSTOM_TENANT_MODE,
} from "./shared";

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

const fixedKind: ExternalAuthProviderKindInfo = {
	...oidcKind,
	authorization_url_required: true,
	issuer_url_required: false,
	kind: "github",
	manual_endpoint_configuration_supported: false,
	token_url_required: true,
	userinfo_url_required: true,
};

const microsoftKind: ExternalAuthProviderKindInfo = {
	...oidcKind,
	authorization_url_required: true,
	description: "Microsoft description",
	display_name: "Microsoft",
	issuer_url_required: false,
	kind: "microsoft",
	manual_endpoint_configuration_supported: false,
	supports_discovery: false,
	token_url_required: true,
	userinfo_url_required: true,
};

function form(
	overrides: Partial<ExternalAuthProviderFormData> = {},
): ExternalAuthProviderFormData {
	return { ...emptyExternalAuthForm, ...overrides };
}

function provider(
	overrides: Partial<AdminExternalAuthProviderInfo> = {},
): AdminExternalAuthProviderInfo {
	return {
		callback_url: "https://ygg.example.com/callback",
		client_secret_configured: true,
		...overrides,
	} as AdminExternalAuthProviderInfo;
}

beforeEach(() => {
	configState.mailConfigured = true;
});

describe("ProviderKindPanel", () => {
	it("renders kind cards, marks the selected kind, and advances on click", () => {
		const onKindChange = vi.fn();
		const onStepChange = vi.fn();
		render(
			<ProviderKindPanel
				form={form({ providerKind: "oidc" })}
				onCreateStepChange={onStepChange}
				onProviderKindChange={onKindChange}
				providerKinds={[oidcKind, microsoftKind]}
			/>,
		);

		const oidcButton = screen.getByRole("button", {
			name: /OpenID Connect description/,
		});
		const microsoftButton = screen.getByRole("button", {
			name: /Microsoft description/,
		});
		expect(oidcButton).toHaveAttribute("aria-pressed", "true");
		expect(microsoftButton).toHaveAttribute("aria-pressed", "false");

		fireEvent.click(microsoftButton);
		expect(onKindChange).toHaveBeenCalledWith("microsoft");
		expect(onStepChange).toHaveBeenCalledWith(1);
	});
});

describe("ProviderFormFields", () => {
	it("renders oidc and manual endpoint fields and forwards edits", () => {
		const onFieldChange = vi.fn();
		const onTestConnection = vi.fn();
		const onCopyCallbackUrl = vi.fn();
		const current = form({
			authorizationUrl: "https://id.example.com/authorize",
			clientId: "client-id",
			displayName: "Corp SSO",
			emailVerifiedClaim: "email_verified",
			issuerUrl: "https://id.example.com",
			scopes: "openid profile",
			tokenUrl: "https://id.example.com/token",
			userinfoUrl: "https://id.example.com/userinfo",
		});

		render(
			<ProviderFormFields
				createStepTouched
				form={current}
				onCopyCallbackUrl={onCopyCallbackUrl}
				onFieldChange={onFieldChange}
				onTestConnection={onTestConnection}
				provider={provider()}
				selectedKind={oidcKind}
				testDisabled={false}
				testResult="Connection ok"
				testing={false}
			/>,
		);

		expect(screen.getByDisplayValue("Corp SSO")).toBeInTheDocument();
		expect(screen.getByDisplayValue("client-id")).toBeInTheDocument();
		expect(
			screen.getByDisplayValue("https://id.example.com"),
		).toBeInTheDocument();
		expect(
			screen.getByDisplayValue("https://id.example.com/authorize"),
		).toBeInTheDocument();
		expect(screen.getByDisplayValue("email_verified")).toBeInTheDocument();
		expect(screen.getByText("Connection ok")).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.secretKeepHint"),
		).toBeInTheDocument();
		expect(
			screen.queryByText("admin.externalAuth.fixedConnection.title"),
		).toBeNull();
		expect(screen.queryByText("admin.externalAuth.scopes")).not.toBeNull();

		fireEvent.change(screen.getByDisplayValue("Corp SSO"), {
			target: { value: "New name" },
		});
		expect(onFieldChange).toHaveBeenCalledWith("displayName", "New name");

		fireEvent.change(screen.getByDisplayValue("openid profile"), {
			target: { value: "openid" },
		});
		expect(onFieldChange).toHaveBeenCalledWith("scopes", "openid");

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.test" }),
		);
		expect(onTestConnection).toHaveBeenCalled();

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.copyCallback" }),
		);
		expect(onCopyCallbackUrl).toHaveBeenCalledWith(
			"https://ygg.example.com/callback",
		);
	});

	it("shows fixed connection details and testing state without scopes or manual endpoints", () => {
		render(
			<ProviderFormFields
				createStepTouched={false}
				form={form({ clientSecret: "", providerKind: "github" })}
				onCopyCallbackUrl={vi.fn()}
				onFieldChange={vi.fn()}
				onTestConnection={vi.fn()}
				provider={provider({
					callback_url: null,
					client_secret_configured: false,
				})}
				selectedKind={fixedKind}
				testDisabled
				testResult={null}
				testing
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.fixedConnection.title"),
		).toBeInTheDocument();
		expect(screen.queryByText("admin.externalAuth.issuerUrl")).toBeNull();
		expect(
			screen.queryByPlaceholderText("https://id.example.com/oauth/authorize"),
		).toBeNull();
		expect(screen.queryByText("admin.externalAuth.scopes")).toBeNull();
		expect(
			screen.getByText("admin.externalAuth.secretHint"),
		).toBeInTheDocument();
		expect(screen.getByText("admin.externalAuth.testHint")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "admin.externalAuth.test" }),
		).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "admin.externalAuth.copyCallback" }),
		).toBeDisabled();
		expect(document.querySelector(".animate-spin")).toBeInTheDocument();
	});

	it("shows microsoft tenant controls and clears the tenant for a custom mode", async () => {
		const onFieldChange = vi.fn();
		render(
			<ProviderFormFields
				createStepTouched
				form={form({
					microsoftTenantMode: "common",
					providerKind: "microsoft",
				})}
				onCopyCallbackUrl={vi.fn()}
				onFieldChange={onFieldChange}
				onTestConnection={vi.fn()}
				provider={null}
				selectedKind={microsoftKind}
				testDisabled={false}
				testResult={null}
				testing={false}
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.microsoftTenant.hint"),
		).toBeInTheDocument();
		expect(
			screen.queryByText("admin.externalAuth.microsoftTenant.customLabel"),
		).toBeNull();

		fireEvent.click(screen.getByRole("combobox"));
		const option = await screen.findByRole("option", {
			name: "admin.externalAuth.microsoftTenant.custom",
		});
		fireEvent.pointerDown(option);
		fireEvent.click(option);

		expect(onFieldChange).toHaveBeenCalledWith(
			"microsoftTenantMode",
			MICROSOFT_CUSTOM_TENANT_MODE,
		);
		expect(onFieldChange).toHaveBeenCalledWith("microsoftTenant", "");
	});

	it("renders the custom microsoft tenant input and marks required fields invalid", () => {
		const onFieldChange = vi.fn();
		const props = {
			createStepTouched: true,
			onCopyCallbackUrl: vi.fn(),
			onFieldChange,
			onTestConnection: vi.fn(),
			provider: null,
			selectedKind: microsoftKind,
			testDisabled: false,
			testResult: null,
			testing: false,
		};
		const { rerender } = render(
			<ProviderFormFields
				{...props}
				form={form({
					microsoftTenant: "tenant-id",
					microsoftTenantMode: MICROSOFT_CUSTOM_TENANT_MODE,
					providerKind: "microsoft",
				})}
			/>,
		);

		const tenantInput = screen.getByDisplayValue("tenant-id");
		expect(
			screen.getByText("admin.externalAuth.microsoftTenant.customLabel"),
		).toBeInTheDocument();
		fireEvent.change(tenantInput, { target: { value: "other-tenant" } });
		expect(onFieldChange).toHaveBeenCalledWith(
			"microsoftTenant",
			"other-tenant",
		);

		rerender(
			<ProviderFormFields
				{...props}
				form={form({
					microsoftTenant: " ",
					microsoftTenantMode: MICROSOFT_CUSTOM_TENANT_MODE,
					providerKind: "microsoft",
				})}
			/>,
		);
		expect(
			screen.getByPlaceholderText("11111111-2222-3333-4444-555555555555"),
		).toHaveAttribute("aria-invalid", "true");
	});
});

describe("AccessPanel", () => {
	it("renders switches, toggles fields, and warns when mail is not configured", () => {
		configState.mailConfigured = false;
		const onFieldChange = vi.fn();
		render(
			<AccessPanel
				form={form({
					accountCreation: "after_mail_confirmation",
					enabled: true,
					providerKind: "microsoft",
					trustedTenant: "trusted-tenant",
				})}
				onFieldChange={onFieldChange}
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.accountCreationNeedsMail"),
		).toBeInTheDocument();
		expect(screen.getByDisplayValue("trusted-tenant")).toBeInTheDocument();

		fireEvent.click(
			screen.getByRole("switch", { name: "admin.externalAuth.enabled" }),
		);
		expect(onFieldChange).toHaveBeenCalledWith("enabled", false);

		fireEvent.click(
			screen.getByRole("switch", {
				name: "admin.externalAuth.accountCreationImmediate",
			}),
		);
		expect(onFieldChange).toHaveBeenCalledWith("accountCreation", "immediate");

		fireEvent.change(screen.getByDisplayValue("trusted-tenant"), {
			target: { value: "updated" },
		});
		expect(onFieldChange).toHaveBeenCalledWith("trustedTenant", "updated");
	});

	it("hides the mail warning and trusted tenant field for non-microsoft providers", () => {
		render(
			<AccessPanel
				form={form({ providerKind: "oidc" })}
				onFieldChange={vi.fn()}
			/>,
		);

		expect(
			screen.queryByText("admin.externalAuth.accountCreationNeedsMail"),
		).toBeNull();
		expect(screen.queryByText("admin.externalAuth.trustedTenant")).toBeNull();
	});
});

describe("ProviderSummaryPanel", () => {
	it("summarizes a custom provider with fallbacks", () => {
		render(
			<ProviderSummaryPanel
				form={form({
					displayName: "Corp",
					issuerUrl: "https://id.example.com",
					providerKind: "oidc",
					scopes: "",
				})}
				provider={null}
				providerKinds={[oidcKind]}
				selectedKind={oidcKind}
			/>,
		);

		expect(screen.getByText("https://id.example.com")).toBeInTheDocument();
		expect(screen.getByText("openid email profile")).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.generatedKey"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.defaultIcon"),
		).toBeInTheDocument();
		expect(screen.getByText("admin.externalAuth.enabled")).toBeInTheDocument();
	});

	it("summarizes fixed providers, endpoint fallback, and callback availability", () => {
		render(
			<ProviderSummaryPanel
				form={form({
					enabled: false,
					iconUrl: "https://cdn.example.com/logo.svg",
					providerKind: "microsoft",
				})}
				provider={provider({ callback_url: null })}
				providerKinds={[microsoftKind]}
				selectedKind={microsoftKind}
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.fixedConnection.microsoft.summary"),
		).toBeInTheDocument();
		expect(screen.queryByText("admin.externalAuth.scopes")).toBeNull();
		expect(screen.getByText("admin.externalAuth.disabled")).toBeInTheDocument();
		expect(
			screen.getByText("https://cdn.example.com/logo.svg"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.callbackUrlUnavailable"),
		).toBeInTheDocument();
	});

	it("uses the no-endpoint fallback and renders a callback URL when present", () => {
		render(
			<ProviderSummaryPanel
				form={form({ providerKind: "oidc" })}
				provider={provider()}
				providerKinds={[oidcKind]}
				selectedKind={oidcKind}
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.table.noEndpoint"),
		).toBeInTheDocument();
		expect(
			screen.getByText("https://ygg.example.com/callback"),
		).toBeInTheDocument();
	});
});
