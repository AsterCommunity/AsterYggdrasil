import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { TextureLibraryDisabledPanel } from "./TextureLibraryDisabledPanel";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-icon={name} />,
}));

describe("TextureLibraryDisabledPanel", () => {
	it("explains the disabled state and links back home", () => {
		const { container } = render(
			<MemoryRouter>
				<TextureLibraryDisabledPanel />
			</MemoryRouter>,
		);

		expect(
			screen.getByRole("heading", { level: 1, name: "library.disabledTitle" }),
		).toBeInTheDocument();
		expect(screen.getByText("library.disabledDescription")).toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: "errorPage.backHome" }),
		).toHaveAttribute("href", "/");
		expect(container.querySelector('[data-icon="Images"]')).toBeInTheDocument();
	});
});
