import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const authServiceMock = vi.hoisted(() => ({
	listPasskeysPage: vi.fn(),
	sessionsPage: vi.fn(),
}));

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string, values?: Record<string, unknown>) =>
			values ? `${key}:${JSON.stringify(values)}` : key,
	}),
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-testid={`icon-${name}`} />,
}));

import { createAuthUser } from "@/test/fixtures";
import { SecuritySummaryCard } from "./SecuritySummaryCard";

function clickClosestButton(element: Element | undefined) {
	const button = element?.closest("button");
	if (!button) throw new Error("Expected a button ancestor");
	fireEvent.click(button);
}

describe("SecuritySummaryCard", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		authServiceMock.listPasskeysPage.mockResolvedValue({ total: 2 } as never);
		authServiceMock.sessionsPage.mockResolvedValue({ total: 5 } as never);
	});

	it("loads passkey/session totals, shows completion state, and navigates", async () => {
		const onNavigate = vi.fn();
		render(
			<SecuritySummaryCard onNavigate={onNavigate} user={createAuthUser()} />,
		);

		await waitFor(() =>
			expect(
				screen.getByText(
					'personalSettings.statusCompleted:{"completed":4,"total":4}',
				),
			).toBeInTheDocument(),
		);
		expect(
			screen.getByText('personalSettings.statusPasskeysAdded:{"count":2}'),
		).toBeInTheDocument();
		expect(
			screen.getAllByText('personalSettings.statusSessionsCount:{"count":5}')
				.length,
		).toBeGreaterThan(0);

		clickClosestButton(screen.getByText("personalSettings.statusPasswordSet"));
		expect(onNavigate).toHaveBeenCalledWith("security");
		clickClosestButton(
			screen.getByText('personalSettings.statusPasskeysAdded:{"count":2}'),
		);
		expect(onNavigate).toHaveBeenCalledWith("passkeys");
		clickClosestButton(
			screen.getAllByText(
				'personalSettings.statusSessionsCount:{"count":5}',
			)[0],
		);
		expect(onNavigate).toHaveBeenCalledWith("sessions");
	});

	it("falls back to zero counts when both summary requests fail and shows missing states", async () => {
		authServiceMock.listPasskeysPage.mockRejectedValue(new Error("offline"));
		authServiceMock.sessionsPage.mockRejectedValue(new Error("offline"));
		const user = {
			...createAuthUser(),
			email_standing: "unchecked" as const,
			has_password: false,
		};
		render(<SecuritySummaryCard onNavigate={vi.fn()} user={user} />);

		await waitFor(() =>
			expect(
				screen.getByText(
					'personalSettings.statusCompleted:{"completed":0,"total":4}',
				),
			).toBeInTheDocument(),
		);
		expect(
			screen.getAllByText("personalSettings.statusPasswordMissing").length,
		).toBeGreaterThan(0);
		expect(
			screen.getAllByText("personalSettings.statusPasskeysMissing").length,
		).toBeGreaterThan(0);
		expect(
			screen.getAllByText("personalSettings.statusSessionsNone").length,
		).toBeGreaterThan(0);
	});
});
