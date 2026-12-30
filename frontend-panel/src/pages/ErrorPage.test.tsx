import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ErrorPage from "./ErrorPage";

const routeError = vi.hoisted(() => ({ value: null as unknown }));
const navigate = vi.hoisted(() => vi.fn());
const goToLandingPage = vi.hoisted(() => vi.fn());

vi.mock("react-router-dom", async (importOriginal) => {
	const actual = await importOriginal<typeof import("react-router-dom")>();
	return {
		...actual,
		useNavigate: () => navigate,
		useRouteError: () => routeError.value,
	};
});

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/layout/PublicEntryShell", () => ({
	PublicEntryShell: ({ children }: { children: React.ReactNode }) => (
		<div>{children}</div>
	),
}));

vi.mock("@/components/layout/PublicFooter", () => ({
	PublicFooter: () => null,
}));

vi.mock("@/hooks/usePageTitle", () => ({
	usePageTitle: vi.fn(),
}));

vi.mock("@/lib/landing", () => ({
	goToLandingPage: (...args: unknown[]) => goToLandingPage(...args),
}));

function renderErrorPage() {
	return render(
		<MemoryRouter>
			<ErrorPage />
		</MemoryRouter>,
	);
}

describe("ErrorPage", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		routeError.value = null;
	});

	it("renders a 404 route error with expandable details and back navigation", () => {
		routeError.value = {
			data: null,
			internal: false,
			status: 404,
			statusText: "Not Found",
		};
		renderErrorPage();

		expect(screen.getByText("errorPage.notFoundTitle")).toBeInTheDocument();
		expect(screen.getByText("ERR_404_NOT_FOUND")).toBeInTheDocument();
		expect(screen.getByText("404")).toBeInTheDocument();
		expect(screen.getByText("404 Not Found")).toBeInTheDocument();

		const toggle = screen.getByRole("button", {
			name: /errorPage\.detailExpand/,
		});
		expect(toggle).toHaveAttribute("aria-expanded", "false");
		fireEvent.click(toggle);
		expect(toggle).toHaveAttribute("aria-expanded", "true");
		expect(toggle).toHaveTextContent("errorPage.detailCollapse");

		Object.defineProperty(window.history, "length", {
			configurable: true,
			value: 2,
		});
		fireEvent.click(
			screen.getByRole("button", { name: /errorPage\.backPrevious/ }),
		);
		expect(navigate).toHaveBeenCalledWith(-1);
	});

	it("renders generic route failures for Error instances and unknown values", () => {
		routeError.value = new Error("chunk failed");
		const { rerender } = renderErrorPage();
		expect(screen.getByText("errorPage.genericTitle")).toBeInTheDocument();
		expect(screen.getByText("ERR_ROUTE_LOAD_FAILED")).toBeInTheDocument();
		expect(screen.getByText("chunk failed")).toBeInTheDocument();
		expect(screen.getByText("ERR")).toBeInTheDocument();

		routeError.value = { unexpected: true };
		rerender(
			<MemoryRouter>
				<ErrorPage />
			</MemoryRouter>,
		);
		expect(screen.getByText("Route failed")).toBeInTheDocument();

		routeError.value = {
			data: null,
			internal: false,
			status: 500,
			statusText: "Server Error",
		};
		rerender(
			<MemoryRouter>
				<ErrorPage />
			</MemoryRouter>,
		);
		expect(screen.getByText("ERR_ROUTE_500")).toBeInTheDocument();
		expect(screen.getByText("500 Server Error")).toBeInTheDocument();
	});

	it("uses the landing fallback when there is no browser history", () => {
		routeError.value = {
			data: null,
			internal: false,
			status: 404,
			statusText: "Not Found",
		};
		const length = Object.getOwnPropertyDescriptor(window.history, "length");
		Object.defineProperty(window.history, "length", {
			configurable: true,
			value: 1,
		});
		try {
			renderErrorPage();
			fireEvent.click(
				screen.getByRole("button", { name: /errorPage\.backPrevious/ }),
			);
			expect(navigate).not.toHaveBeenCalled();
			expect(goToLandingPage).toHaveBeenCalledWith("/");
		} finally {
			if (length) Object.defineProperty(window.history, "length", length);
		}
	});
});
