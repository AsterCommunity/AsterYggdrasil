import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { WardrobeBindDialog } from "./WardrobeBindDialog";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string, values?: Record<string, unknown>) =>
			values ? `${key}:${JSON.stringify(values)}` : key,
	}),
}));

function profile(id: string, name: string) {
	return { id, name } as never;
}

function texture(type: "skin" | "cape" = "skin") {
	return { id: 7, name: "Texture", texture_type: type } as never;
}

function renderDialog(
	overrides: Partial<Parameters<typeof WardrobeBindDialog>[0]> = {},
) {
	const props: Parameters<typeof WardrobeBindDialog>[0] = {
		activeTexture: texture(),
		clearStateAfterClose: vi.fn(),
		dialogOpen: true,
		filteredProfiles: [profile("p1", "Steve"), profile("p2", "Alex")],
		onClose: vi.fn(),
		onProfileQueryChange: vi.fn(),
		onProfileSelect: vi.fn(),
		onSubmitBind: vi.fn(),
		profiles: [profile("p1", "Steve"), profile("p2", "Alex")],
		profileQuery: "",
		profileSkinUrls: { p1: "/textures/steve.png", p2: null },
		selectedProfileId: "p1",
		submitting: false,
		...overrides,
	};
	render(<WardrobeBindDialog {...props} />);
	return props;
}

describe("WardrobeBindDialog", () => {
	it("lists profiles, marks the selected one, and forwards search/select/bind actions", () => {
		const props = renderDialog();
		expect(
			screen.getByRole("dialog", { name: "wardrobe.bindDialogTitle" }),
		).toBeInTheDocument();
		expect(
			screen.getByText(
				'wardrobe.bindDialogDescription:{"type":"wardrobe.type.skin"}',
			),
		).toBeInTheDocument();
		expect(screen.getByTestId("wardrobe-bind-avatar-image-p1")).toHaveAttribute(
			"src",
			"/textures/steve.png",
		);
		expect(screen.getByText("profiles.selected")).toBeInTheDocument();

		fireEvent.change(
			screen.getByPlaceholderText("wardrobe.profileSearchPlaceholder"),
			{
				target: { value: "ale" },
			},
		);
		expect(props.onProfileQueryChange).toHaveBeenCalledWith("ale");

		fireEvent.click(screen.getByRole("button", { name: /Alex/ }));
		expect(props.onProfileSelect).toHaveBeenCalledWith("p2");

		fireEvent.click(
			screen.getByRole("button", { name: "wardrobe.bindAction" }),
		);
		expect(props.onSubmitBind).toHaveBeenCalledTimes(1);
	});

	it("distinguishes missing profiles from an empty search result and handles fallback copy", () => {
		renderDialog({ filteredProfiles: [], profiles: [], activeTexture: null });
		expect(screen.getByText("wardrobe.noProfiles")).toBeInTheDocument();
		expect(screen.getByText("wardrobe.bindDialogFallback")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "wardrobe.bindAction" }),
		).toBeDisabled();
	});

	it("shows no-search-results copy and disables bind while submitting", () => {
		renderDialog({
			filteredProfiles: [],
			profiles: [profile("p1", "Steve")],
			submitting: true,
		});
		expect(
			screen.getByText("wardrobe.noProfileSearchResults"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "wardrobe.saving" }),
		).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "common.cancel" }),
		).toBeDisabled();
	});

	it("keeps bind disabled without a selected profile and closes through cancel", () => {
		const props = renderDialog({ selectedProfileId: "" });
		expect(
			screen.getByRole("button", { name: "wardrobe.bindAction" }),
		).toBeDisabled();
		fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
		expect(props.onClose.mock.calls[0]?.[0]).toBe(false);
	});
});
