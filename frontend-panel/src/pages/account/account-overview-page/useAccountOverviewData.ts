import { useEffect, useState } from "react";
import { logger } from "@/lib/logger";
import { accountService } from "@/services/accountService";
import { yggdrasilService } from "@/services/yggdrasilService";
import { profileTextureStore } from "@/stores/profileTextureStore";
import type {
	AccountUserBanInfo,
	MinecraftTextureMetadata,
	MinecraftTextureModel,
	MinecraftWardrobeTextureMetadata,
	YggdrasilProfile,
} from "@/types/api";

const IDENTITY_PREVIEW_LIMIT = 1;
const RECENT_LOOKS_LIMIT = 3;
const ACTIVE_BANS_LIMIT = 8;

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
 * identity's bound textures (through the shared profile texture cache), the
 * most recent wardrobe looks and the account's active capability bans.
 */
export function useAccountOverviewData() {
	const [profiles, setProfiles] = useState<YggdrasilProfile[]>([]);
	const [identitiesLoading, setIdentitiesLoading] = useState(true);
	const [primaryTextures, setPrimaryTextures] =
		useState<OverviewPrimaryTextures>(EMPTY_PRIMARY_TEXTURES);
	const [primaryModel, setPrimaryModel] =
		useState<MinecraftTextureModel>("default");
	const [primaryTexturesLoading, setPrimaryTexturesLoading] = useState(false);
	const [recentTextures, setRecentTextures] = useState<
		MinecraftWardrobeTextureMetadata[]
	>([]);
	const [recentLoading, setRecentLoading] = useState(true);
	const [activeBans, setActiveBans] = useState<AccountUserBanInfo[]>([]);

	useEffect(() => {
		const controller = new AbortController();
		let cancelled = false;
		setIdentitiesLoading(true);
		yggdrasilService
			.listProfiles({ limit: IDENTITY_PREVIEW_LIMIT }, controller.signal)
			.then((page) => {
				if (cancelled) return;
				setProfiles(page.items);
			})
			.catch((error) => {
				if (cancelled) return;
				logger.warn("Failed to load overview identities", error);
				setProfiles([]);
			})
			.finally(() => {
				if (!cancelled) setIdentitiesLoading(false);
			});
		return () => {
			cancelled = true;
			controller.abort();
		};
	}, []);

	useEffect(() => {
		let cancelled = false;
		const primary = profiles[0];
		if (!primary) {
			setPrimaryTextures(EMPTY_PRIMARY_TEXTURES);
			setPrimaryModel("default");
			setPrimaryTexturesLoading(false);
			return;
		}

		const loadPrimaryTextures = async () => {
			setPrimaryTexturesLoading(true);
			try {
				const textures = await profileTextureStore.getProfileTextures(
					primary.id,
					() => yggdrasilService.listProfileTextures(primary.id),
				);
				if (cancelled) return;
				const skin =
					textures.find(
						(texture) =>
							texture.texture_type === "skin" && texture.source === "bound",
					) ??
					textures.find((texture) => texture.texture_type === "skin") ??
					null;
				const cape =
					textures.find(
						(texture) =>
							texture.texture_type === "cape" && texture.source === "bound",
					) ??
					textures.find((texture) => texture.texture_type === "cape") ??
					null;
				setPrimaryTextures({ skin, cape });
				setPrimaryModel(skin?.texture_model ?? "default");
			} catch (error) {
				if (cancelled) return;
				logger.warn("Failed to load overview primary textures", error);
				setPrimaryTextures(EMPTY_PRIMARY_TEXTURES);
				setPrimaryModel("default");
			} finally {
				if (!cancelled) setPrimaryTexturesLoading(false);
			}
		};

		void loadPrimaryTextures();
		return () => {
			cancelled = true;
		};
	}, [profiles]);

	useEffect(() => {
		let cancelled = false;
		setRecentLoading(true);
		yggdrasilService
			.listWardrobeTextures({ limit: RECENT_LOOKS_LIMIT })
			.then((page) => {
				if (cancelled) return;
				setRecentTextures(page.items);
			})
			.catch((error) => {
				if (cancelled) return;
				logger.warn("Failed to load recent wardrobe textures", error);
				setRecentTextures([]);
			})
			.finally(() => {
				if (!cancelled) setRecentLoading(false);
			});
		return () => {
			cancelled = true;
		};
	}, []);

	useEffect(() => {
		let cancelled = false;
		accountService
			.listBans({ effective_only: true, limit: ACTIVE_BANS_LIMIT })
			.then((page) => {
				if (cancelled) return;
				setActiveBans(page.items.filter((ban) => ban.effective));
			})
			.catch(() => {
				if (!cancelled) setActiveBans([]);
			});
		return () => {
			cancelled = true;
		};
	}, []);

	return {
		activeBans,
		identitiesLoading,
		primaryCapeUrl: primaryTextures.cape?.url ?? null,
		primaryModel: primaryTextures.skin?.texture_model ?? primaryModel,
		primarySkinUrl: primaryTextures.skin?.url ?? null,
		primaryTexturesLoading,
		profiles,
		recentLoading,
		recentTextures,
	};
}

export type AccountOverviewData = ReturnType<typeof useAccountOverviewData>;
