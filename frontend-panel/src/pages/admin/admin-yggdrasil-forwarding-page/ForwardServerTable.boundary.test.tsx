import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { AdminYggdrasilSessionForwardServerInfo } from "@/types/api";
import {
	ForwardServerRow,
	ForwardServerTableHeader,
} from "./ForwardServerTable";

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
			const suffix =
				values && Object.keys(values).length > 0
					? ` ${JSON.stringify(values)}`
					: "";
			return `${key}${suffix}`;
		},
	}),
}));

function server(
	overrides: Partial<AdminYggdrasilSessionForwardServerInfo> = {},
): AdminYggdrasilSessionForwardServerInfo {
	return {
		base_url: "https://remote.example.com/yggdrasil",
		created_at: "2026-06-20T00:00:00Z",
		deletable: true,
		display_name: "Remote Yggdrasil",
		enabled: true,
		id: 2,
		last_checked_at: "2026-06-20T00:10:00Z",
		last_failure_at: null,
		last_failure_message: null,
		last_success_at: "2026-06-20T00:10:00Z",
		local: false,
		priority: 100,
		provider_kind: "remote",
		texture_forward_enabled: true,
		timeout_ms: 1500,
		updated_at: "2026-06-20T00:00:00Z",
		weight: 10,
		...overrides,
	};
}

function renderRow(
	target: AdminYggdrasilSessionForwardServerInfo,
	overrides: {
		onDelete?: ReturnType<typeof vi.fn>;
		onEdit?: ReturnType<typeof vi.fn>;
		onPatch?: ReturnType<typeof vi.fn>;
		updating?: boolean;
	} = {},
) {
	const onDelete = overrides.onDelete ?? vi.fn();
	const onEdit = overrides.onEdit ?? vi.fn();
	const onPatch = overrides.onPatch ?? vi.fn();
	render(
		<TooltipProvider>
			<table>
				<tbody>
					<ForwardServerRow
						onDelete={onDelete}
						onEdit={onEdit}
						onPatch={onPatch}
						server={target}
						updating={overrides.updating ?? false}
					/>
				</tbody>
			</table>
		</TooltipProvider>,
	);
	return {
		onDelete,
		onEdit,
		onPatch,
		row: screen.getByRole("row"),
	};
}

describe("ForwardServerTableHeader", () => {
	it("renders the column headings", () => {
		render(
			<TooltipProvider>
				<table>
					<ForwardServerTableHeader />
				</table>
			</TooltipProvider>,
		);

		for (const heading of [
			"admin.yggdrasilForwarding.server",
			"admin.yggdrasilForwarding.order",
			"admin.yggdrasilForwarding.state",
			"admin.yggdrasilForwarding.lastCheck",
			"admin.yggdrasilForwarding.actions",
		]) {
			expect(screen.getByText(heading)).toBeInTheDocument();
		}
	});
});

describe("ForwardServerRow", () => {
	it("renders a remote server with badges, metrics, and health state", () => {
		const { row } = renderRow(server());

		expect(within(row).getByText("Remote Yggdrasil")).toBeInTheDocument();
		expect(within(row).getAllByText("admin.common.enabled")).toHaveLength(2);
		expect(
			within(row).getByText("admin.yggdrasilForwarding.provider.remote"),
		).toBeInTheDocument();
		expect(
			within(row).queryByText("admin.yggdrasilForwarding.testing"),
		).not.toBeInTheDocument();
		expect(within(row).getByText("#2")).toBeInTheDocument();
		expect(
			within(row).getByText("https://remote.example.com/yggdrasil"),
		).toHaveAttribute("title", "https://remote.example.com/yggdrasil");
		expect(
			within(row).getByText("admin.yggdrasilForwarding.priority: 100"),
		).toBeInTheDocument();
		expect(
			within(row).getByText("admin.yggdrasilForwarding.weight: 10"),
		).toBeInTheDocument();
		expect(
			within(row).getByText("admin.yggdrasilForwarding.timeout: 1500 ms"),
		).toBeInTheDocument();
		expect(
			within(row).getByText("admin.yggdrasilForwarding.health.ok"),
		).toBeInTheDocument();
	});

	it("renders local, disabled, pending, and mojang testing variants", () => {
		const { unmount } = render(
			<TooltipProvider>
				<table>
					<tbody>
						<ForwardServerRow
							onDelete={vi.fn()}
							onEdit={vi.fn()}
							onPatch={vi.fn()}
							server={server({
								base_url: null,
								deletable: false,
								display_name: "AsterYggdrasil",
								enabled: false,
								id: 1,
								last_checked_at: null,
								last_success_at: null,
								local: true,
								provider_kind: "local",
								texture_forward_enabled: false,
							})}
							updating={false}
						/>
					</tbody>
				</table>
			</TooltipProvider>,
		);
		const localRow = screen.getByRole("row");
		expect(within(localRow).getAllByText("admin.common.disabled")).toHaveLength(
			2,
		);
		expect(
			within(localRow).getByText("admin.yggdrasilForwarding.provider.local"),
		).toBeInTheDocument();
		expect(
			within(localRow).getByText("admin.yggdrasilForwarding.localBaseUrl"),
		).toBeInTheDocument();
		expect(
			within(localRow).getByText("admin.yggdrasilForwarding.health.pending"),
		).toBeInTheDocument();
		expect(
			within(localRow).getByText("admin.yggdrasilForwarding.neverChecked"),
		).toBeInTheDocument();
		expect(
			within(localRow).getByRole("switch", {
				name: "admin.yggdrasilForwarding.textureForward",
			}),
		).toHaveAttribute("aria-disabled", "true");
		expect(
			within(localRow).getByRole("button", {
				name: "admin.yggdrasilForwarding.deleteAction",
			}),
		).toBeDisabled();
		unmount();

		render(
			<TooltipProvider>
				<table>
					<tbody>
						<ForwardServerRow
							onDelete={vi.fn()}
							onEdit={vi.fn()}
							onPatch={vi.fn()}
							server={server({
								display_name: "Mojang",
								last_failure_at: "2026-06-20T00:20:00Z",
								last_failure_message: "upstream timeout",
								last_success_at: null,
							})}
							updating={false}
						/>
					</tbody>
				</table>
			</TooltipProvider>,
		);
		const failureRow = screen.getByRole("row");
		expect(
			within(failureRow).getByText("admin.yggdrasilForwarding.testing"),
		).toBeInTheDocument();
		expect(
			within(failureRow).getByText("admin.yggdrasilForwarding.health.failed"),
		).toBeInTheDocument();
		expect(
			within(failureRow).getByText("upstream timeout"),
		).toBeInTheDocument();
	});

	it("treats endpoint_kind=mojang_session as a testing server", () => {
		renderRow(
			server({
				display_name: "Custom endpoint",
				endpoint_kind: "mojang_session",
			} as Partial<AdminYggdrasilSessionForwardServerInfo>),
		);

		expect(
			screen.getByText("admin.yggdrasilForwarding.testing"),
		).toBeInTheDocument();
	});

	it("opens edit on row click and on Enter/Space keydown", () => {
		const { onEdit, row } = renderRow(server());

		fireEvent.click(row);
		expect(onEdit).toHaveBeenCalledWith(expect.objectContaining({ id: 2 }));

		onEdit.mockClear();
		fireEvent.keyDown(row, { key: "Enter" });
		expect(onEdit).toHaveBeenCalledTimes(1);

		onEdit.mockClear();
		fireEvent.keyDown(row, { key: " " });
		expect(onEdit).toHaveBeenCalledTimes(1);

		onEdit.mockClear();
		fireEvent.keyDown(row, { key: "Tab" });
		expect(onEdit).not.toHaveBeenCalled();
	});

	it("invokes edit, delete, and patch callbacks without triggering row edit from controls", () => {
		const { onDelete, onEdit, onPatch } = renderRow(server());

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.yggdrasilForwarding.editAction",
			}),
		);
		expect(onEdit).toHaveBeenCalledTimes(1);

		fireEvent.click(
			screen.getByRole("button", {
				name: "admin.yggdrasilForwarding.deleteAction",
			}),
		);
		expect(onDelete).toHaveBeenCalledWith(expect.objectContaining({ id: 2 }));
		expect(onEdit).toHaveBeenCalledTimes(1);

		fireEvent.click(
			screen.getByRole("switch", {
				name: "admin.yggdrasilForwarding.enabled",
			}),
		);
		expect(onPatch).toHaveBeenCalledWith({ enabled: false });

		fireEvent.click(
			screen.getByRole("switch", {
				name: "admin.yggdrasilForwarding.textureForward",
			}),
		);
		expect(onPatch).toHaveBeenCalledWith({ texture_forward_enabled: false });

		onEdit.mockClear();
		const fieldset = screen
			.getByRole("switch", { name: "admin.yggdrasilForwarding.enabled" })
			.closest("fieldset") as HTMLElement;
		fireEvent.keyDown(fieldset, { key: "Enter" });
		expect(onEdit).not.toHaveBeenCalled();
	});

	it("disables mutation controls and swaps the delete icon while updating", () => {
		renderRow(server(), { updating: true });

		expect(
			screen.getByRole("switch", {
				name: "admin.yggdrasilForwarding.enabled",
			}),
		).toHaveAttribute("aria-disabled", "true");
		expect(
			screen.getByRole("switch", {
				name: "admin.yggdrasilForwarding.textureForward",
			}),
		).toHaveAttribute("aria-disabled", "true");
		expect(
			screen.getByRole("button", {
				name: "admin.yggdrasilForwarding.deleteAction",
			}),
		).toBeDisabled();
		expect(document.querySelector('[data-icon="Spinner"]')).toBeInTheDocument();
	});
});
