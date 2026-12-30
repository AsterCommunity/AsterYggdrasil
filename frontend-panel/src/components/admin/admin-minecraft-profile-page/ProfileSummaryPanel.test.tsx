import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import type { MinecraftTextureMetadata } from "@/types/api";
import { ProfileSummaryPanel } from "./ProfileSummaryPanel";
import type { AdminMinecraftProfileInfo } from "./types";

function profile(
	overrides: Partial<AdminMinecraftProfileInfo> = {},
): AdminMinecraftProfileInfo {
	return {
		id: 7,
		user_id: 9,
		uuid: "profile-uuid",
		name: "AdminPlayer",
		texture_model: "default",
		uploadable_textures: "skin,cape",
		created_at: "2026-06-15T00:00:00.000Z",
		updated_at: "2026-06-16T00:00:00.000Z",
		...overrides,
	};
}

function texture(
	overrides: Partial<MinecraftTextureMetadata> = {},
): MinecraftTextureMetadata {
	return {
		id: 7,
		texture_id: 107,
		profile_id: 7,
		profile_uuid: "profile-uuid",
		profile_name: "AdminPlayer",
		hash: "skin-hash",
		name: "Texture",
		display_name: "Texture",
		file_size: 128,
		width: 64,
		height: 64,
		mime_type: "image/png",
		texture_type: "skin",
		texture_model: "default",
		source: "bound",
		url: "/api/v1/texture-images/skin-hash",
		preview_url: null,
		created_at: "2026-06-15T00:00:00.000Z",
		updated_at: "2026-06-15T00:00:00.000Z",
		...overrides,
	};
}

function tile(label: string) {
	const labelElement = screen.getByText(label);
	expect(labelElement.parentElement).not.toBeNull();
	return labelElement.parentElement as HTMLElement;
}

function renderPanel(
	overrides: {
		capeTexture?: MinecraftTextureMetadata | null;
		profile?: AdminMinecraftProfileInfo | null;
		skinTexture?: MinecraftTextureMetadata | null;
		uuid?: string;
	} = {},
) {
	const onRename = vi.fn();
	const onSelectTextureDelete = vi.fn();
	const skinTexture =
		overrides.skinTexture === undefined
			? texture({ id: 7, hash: "skin-hash", texture_type: "skin" })
			: overrides.skinTexture;
	const capeTexture =
		overrides.capeTexture === undefined
			? texture({ id: 8, hash: "cape-hash", texture_type: "cape" })
			: overrides.capeTexture;
	const profileValue =
		overrides.profile === undefined ? profile() : overrides.profile;
	const uuid = overrides.uuid ?? "route-uuid";

	render(
		<ProfileSummaryPanel
			capeTexture={capeTexture}
			profile={profileValue}
			skinTexture={skinTexture}
			uuid={uuid}
			onRename={onRename}
			onSelectTextureDelete={onSelectTextureDelete}
		/>,
	);

	return {
		onRename,
		onSelectTextureDelete,
		skinTexture,
		capeTexture,
	};
}

describe("ProfileSummaryPanel", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("en-US");
	});

	it("renders profile metrics, identifiers, and timestamps", () => {
		const target = profile();
		renderPanel({ profile: target });

		expect(within(tile("Identity row")).getByText("7")).toBeInTheDocument();
		expect(within(tile("Owner user")).getByText("9")).toBeInTheDocument();
		expect(
			within(tile("Created")).getByTitle(target.created_at),
		).toHaveAttribute("datetime", target.created_at);
		expect(
			within(tile("Updated")).getByTitle(target.updated_at),
		).toHaveAttribute("datetime", target.updated_at);
		expect(screen.getByDisplayValue("profile-uuid")).toBeInTheDocument();
		expect(screen.getByDisplayValue("AdminPlayer")).toBeInTheDocument();
		expect(screen.getByText("Skin")).toBeInTheDocument();
		expect(screen.getByText("Cape")).toBeInTheDocument();
		expect(screen.getByText("skin-hash")).toBeInTheDocument();
		expect(screen.getByText("cape-hash")).toBeInTheDocument();
	});

	it("invokes rename and passes the selected texture slot to delete", () => {
		const { onRename, onSelectTextureDelete, skinTexture, capeTexture } =
			renderPanel();

		fireEvent.click(screen.getByRole("button", { name: "Rename identity" }));
		expect(onRename).toHaveBeenCalledTimes(1);

		const deleteButtons = screen.getAllByRole("button", { name: "Delete" });
		expect(deleteButtons).toHaveLength(2);
		fireEvent.click(deleteButtons[0]);
		expect(onSelectTextureDelete).toHaveBeenLastCalledWith(skinTexture);
		fireEvent.click(deleteButtons[1]);
		expect(onSelectTextureDelete).toHaveBeenLastCalledWith(capeTexture);
		expect(onSelectTextureDelete).toHaveBeenCalledTimes(2);
	});

	it("renders placeholders and disables rename without a profile", () => {
		const { onRename } = renderPanel({
			profile: null,
			skinTexture: null,
			capeTexture: null,
			uuid: "route-uuid",
		});

		expect(within(tile("Identity row")).getByText("-")).toBeInTheDocument();
		expect(within(tile("Owner user")).getByText("-")).toBeInTheDocument();
		expect(within(tile("Created")).getByText("-")).toBeInTheDocument();
		expect(within(tile("Updated")).getByText("-")).toBeInTheDocument();
		expect(screen.getByDisplayValue("route-uuid")).toBeInTheDocument();
		expect(screen.getByDisplayValue("-")).toBeInTheDocument();
		const rename = screen.getByRole("button", { name: "Rename identity" });
		expect(rename).toBeDisabled();
		fireEvent.click(rename);
		expect(onRename).not.toHaveBeenCalled();
		expect(screen.getAllByText("No texture bound")).toHaveLength(2);
		expect(
			screen.queryByRole("button", { name: "Delete" }),
		).not.toBeInTheDocument();
	});

	it("shows only the populated texture slot with its delete action", () => {
		const cape = texture({
			id: 8,
			hash: "cape-hash",
			texture_type: "cape",
		});
		const { onSelectTextureDelete } = renderPanel({
			skinTexture: null,
			capeTexture: cape,
		});

		expect(screen.getByText("Skin")).toBeInTheDocument();
		expect(screen.getByText("Cape")).toBeInTheDocument();
		expect(screen.getByText("cape-hash")).toBeInTheDocument();
		expect(screen.getByText("No texture bound")).toBeInTheDocument();
		const deleteButtons = screen.getAllByRole("button", { name: "Delete" });
		expect(deleteButtons).toHaveLength(1);
		fireEvent.click(deleteButtons[0]);
		expect(onSelectTextureDelete).toHaveBeenCalledWith(cape);
	});
});
