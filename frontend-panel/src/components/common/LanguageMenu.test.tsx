import { fireEvent, render, screen } from "@testing-library/react";
import { cloneElement, type ReactElement, type ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const mockState = vi.hoisted(() => ({
	changeLanguage: vi.fn(),
	language: "en-US",
	persistLanguagePreference: vi.fn(),
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: {
			changeLanguage: mockState.changeLanguage,
			language: mockState.language,
		},
		t: (key: string) => key,
	}),
}));

vi.mock("@/i18n", () => ({
	persistLanguagePreference: mockState.persistLanguagePreference,
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-testid={`icon-${name}`} />,
}));

vi.mock("@/components/ui/dropdown-menu", () => ({
	DropdownMenu: ({ children }: { children: ReactNode }) => (
		<div>{children}</div>
	),
	DropdownMenuTrigger: ({
		render,
		children,
	}: {
		render: ReactElement;
		children: ReactNode;
	}) => cloneElement(render, {}, children),
	DropdownMenuContent: ({ children }: { children: ReactNode }) => (
		<div>{children}</div>
	),
	DropdownMenuItem: ({
		children,
		onClick,
	}: {
		children: ReactNode;
		onClick?: () => void;
	}) => (
		<button type="button" role="menuitem" onClick={onClick}>
			{children}
		</button>
	),
}));

import { LanguageMenu } from "./LanguageMenu";

describe("LanguageMenu", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		mockState.language = "en-US";
	});

	it("shows the active language and persists a new choice", () => {
		render(<LanguageMenu compactOnMobile />);
		expect(
			screen.getByRole("button", { name: "login.language" }),
		).toHaveTextContent("login.languageEn");
		fireEvent.click(screen.getByRole("menuitem", { name: "login.languageZh" }));
		expect(mockState.persistLanguagePreference).toHaveBeenCalledWith("zh-CN");
		expect(mockState.changeLanguage).toHaveBeenCalledWith("zh-CN");
	});

	it("does not re-persist when choosing the current language", () => {
		mockState.language = "zh-CN";
		render(<LanguageMenu />);
		expect(
			screen.getByRole("button", { name: "login.language" }),
		).toHaveTextContent("login.languageZh");
		expect(screen.getByTestId("icon-Check")).toBeInTheDocument();
		fireEvent.click(screen.getByRole("menuitem", { name: "login.languageZh" }));
		expect(mockState.persistLanguagePreference).not.toHaveBeenCalled();
		expect(mockState.changeLanguage).not.toHaveBeenCalled();
	});
});
