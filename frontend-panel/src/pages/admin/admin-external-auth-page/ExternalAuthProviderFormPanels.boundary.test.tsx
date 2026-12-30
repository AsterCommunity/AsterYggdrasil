import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
	AdminExternalAuthProviderInfo,
	ExternalAuthProviderKindInfo,
} from "@/types/api";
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

const configState = vi.hoisted(() => ({ mailConfigured: true }));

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
			return key;
		},
	}),
}));

vi.mock("@/stores/frontendConfigStore", () => ({
	useFrontendConfigStore: (
		selector: (state: { mailConfigured: boolean }) => unknown,
	) => selector(configState),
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

const githubKind: ExternalAuthProviderKindInfo = {
	...oidcKind,
	issuer_url_required: false,
	kind: "github",
	manual_endpoint_configuration_supported: false,
	supports_email_verified_claim: false,
};

const microsoftKind: ExternalAuthProviderKindInfo = {
	...oidcKind,
	kind: "microsoft",
	manual_endpoint_configuration_supported: false,
	supports_discovery: false,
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

function renderFormFields(
	props: Partial<Parameters<typeof ProviderFormFields>[0]> = {},
) {
	const onFieldChange = vi.fn();
	const onTestConnection = vi.fn();
	const onCopyCallbackUrl = vi.fn();
	render(
		<ProviderFormFields
			createStepTouched
			form={form({
				allowedDomains: "example.com",
				authoritativeDomains: "trusted.example.com",
				clientId: "client-id",
				clientSecret: "secret",
				displayName: "Corp SSO",
				emailClaim: "email",
				emailVerifiedClaim: "email_verified",
				groupsClaim: "groups",
				iconUrl: "https://cdn.example.com/logo.svg",
				issuerUrl: "https://id.example.com",
				providerKind: "oidc",
				scopes: "openid profile",
				subjectClaim: "sub",
				usernameClaim: "preferred_username",
				avatarUrlClaim: "picture",
				displayNameClaim: "name",
			})}
			onCopyCallbackUrl={onCopyCallbackUrl}
			onFieldChange={onFieldChange}
			onTestConnection={onTestConnection}
			provider={provider()}
			selectedKind={oidcKind}
			testDisabled={false}
			testResult={null}
			testing={false}
			{...props}
		/>,
	);
	return { onCopyCallbackUrl, onFieldChange, onTestConnection };
}

beforeEach(() => {
	configState.mailConfigured = true;
});

describe("ProviderFormFields field forwarding", () => {
	it("forwards every editable connection and claim field", () => {
		const { onFieldChange } = renderFormFields();

		const edits: Array<[string, string, string]> = [
			["Corp SSO", "New Corp", "displayName"],
			[
				"https://cdn.example.com/logo.svg",
				"https://cdn.example.com/x.svg",
				"iconUrl",
			],
			["client-id", "new-client", "clientId"],
			["secret", "new-secret", "clientSecret"],
			["https://id.example.com", "https://issuer.example.com", "issuerUrl"],
			["openid profile", "openid email", "scopes"],
			["sub", "oid", "subjectClaim"],
			["preferred_username", "login", "usernameClaim"],
			["name", "display_name", "displayNameClaim"],
			["email", "mail", "emailClaim"],
			["email_verified", "verified", "emailVerifiedClaim"],
			["groups", "roles", "groupsClaim"],
			["picture", "avatar", "avatarUrlClaim"],
		];

		for (const [current, next, field] of edits) {
			fireEvent.change(screen.getByDisplayValue(current), {
				target: { value: next },
			});
			expect(onFieldChange).toHaveBeenCalledWith(field, next);
			onFieldChange.mockClear();
		}
	});

	it("forwards manual endpoint field edits for oidc without discovery", () => {
		const { onFieldChange } = renderFormFields({
			form: form({
				authorizationUrl: "https://id.example.com/authorize",
				issuerUrl: "https://id.example.com",
				providerKind: "oidc",
				tokenUrl: "https://id.example.com/token",
				userinfoUrl: "https://id.example.com/userinfo",
			}),
			selectedKind: { ...oidcKind, supports_discovery: false },
		});

		const edits: Array<[string, string, string]> = [
			[
				"https://id.example.com/authorize",
				"https://id.example.com/auth",
				"authorizationUrl",
			],
			[
				"https://id.example.com/token",
				"https://id.example.com/tok",
				"tokenUrl",
			],
			[
				"https://id.example.com/userinfo",
				"https://id.example.com/me",
				"userinfoUrl",
			],
		];

		for (const [current, next, field] of edits) {
			fireEvent.change(screen.getByDisplayValue(current), {
				target: { value: next },
			});
			expect(onFieldChange).toHaveBeenCalledWith(field, next);
			onFieldChange.mockClear();
		}
	});

	it("marks empty required oidc and claim fields invalid once touched", () => {
		render(
			<ProviderFormFields
				createStepTouched
				form={form({ providerKind: "oidc" })}
				onCopyCallbackUrl={vi.fn()}
				onFieldChange={vi.fn()}
				onTestConnection={vi.fn()}
				provider={null}
				selectedKind={{
					...oidcKind,
					authorization_url_required: true,
					token_url_required: true,
					userinfo_url_required: true,
				}}
				testDisabled={false}
				testResult={null}
				testing={false}
			/>,
		);
		expect(
			screen.getByPlaceholderText("https://id.example.com"),
		).toHaveAttribute("aria-invalid", "true");
		expect(
			screen.getByPlaceholderText("https://id.example.com/oauth/authorize"),
		).toHaveAttribute("aria-invalid", "true");
		expect(
			screen.getByPlaceholderText("https://id.example.com/oauth/token"),
		).toHaveAttribute("aria-invalid", "true");
		expect(
			screen.getByPlaceholderText("https://id.example.com/oauth/userinfo"),
		).toHaveAttribute("aria-invalid", "true");
		// The display name and client id labels are required fields.
		const inputs = screen.getAllByRole("textbox");
		expect(inputs[0]).toHaveAttribute("aria-invalid", "true");
	});

	it("hides the email verified claim when the kind does not support it and shows fixed github connection", () => {
		renderFormFields({
			form: form({ providerKind: "github" }),
			selectedKind: githubKind,
		});

		expect(
			screen.getByText("admin.externalAuth.fixedConnection.title"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.fixedConnection.github.description"),
		).toBeInTheDocument();
		expect(
			screen.queryByText("admin.externalAuth.claims.emailVerified"),
		).toBeNull();
		expect(screen.queryByText("admin.externalAuth.scopes")).toBeNull();
	});

	it("shows the microsoft tenant select and trusted tenant summary", () => {
		renderFormFields({
			form: form({ providerKind: "microsoft" }),
			selectedKind: microsoftKind,
		});

		expect(
			screen.getByText("admin.externalAuth.microsoftTenant.label"),
		).toBeInTheDocument();
		expect(
			screen.queryByText("admin.externalAuth.microsoftTenant.customLabel"),
		).toBeNull();
	});

	it("does not show issuer/manual endpoint blocks when selectedKind is null", () => {
		renderFormFields({
			form: form({ providerKind: "oidc" }),
			selectedKind: null,
		});

		expect(screen.queryByPlaceholderText("https://id.example.com")).toBeNull();
		expect(
			screen.queryByPlaceholderText("https://id.example.com/oauth/token"),
		).toBeNull();
	});
});

describe("AccessPanel domain inputs and account creation modes", () => {
	it("forwards allowed and authoritative domain edits and switching to after mail confirmation", () => {
		configState.mailConfigured = true;
		const onFieldChange = vi.fn();
		render(
			<AccessPanel
				form={form({
					accountCreation: "immediate",
					allowedDomains: "example.com",
					authoritativeDomains: "corp.example.com",
					providerKind: "oidc",
				})}
				onFieldChange={onFieldChange}
			/>,
		);

		fireEvent.change(screen.getByDisplayValue("example.com"), {
			target: { value: "example.org" },
		});
		expect(onFieldChange).toHaveBeenCalledWith("allowedDomains", "example.org");

		fireEvent.change(screen.getByDisplayValue("corp.example.com"), {
			target: { value: "corp.example.org" },
		});
		expect(onFieldChange).toHaveBeenCalledWith(
			"authoritativeDomains",
			"corp.example.org",
		);

		fireEvent.click(
			screen.getByRole("switch", {
				name: "admin.externalAuth.accountCreationImmediate",
			}),
		);
		expect(onFieldChange).toHaveBeenCalledWith(
			"accountCreation",
			"after_mail_confirmation",
		);
		expect(
			screen.queryByText("admin.externalAuth.accountCreationNeedsMail"),
		).toBeNull();
	});

	it("shows the custom tenant mode and mail notice when mail is unconfigured", () => {
		configState.mailConfigured = false;
		render(
			<AccessPanel
				form={form({
					accountCreation: "immediate",
					microsoftTenant: "tenant-id",
					microsoftTenantMode: MICROSOFT_CUSTOM_TENANT_MODE,
					providerKind: "microsoft",
				})}
				onFieldChange={vi.fn()}
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.accountCreationNeedsMail"),
		).toBeInTheDocument();
		expect(
			screen.getByText("admin.externalAuth.trustedTenant"),
		).toBeInTheDocument();
	});
});

describe("ProviderSummaryPanel fallbacks", () => {
	it("prefers issuer, then authorization, userinfo, token, and no-endpoint", () => {
		const cases: Array<[Partial<ExternalAuthProviderFormData>, string]> = [
			[
				{
					authorizationUrl: "https://auth.example.com",
					issuerUrl: "https://issuer.example.com",
					tokenUrl: "https://token.example.com",
					userinfoUrl: "https://userinfo.example.com",
				},
				"https://issuer.example.com",
			],
			[
				{
					authorizationUrl: "https://auth.example.com",
					issuerUrl: "",
					tokenUrl: "https://token.example.com",
					userinfoUrl: "https://userinfo.example.com",
				},
				"https://auth.example.com",
			],
			[
				{
					authorizationUrl: "",
					issuerUrl: "",
					tokenUrl: "https://token.example.com",
					userinfoUrl: "https://userinfo.example.com",
				},
				"https://userinfo.example.com",
			],
			[
				{
					authorizationUrl: "",
					issuerUrl: "",
					tokenUrl: "https://token.example.com",
					userinfoUrl: "",
				},
				"https://token.example.com",
			],
			[
				{
					authorizationUrl: "",
					issuerUrl: "",
					tokenUrl: "",
					userinfoUrl: "",
				},
				"admin.externalAuth.table.noEndpoint",
			],
		];

		for (const [overrides, expected] of cases) {
			const { unmount } = render(
				<ProviderSummaryPanel
					form={form({ providerKind: "oidc", scopes: "  ", ...overrides })}
					provider={null}
					providerKinds={[oidcKind]}
					selectedKind={oidcKind}
				/>,
			);
			expect(screen.getByText(expected)).toBeInTheDocument();
			// Blank scopes fall back to the kind default.
			expect(screen.getByText("openid email profile")).toBeInTheDocument();
			unmount();
		}
	});

	it("renders the fixed connection summary without scopes for github", () => {
		render(
			<ProviderSummaryPanel
				form={form({ providerKind: "github", scopes: "custom" })}
				provider={provider({ callback_url: null })}
				providerKinds={[githubKind]}
				selectedKind={githubKind}
			/>,
		);

		expect(
			screen.getByText("admin.externalAuth.fixedConnection.github.summary"),
		).toBeInTheDocument();
		expect(screen.queryByText("admin.externalAuth.scopes")).toBeNull();
		expect(
			screen.getByText("admin.externalAuth.callbackUrlUnavailable"),
		).toBeInTheDocument();
	});
});

describe("ProviderKindPanel", () => {
	it("renders nothing when no provider kinds are available", () => {
		const { container } = render(
			<ProviderKindPanel
				form={form()}
				onCreateStepChange={vi.fn()}
				onProviderKindChange={vi.fn()}
				providerKinds={[]}
			/>,
		);
		expect(container.querySelectorAll("button")).toHaveLength(0);
	});
});
