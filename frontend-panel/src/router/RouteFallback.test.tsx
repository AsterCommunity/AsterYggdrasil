import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
	AdminRouteFallback,
	AppRouteFallback,
	AuthRouteFallback,
	PublicRouteFallback,
} from "./RouteFallback";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/router/Loading", () => ({
	Loading: ({ surface }: { surface?: string }) => (
		<div data-testid="loading" data-surface={surface} />
	),
}));

describe("route fallbacks", () => {
	it("renders an accessible app skeleton", () => {
		const { container } = render(<AppRouteFallback />);
		expect(screen.getByText("common.loading")).toHaveClass("sr-only");
		expect(container.querySelector('[aria-hidden="true"]')).toBeInTheDocument();
	});

	it("renders an accessible admin skeleton", () => {
		const { container } = render(<AdminRouteFallback />);
		expect(screen.getByText("common.loading")).toHaveClass("sr-only");
		expect(container.querySelector('[aria-hidden="true"]')).toBeInTheDocument();
	});

	it("uses the shared public-surface loading state for public and auth routes", () => {
		const { unmount } = render(<PublicRouteFallback />);
		expect(screen.getByTestId("loading")).toHaveAttribute(
			"data-surface",
			"public",
		);
		unmount();

		render(<AuthRouteFallback />);
		expect(screen.getByTestId("loading")).toHaveAttribute(
			"data-surface",
			"public",
		);
	});
});
