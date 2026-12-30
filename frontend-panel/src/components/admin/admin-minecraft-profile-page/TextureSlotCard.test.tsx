import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import type { MinecraftTextureMetadata } from "@/types/api";
import { TextureSlotCard } from "./TextureSlotCard";

function texture(
	overrides: Partial<MinecraftTextureMetadata> = {},
): MinecraftTextureMetadata {
	return {
		id: 7,
		texture_id: 107,
		profile_id: 7,
		profile_uuid: "profile-uuid",
		profile_name: "AdminPlayer",
		hash: "texture-hash",
		name: "Texture",
		display_name: "Texture",
		file_size: 128,
		width: 64,
		height: 64,
		mime_type: "image/png",
		texture_type: "skin",
		texture_model: "default",
		source: "bound",
		url: "/api/v1/texture-images/texture-hash",
		preview_url: null,
		created_at: "2026-06-15T00:00:00.000Z",
		updated_at: "2026-06-15T00:00:00.000Z",
		...overrides,
	};
}

describe("TextureSlotCard", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await i18next.changeLanguage("en-US");
	});

	it("renders a bound texture and invokes delete", () => {
		const onDelete = vi.fn();
		render(
			<TextureSlotCard
				title="Skin"
				texture={texture({ hash: "abc123" })}
				onDelete={onDelete}
			/>,
		);

		expect(screen.getByText("Skin")).toBeInTheDocument();
		expect(screen.getByText("abc123")).toBeInTheDocument();
		const button = screen.getByRole("button", { name: "Delete" });
		fireEvent.click(button);
		expect(onDelete).toHaveBeenCalledTimes(1);
	});

	it("renders an empty slot without a delete action", () => {
		const onDelete = vi.fn();
		render(<TextureSlotCard title="Cape" texture={null} onDelete={onDelete} />);

		expect(screen.getByText("Cape")).toBeInTheDocument();
		expect(screen.getByText("No texture bound")).toBeInTheDocument();
		expect(
			screen.queryByRole("button", { name: "Delete" }),
		).not.toBeInTheDocument();
		expect(onDelete).not.toHaveBeenCalled();
	});
});
