import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { LegalPage } from "./LegalPage";
import PrivacyPage from "./PrivacyPage";
import TermsPage from "./TermsPage";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/layout/PublicEntryShell", () => ({
	PublicEntryShell: ({
		children,
		title,
	}: {
		children: React.ReactNode;
		title: string;
	}) => (
		<div>
			<h1>{title}</h1>
			{children}
		</div>
	),
}));

vi.mock("@/components/layout/PublicFooter", () => ({
	PublicFooter: () => null,
}));

vi.mock("@/hooks/usePageTitle", () => ({
	usePageTitle: vi.fn(),
}));

function renderPage(element: React.ReactNode) {
	return render(<MemoryRouter>{element}</MemoryRouter>);
}

describe("LegalPage", () => {
	it("renders terms sections and navigation anchors", () => {
		renderPage(<TermsPage />);
		expect(screen.getByText("legal.tos.heading")).toBeInTheDocument();
		expect(screen.getAllByRole("article").length).toBeGreaterThan(5);
		expect(
			screen.getAllByRole("link", { name: /legal\.tos\.sections/ }).length,
		).toBe(screen.getAllByRole("article").length);
		expect(document.getElementById("scope")).toBeInTheDocument();
		expect(screen.getByRole("link", { name: "nav.home" })).toHaveAttribute(
			"href",
			"/",
		);
	});

	it("renders privacy sections through the shared legal page component", () => {
		renderPage(<PrivacyPage />);
		expect(screen.getByText("legal.privacy.heading")).toBeInTheDocument();
		expect(document.getElementById("collected")).toBeInTheDocument();
		const { unmount } = renderPage(<LegalPage kind="tos" />);
		expect(screen.getByText("legal.tos.heading")).toBeInTheDocument();
		unmount();
	});
});
