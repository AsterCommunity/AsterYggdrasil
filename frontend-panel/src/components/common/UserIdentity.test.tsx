import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { UserIdentity } from "./UserIdentity";

describe("UserIdentity", () => {
	it("shows the display name with username and id on the secondary line", () => {
		render(
			<UserIdentity
				avatar={null}
				id={7}
				name="Owner Display"
				username="owner"
			/>,
		);

		expect(screen.getByText("Owner Display")).toBeInTheDocument();
		expect(screen.getByText("@owner · #7")).toBeInTheDocument();
	});

	it("omits a duplicate username and falls back to the username as display name", () => {
		render(<UserIdentity id={7} username="owner" />);

		expect(screen.getByText("owner")).toBeInTheDocument();
		expect(screen.getByText("#7")).toBeInTheDocument();
		expect(screen.queryByText("@owner")).not.toBeInTheDocument();
	});

	it("renders the fallback label when no user is available", () => {
		render(<UserIdentity fallbackLabel="Unknown uploader" />);

		expect(screen.getByText("Unknown uploader")).toBeInTheDocument();
	});
});
