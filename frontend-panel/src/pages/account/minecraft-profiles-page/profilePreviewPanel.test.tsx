import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const previewProps = vi.hoisted(() => ({
	value: null as Record<string, unknown> | null,
}));
const copy = vi.hoisted(() => vi.fn());
const copied = vi.hoisted(() => ({ value: false }));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string) => key,
	}),
}));

vi.mock("@/components/yggdrasil/MinecraftPreviewPanel", () => ({
	MinecraftPreviewPanel: (props: Record<string, unknown>) => {
		previewProps.value = props;
		return <div data-testid="preview-panel" />;
	},
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({ name }: { name: string }) => <span data-testid={`icon-${name}`} />,
}));

vi.mock("@/hooks/useClipboard", () => ({
	useClipboard: () => ({ copied: copied.value, copy }),
}));

import { ProfilePreviewPanel } from "./profilePreviewPanel";

function controller(overrides: Record<string, unknown> = {}) {
	return {
		capeTexture: null,
		deletingProfile: false,
		dispatch: vi.fn(),
		onOpenRenameDialog: vi.fn(),
		profilesLoading: false,
		selectedProfile: null,
		skinTexture: null,
		...overrides,
	} as never;
}

describe("ProfilePreviewPanel", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		previewProps.value = null;
		copied.value = false;
		copy.mockResolvedValue(true);
	});

	it("shows a loading skeleton while profiles load without a selection", () => {
		render(
			<ProfilePreviewPanel
				controller={controller({ profilesLoading: true })}
			/>,
		);
		expect(screen.getByRole("status")).toBeInTheDocument();
		expect(
			screen.getByText("profiles.textureMetadataLoading"),
		).toBeInTheDocument();
	});

	it("shows the empty state when no profile is selected", () => {
		render(<ProfilePreviewPanel controller={controller()} />);
		expect(screen.getByText("profiles.previewEmptyTitle")).toBeInTheDocument();
		expect(
			screen.getByText("profiles.previewEmptyDescription"),
		).toBeInTheDocument();
	});

	it("renders the selected identity, dispatches manage actions, and copies the UUID", () => {
		const dispatch = vi.fn();
		const onOpenRenameDialog = vi.fn();
		const selectedProfile = { id: "profile-one", name: "Steve" };
		render(
			<ProfilePreviewPanel
				controller={controller({
					dispatch,
					onOpenRenameDialog,
					selectedProfile,
					skinTexture: { url: "/textures/skin.png" },
					capeTexture: { url: "/textures/cape.png" },
				})}
			/>,
		);

		expect(screen.getByText("Steve")).toBeInTheDocument();
		expect(previewProps.value).toMatchObject({
			capeUrl: "/textures/cape.png",
			playerName: "Steve",
			skinUrl: "/textures/skin.png",
		});

		fireEvent.click(
			screen.getByRole("button", { name: "profiles.manageSkinAction" }),
		);
		expect(dispatch).toHaveBeenCalledWith({
			type: "textureType",
			value: "skin",
		});
		expect(dispatch).toHaveBeenCalledWith({
			type: "textureManageDialogOpen",
			value: true,
		});

		fireEvent.click(
			screen.getByRole("button", { name: "profiles.manageCapeAction" }),
		);
		expect(dispatch).toHaveBeenCalledWith({
			type: "textureType",
			value: "cape",
		});

		fireEvent.click(
			screen.getByRole("button", { name: "profiles.renameShortAction" }),
		);
		expect(onOpenRenameDialog).toHaveBeenCalledWith(selectedProfile);

		fireEvent.click(screen.getByRole("button", { name: "profiles.copyUuid" }));
		expect(copy).toHaveBeenCalledWith("profile-one");
	});

	it("shows copied feedback and disables deletion while deleting", () => {
		copied.value = true;
		const dispatch = vi.fn();
		render(
			<ProfilePreviewPanel
				controller={controller({
					deletingProfile: true,
					dispatch,
					selectedProfile: { id: "profile-two", name: "Alex" },
				})}
			/>,
		);
		expect(screen.getByTestId("icon-Check")).toBeInTheDocument();
		const deleteButton = screen.getByTestId(
			"profile-delete-action-profile-two",
		);
		expect(deleteButton).toBeDisabled();
	});
});
