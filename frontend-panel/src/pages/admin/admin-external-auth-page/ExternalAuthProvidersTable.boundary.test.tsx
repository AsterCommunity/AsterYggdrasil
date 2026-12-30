import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import type {
	AdminExternalAuthProviderInfo,
	ExternalAuthProviderKindInfo,
} from "@/types/api";
import {
	ExternalAuthProvidersTableHeader,
	ExternalAuthProvidersTableRow,
} from "./ExternalAuthProvidersTable";

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name, className }: { name: string; className?: string }) => (
		<span data-icon={name} className={className} />
	),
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
			const suffix =
				values && Object.keys(values).length > 0
					? ` ${JSON.stringify(values)}`
					: "";
			return `${key}${suffix}`;
		},
	}),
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
		created_at: "2026-06-21T00:00:00Z",
		display_name: "Corporate OIDC",
		enabled: true,
		id: 5,
		issuer_url: "https://id.example.com",
		key: "corporate",
		options: {},
		options_unreadable: false,
		protocol: "oidc",
		provider_kind: "oidc",
		status: "enabled",
		updated_at: "2026-06-21T00:00:00Z",
		...overrides,
	} as AdminExternalAuthProviderInfo;
}

function renderRow(
	target: AdminExternalAuthProviderInfo = provider(),
	options: {
		deletingId?: number | null;
		onCopyCallbackUrl?: ReturnType<typeof vi.fn>;
		onEdit?: ReturnType<typeof vi.fn>;
		onRequestDelete?: ReturnType<typeof vi.fn>;
		onTestProvider?: ReturnType<typeof vi.fn>;
		testingId?: number | null;
	} = {},
) {
	const onCopyCallbackUrl = options.onCopyCallbackUrl ?? vi.fn();
	const onEdit = options.onEdit ?? vi.fn();
	const onRequestDelete = options.onRequestDelete ?? vi.fn();
	const onTestProvider = options.onTestProvider ?? vi.fn();
	render(
		<TooltipProvider>
			<table>
				<tbody>
					<ExternalAuthProvidersTableRow
						deletingId={options.deletingId ?? null}
						onCopyCallbackUrl={onCopyCallbackUrl}
						onEdit={onEdit}
						onRequestDelete={onRequestDelete}
						onTestProvider={onTestProvider}
						provider={target}
						providerKinds={[oidcKind]}
						testingId={options.testingId ?? null}
					/>
				</tbody>
			</table>
		</TooltipProvider>,
	);
	return {
		onCopyCallbackUrl,
		onEdit,
		onRequestDelete,
		onTestProvider,
		row: screen.getByRole("row"),
	};
}

describe("ExternalAuthProvidersTableHeader", () => {
	it("renders the provider table headings", () => {
		render(
			<TooltipProvider>
				<table>
					<ExternalAuthProvidersTableHeader />
				</table>
			</TooltipProvider>,
		);

		for (const heading of [
			"admin.externalAuth.table.provider",
			"admin.externalAuth.table.endpoint",
			"admin.externalAuth.table.status",
			"admin.externalAuth.table.actions",
		]) {
			expect(screen.getByText(heading)).toBeInTheDocument();
		}
	});
});

describe("ExternalAuthProvidersTableRow", () => {
	it("renders provider identity, endpoint, status, and metadata", () => {
		const { row } = renderRow(
			provider({
				options_unreadable: true,
				updated_at: "2026-06-21T00:00:00Z",
			}),
		);

		expect(within(row).getByText("Corporate OIDC")).toBeInTheDocument();
		expect(within(row).getByText("OpenID Connect")).toBeInTheDocument();
		expect(within(row).getByText("corporate")).toBeInTheDocument();
		expect(within(row).getByText("https://id.example.com")).toBeInTheDocument();
		expect(
			within(row).getByText("admin.externalAuth.enabled"),
		).toBeInTheDocument();
		expect(
			within(row).getByText("admin.externalAuth.optionsUnreadable"),
		).toHaveAttribute("title", "admin.externalAuth.optionsUnreadableDesc");
		expect(within(row).getByText("oidc")).toBeInTheDocument();
		expect(
			within(row).getByText("admin.externalAuth.table.updatedAtPrefix"),
		).toBeInTheDocument();
		expect(within(row).getByTitle("2026-06-21T00:00:00Z")).toHaveAttribute(
			"datetime",
			"2026-06-21T00:00:00Z",
		);
	});

	it("falls back through endpoint fields and to the no-endpoint copy", () => {
		const { unmount } = render(
			<TooltipProvider>
				<table>
					<tbody>
						<ExternalAuthProvidersTableRow
							deletingId={null}
							onCopyCallbackUrl={vi.fn()}
							onEdit={vi.fn()}
							onRequestDelete={vi.fn()}
							onTestProvider={vi.fn()}
							provider={provider({
								authorization_url: "https://id.example.com/authorize",
								issuer_url: null,
								provider_kind: "generic_oauth2",
								enabled: false,
							})}
							providerKinds={[oidcKind]}
							testingId={null}
						/>
					</tbody>
				</table>
			</TooltipProvider>,
		);
		const authRow = screen.getByRole("row");
		expect(
			within(authRow).getByText("https://id.example.com/authorize"),
		).toBeInTheDocument();
		expect(
			within(authRow).getByText("admin.externalAuth.disabled"),
		).toBeInTheDocument();
		expect(within(authRow).getByText("Generic OAuth2")).toBeInTheDocument();
		unmount();

		renderRow(
			provider({
				authorization_url: null,
				issuer_url: null,
				options_unreadable: false,
				token_url: null,
				userinfo_url: null,
			}),
		);
		expect(
			screen.getByText("admin.externalAuth.table.noEndpoint"),
		).toBeInTheDocument();
	});

	it("opens edit on row click and Enter/Space keydown", () => {
		const { onEdit, row } = renderRow();

		fireEvent.click(row);
		expect(onEdit).toHaveBeenCalledWith(expect.objectContaining({ id: 5 }));

		onEdit.mockClear();
		fireEvent.keyDown(row, { key: "Enter" });
		expect(onEdit).toHaveBeenCalledTimes(1);

		onEdit.mockClear();
		fireEvent.keyDown(row, { key: " " });
		expect(onEdit).toHaveBeenCalledTimes(1);

		onEdit.mockClear();
		fireEvent.keyDown(row, { key: "Escape" });
		expect(onEdit).not.toHaveBeenCalled();
	});

	it("invokes copy, test, and delete actions and ignores row edit from the actions cell", () => {
		const { onCopyCallbackUrl, onEdit, onRequestDelete, onTestProvider, row } =
			renderRow();

		const copyButton = screen.getByRole("button", {
			name: "admin.externalAuth.copyCallback",
		});
		fireEvent.click(copyButton);
		expect(onCopyCallbackUrl).toHaveBeenCalledWith(
			"https://ygg.example.com/api/v1/auth/external-auth/callback",
		);

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.test" }),
		);
		expect(onTestProvider).toHaveBeenCalledWith(
			expect.objectContaining({ id: 5 }),
		);

		fireEvent.click(
			screen.getByRole("button", { name: "admin.externalAuth.delete" }),
		);
		expect(onRequestDelete).toHaveBeenCalledWith(
			expect.objectContaining({ id: 5 }),
		);
		expect(onEdit).not.toHaveBeenCalled();

		const actionsCell = copyButton.closest("td") as HTMLElement;
		fireEvent.click(actionsCell);
		fireEvent.keyDown(actionsCell, { key: "Enter" });
		expect(onEdit).not.toHaveBeenCalled();

		fireEvent.click(within(row).getByText("Corporate OIDC"));
		expect(onEdit).toHaveBeenCalledTimes(1);
	});

	it("disables copy when the callback URL is unavailable", () => {
		const { onCopyCallbackUrl } = renderRow(provider({ callback_url: null }));

		const copyButton = screen.getByRole("button", {
			name: "admin.externalAuth.copyCallback",
		});
		expect(copyButton).toBeDisabled();
		fireEvent.click(copyButton);
		expect(onCopyCallbackUrl).not.toHaveBeenCalled();
	});

	it("ignores row activation and disables all actions while deleting", () => {
		const { onCopyCallbackUrl, onEdit, onRequestDelete, onTestProvider, row } =
			renderRow(provider(), { deletingId: 5 });

		fireEvent.click(row);
		fireEvent.keyDown(row, { key: "Enter" });
		expect(onEdit).not.toHaveBeenCalled();

		for (const name of [
			"admin.externalAuth.copyCallback",
			"admin.externalAuth.test",
			"admin.externalAuth.delete",
		]) {
			expect(screen.getByRole("button", { name })).toBeDisabled();
		}
		expect(
			screen
				.getByRole("button", { name: "admin.externalAuth.delete" })
				.querySelector('[data-icon="Spinner"]'),
		).toBeInTheDocument();
		expect(onCopyCallbackUrl).not.toHaveBeenCalled();
		expect(onRequestDelete).not.toHaveBeenCalled();
		expect(onTestProvider).not.toHaveBeenCalled();
	});

	it("disables actions and shows the testing spinner while a test runs", () => {
		const { row } = renderRow(provider(), { testingId: 5 });

		fireEvent.click(row);
		expect(
			screen.getByRole("button", { name: "admin.externalAuth.test" }),
		).toBeDisabled();
		expect(
			screen
				.getByRole("button", { name: "admin.externalAuth.test" })
				.querySelector('[data-icon="Spinner"]'),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "admin.externalAuth.copyCallback" }),
		).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "admin.externalAuth.delete" }),
		).toBeDisabled();
	});
});
