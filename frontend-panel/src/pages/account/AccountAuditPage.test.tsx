import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const captured = vi.hoisted(() => ({
	props: null as Record<string, unknown> | null,
}));
const listAuditLogs = vi.hoisted(() => vi.fn());

vi.mock("@/components/audit/AuditLogPage", () => ({
	AuditLogPage: (props: Record<string, unknown>) => {
		captured.props = props;
		return <div data-testid="audit-log-page" />;
	},
}));

vi.mock("@/services/accountService", () => ({
	accountService: { listAuditLogs },
}));

import AccountAuditPage from "./AccountAuditPage";

describe("AccountAuditPage", () => {
	it("wires the account audit service into the shared log page", async () => {
		render(<AccountAuditPage />);
		expect(screen.getByTestId("audit-log-page")).toBeInTheDocument();
		const props = captured.props as {
			list: (
				query: Record<string, unknown>,
				signal: AbortSignal,
			) => Promise<unknown>;
			showActor: boolean;
			translationPrefix: string;
		};
		expect(props.showActor).toBe(false);
		expect(props.translationPrefix).toBe("account.auditPage");

		const controller = new AbortController();
		listAuditLogs.mockResolvedValue({ items: [], total: 0 });
		await props.list({ limit: 10, action: "user_login" }, controller.signal);
		expect(listAuditLogs).toHaveBeenCalledWith(
			{ limit: 10, action: "user_login" },
			controller.signal,
		);
	});
});
