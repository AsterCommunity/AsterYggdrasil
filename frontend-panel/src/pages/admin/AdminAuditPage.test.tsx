import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const captured = vi.hoisted(() => ({
	props: null as Record<string, unknown> | null,
}));
const list = vi.hoisted(() => vi.fn());
const exportCsv = vi.hoisted(() => vi.fn());

vi.mock("@/components/audit/AuditLogPage", () => ({
	AuditLogPage: (props: Record<string, unknown>) => {
		captured.props = props;
		return <div data-testid="audit-log-page" />;
	},
}));

vi.mock("@/services/adminService", () => ({
	adminAuditService: { export: exportCsv, list },
}));

import AdminAuditPage from "./AdminAuditPage";

describe("AdminAuditPage", () => {
	it("wires the admin audit service and CSV export into the shared log page", async () => {
		render(<AdminAuditPage />);
		expect(screen.getByTestId("audit-log-page")).toBeInTheDocument();
		const props = captured.props as {
			exportCsv: unknown;
			list: (
				query: Record<string, unknown>,
				signal: AbortSignal,
			) => Promise<unknown>;
			showActor: boolean;
			translationPrefix: string;
		};
		expect(props.showActor).toBe(true);
		expect(props.translationPrefix).toBe("admin.auditPage");
		expect(props.exportCsv).toBe(exportCsv);

		const controller = new AbortController();
		list.mockResolvedValue({ items: [], total: 0 });
		await props.list({ limit: 20, actor_id: 7 }, controller.signal);
		expect(list).toHaveBeenCalledWith(
			{ limit: 20, actor_id: 7 },
			controller.signal,
		);
	});
});
