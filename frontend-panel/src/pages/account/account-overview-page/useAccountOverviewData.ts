import { useResourceQuery } from "@/hooks/useResourceQuery";
import { logger } from "@/lib/logger";
import { yggdrasilService } from "@/services/yggdrasilService";
import { profileTextureStore } from "@/stores/profileTextureStore";
import type {
	MinecraftTextureMetadata,
	MinecraftWardrobeTextureMetadata,
	YggdrasilProfile,
} from "@/types/api";

const IDENTITY_PREVIEW_LIMIT = 1;
const RECENT_LOOKS_LIMIT = 3;

export type OverviewPrimaryTextures = {
	cape: MinecraftTextureMetadata | null;
	skin: MinecraftTextureMetadata | null;
};

const EMPTY_PRIMARY_TEXTURES: OverviewPrimaryTextures = {
	cape: null,
	skin: null,
};

/**
 * Personal overview data owner: loads the player's identities, the primary
 * identity's bound textures (through the shared profile texture cache) and
 * the most recent wardrobe looks. All reads share `useResourceQuery`, so
 * unmount/parameter changes abort in-flight requests and canceled errors
 * never reach state.
 */
export function useAccountOverviewData() {
	const profilesQuery = useResourceQuery<YggdrasilProfile[]>({
		clearOnError: true,
		deps: [],
		load: async ({ signal }) =>
			(
				await yggdrasilService.listProfiles(
					{ limit: IDENTITY_PREVIEW_LIMIT },
					signal,
				)
			).items,
		onError: (error) =>
			logger.warn("Failed to load overview identities", error),
	});
	const profiles = profilesQuery.data ?? [];
	const primary = profiles[0] ?? null;

	const texturesQuery = useResourceQuery<MinecraftTextureMetadata[]>({
		clearOnError: true,
		deps: [primary?.id ?? ""],
		enabled: primary !== null,
		load: ({ signal }) => {
			const uuid = primary?.id ?? "";
			return profileTextureStore.getProfileTextures(
				uuid,
				(requestSignal) =>
					yggdrasilService.listProfileTextures(uuid, requestSignal),
				{ signal },
			);
		},
		onError: (error) =>
			logger.warn("Failed to load overview primary textures", error),
	});
	const textures = texturesQuery.data ?? [];
	const primaryTextures = primary
		? {
				skin:
					textures.find(
						(texture) =>
							texture.texture_type === "skin" && texture.source === "bound",
					) ??
					textures.find((texture) => texture.texture_type === "skin") ??
					null,
				cape:
					textures.find(
						(texture) =>
							texture.texture_type === "cape" && texture.source === "bound",
					) ??
					textures.find((texture) => texture.texture_type === "cape") ??
					null,
			}
		: EMPTY_PRIMARY_TEXTURES;

	const recentQuery = useResourceQuery<MinecraftWardrobeTextureMetadata[]>({
		clearOnError: true,
		deps: [],
		load: async ({ signal }) =>
			(
				await yggdrasilService.listWardrobeTextures(
					{ limit: RECENT_LOOKS_LIMIT },
					signal,
				)
			).items,
		onError: (error) =>
			logger.warn("Failed to load recent wardrobe textures", error),
	});

	return {
		identitiesLoading: profilesQuery.loading,
		primaryCapeUrl: primaryTextures.cape?.url ?? null,
		primaryModel: primaryTextures.skin?.texture_model ?? "default",
		primarySkinUrl: primaryTextures.skin?.url ?? null,
		primaryTexturesLoading: texturesQuery.loading,
		profiles,
		recentLoading: recentQuery.loading,
		recentTextures: recentQuery.data ?? [],
	};
}

export type AccountOverviewData = ReturnType<typeof useAccountOverviewData>;
