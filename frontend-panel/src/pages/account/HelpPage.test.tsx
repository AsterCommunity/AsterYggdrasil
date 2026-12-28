import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import "@/i18n";
import HelpPage from "./HelpPage";

describe("HelpPage", () => {
	it("renders the launcher setup card and the common questions", () => {
		render(
			<MemoryRouter>
				<HelpPage />
			</MemoryRouter>,
		);

		expect(
			screen.getByRole("heading", { level: 1, name: "Help & guide" }),
		).toBeInTheDocument();
		expect(screen.getByText("Add this site to your launcher")).toBeVisible();
		expect(
			screen.getByRole("button", { name: "Copy API Root" }),
		).toBeInTheDocument();
		expect(
			screen.getByRole("heading", { name: "Common questions" }),
		).toBeInTheDocument();
		expect(
			screen.getByText("How do I create or rename a Minecraft identity?"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: /Open Player identities/ }),
		).toHaveAttribute("href", "/app/account/profiles");
		expect(
			screen.getByRole("link", { name: /Open the wardrobe/ }),
		).toHaveAttribute("href", "/app/account/wardrobe");
		expect(
			screen.getByRole("link", { name: /Browse the library/ }),
		).toHaveAttribute("href", "/textures");
		expect(
			screen.getByRole("link", { name: /Open Account & security/ }),
		).toHaveAttribute("href", "/app/account/settings#security");
		expect(screen.getByRole("link", { name: /Player docs/ })).toHaveAttribute(
			"href",
			"https://yggdrasil.docs.astercosm.com/players/",
		);
	});
});
