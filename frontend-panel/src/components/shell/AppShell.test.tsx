import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AppShell } from "./AppShell";

vi.mock("@/components/layout/AppLayout", () => ({
	AppLayout: ({ scope }: { scope: string }) => (
		<div data-testid="app-layout" data-scope={scope} />
	),
}));

describe("AppShell", () => {
	it("forwards the account scope to the app layout", () => {
		render(<AppShell scope="account" />);
		expect(screen.getByTestId("app-layout")).toHaveAttribute(
			"data-scope",
			"account",
		);
	});

	it("forwards the admin scope to the app layout", () => {
		render(<AppShell scope="admin" />);
		expect(screen.getByTestId("app-layout")).toHaveAttribute(
			"data-scope",
			"admin",
		);
	});
});
