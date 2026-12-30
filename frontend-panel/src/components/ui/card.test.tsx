import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PageShell } from "@/components/common/PageShell";
import {
	Card,
	CardAction,
	CardContent,
	CardDescription,
	CardFooter,
	CardHeader,
	CardTitle,
} from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";

describe("Card primitives", () => {
	it("render all card slots with their data attributes", () => {
		render(
			<Card className="custom-card" size="sm">
				<CardHeader>
					<CardTitle>Title</CardTitle>
					<CardDescription>Description</CardDescription>
					<CardAction>Action</CardAction>
				</CardHeader>
				<CardContent>Content</CardContent>
				<CardFooter>Footer</CardFooter>
			</Card>,
		);
		expect(screen.getByText("Title")).toBeInTheDocument();
		expect(screen.getByText("Description")).toBeInTheDocument();
		expect(screen.getByText("Action")).toBeInTheDocument();
		expect(screen.getByText("Content")).toBeInTheDocument();
		expect(screen.getByText("Footer")).toBeInTheDocument();
		expect(document.querySelector('[data-slot="card"]')).toHaveAttribute(
			"data-size",
			"sm",
		);
		expect(document.querySelector('[data-slot="card"]')).toHaveClass(
			"custom-card",
		);
	});

	it("renders Separator orientations", () => {
		const { container } = render(
			<>
				<Separator />
				<Separator orientation="vertical" />
			</>,
		);
		const separators = container.querySelectorAll('[data-slot="separator"]');
		expect(separators).toHaveLength(2);
		expect(separators[0]).toHaveAttribute("data-orientation", "horizontal");
		expect(separators[1]).toHaveAttribute("data-orientation", "vertical");
	});
});

describe("PageShell", () => {
	it("renders title, description, actions and children", () => {
		render(
			<PageShell
				title="Page title"
				description="Page description"
				actions={<button type="button">Refresh</button>}
			>
				<div>Body</div>
			</PageShell>,
		);
		expect(
			screen.getByRole("heading", { name: "Page title" }),
		).toBeInTheDocument();
		expect(screen.getByText("Page description")).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Refresh" })).toBeInTheDocument();
		expect(screen.getByText("Body")).toBeInTheDocument();
	});
});
