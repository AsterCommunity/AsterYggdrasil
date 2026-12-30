import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PageShell } from "./PageShell";

describe("PageShell", () => {
	it("renders title, description, and children without actions", () => {
		const { container } = render(
			<PageShell description="Page description" title="Page title">
				<p>Body content</p>
			</PageShell>,
		);

		expect(
			screen.getByRole("heading", { level: 1, name: "Page title" }),
		).toBeInTheDocument();
		expect(screen.getByText("Page description")).toBeInTheDocument();
		expect(screen.getByText("Body content")).toBeInTheDocument();
		expect(container.querySelector("header > div + div")).toBeNull();
	});

	it("renders action elements when provided", () => {
		render(
			<PageShell
				actions={<button type="button">Create</button>}
				description="Page description"
				title="Page title"
			>
				<div>Body</div>
			</PageShell>,
		);

		expect(screen.getByRole("button", { name: "Create" })).toBeInTheDocument();
	});
});
