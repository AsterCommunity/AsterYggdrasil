import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { JsonPanel } from "./JsonPanel";

describe("JsonPanel", () => {
	it("renders undefined, null, string, and structured values", () => {
		const { rerender, container } = render(
			<JsonPanel title="Raw result" value={undefined} />,
		);
		expect(screen.getByText("Raw result")).toBeInTheDocument();
		expect(screen.getByText("No response yet")).toBeInTheDocument();
		expect(container.querySelector('[data-slot="card"]')).toHaveAttribute(
			"data-size",
			"sm",
		);

		rerender(<JsonPanel value={null} />);
		expect(screen.getByText("No response yet")).toBeInTheDocument();

		rerender(<JsonPanel value="plain text" />);
		expect(screen.getByText("plain text")).toBeInTheDocument();

		rerender(<JsonPanel value={{ ok: true, count: 2 }} />);
		expect(screen.getByText(/"ok": true/)).toBeInTheDocument();
	});

	it("prefers error output and shows loading state", () => {
		const { rerender } = render(
			<JsonPanel error="Request failed" loading value={{ ignored: true }} />,
		);
		expect(screen.getByText("Request failed")).toBeInTheDocument();
		expect(screen.getByText("Result")).toBeInTheDocument();
		expect(document.querySelector(".animate-spin")).toBeInTheDocument();

		rerender(<JsonPanel error={null} loading={false} value={undefined} />);
		expect(screen.queryByText("Request failed")).not.toBeInTheDocument();
	});
});
