import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ThemeToggleButton } from "@/components/layout/ThemeToggleButton";
import { useThemeStore } from "@/stores/themeStore";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string) => key,
	}),
}));

describe("ThemeToggleButton", () => {
	afterEach(() => {
		useThemeStore.setState({ mode: "light", resolvedTheme: "light" });
	});

	it("shows the active mode icon on the theme trigger", () => {
		useThemeStore.setState({ mode: "light", resolvedTheme: "light" });

		const { rerender } = render(<ThemeToggleButton />);

		const button = screen.getByRole("button", { name: "shell.themeAction" });
		expect(button).toHaveAttribute("data-theme-surface", "control");
		expect(button.querySelectorAll("svg")).toHaveLength(1);

		useThemeStore.setState({ mode: "dark", resolvedTheme: "dark" });
		rerender(<ThemeToggleButton />);
		expect(
			screen
				.getByRole("button", { name: "shell.themeAction" })
				.querySelectorAll("svg"),
		).toHaveLength(1);

		useThemeStore.setState({ mode: "system", resolvedTheme: "light" });
		rerender(<ThemeToggleButton />);
		expect(
			screen
				.getByRole("button", { name: "shell.themeAction" })
				.querySelectorAll("svg"),
		).toHaveLength(1);
	});

	it("offers light, dark and system options and switches the store mode", async () => {
		useThemeStore.setState({ mode: "light", resolvedTheme: "light" });
		render(<ThemeToggleButton />);

		fireEvent.click(screen.getByRole("button", { name: "shell.themeAction" }));

		const menu = document.querySelector(
			'[data-slot="dropdown-menu-content"]',
		) as HTMLElement | null;
		expect(menu).toBeTruthy();
		expect(
			screen.getByRole("menuitem", { name: "shell.theme.light" }),
		).toBeInTheDocument();
		expect(
			screen.getByRole("menuitem", { name: "shell.theme.dark" }),
		).toBeInTheDocument();
		const systemItem = screen.getByRole("menuitem", {
			name: "shell.theme.system",
		});
		expect(systemItem).toBeInTheDocument();

		fireEvent.click(screen.getByRole("menuitem", { name: "shell.theme.dark" }));
		expect(useThemeStore.getState().mode).toBe("dark");
		expect(useThemeStore.getState().resolvedTheme).toBe("dark");
	});
});
