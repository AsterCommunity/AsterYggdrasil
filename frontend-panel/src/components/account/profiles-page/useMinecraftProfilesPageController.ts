import {
	type DragEvent,
	type FormEvent,
	useCallback,
	useEffect,
	useMemo,
	useRef,
} from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { getApiErrorMessage } from "@/hooks/useApiError";
import { useCursorList } from "@/hooks/useCursorList";
import { useDebouncedValue } from "@/hooks/useDebouncedValue";
import { usePageTitle } from "@/hooks/usePageTitle";
import { usePendingId } from "@/hooks/usePendingId";
import { logger } from "@/lib/logger";
import { detectMinecraftTextureFromFile } from "@/lib/minecraftTextureDetection";
import { validateMinecraftTextureFile } from "@/lib/minecraftTextureValidation";
import { isRequestCanceled } from "@/services/http";
import { yggdrasilService } from "@/services/yggdrasilService";
import { useAuthStore } from "@/stores/authStore";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { profileTextureStore } from "@/stores/profileTextureStore";
import type {
	IdCursor,
	MinecraftTextureType,
	YggdrasilProfile,
} from "@/types/api";
import { useMinecraftProfilesPageState } from "./useMinecraftProfilesPageState";

export const PROFILE_PAGE_SIZE_OPTIONS = [5, 10] as const;
const PROFILE_SEARCH_DEBOUNCE_MS = 300;
const WARDROBE_PICKER_LIMIT = 50;

export function useMinecraftProfilesPageController() {
	const { t } = useTranslation();
	const accountQuotas = useAuthStore((state) => state.user?.quotas ?? null);
	const refreshQuotas = useAuthStore((state) => state.refreshQuotas);
	const profileQuotaReached = accountQuotas?.remaining_profiles === 0;
	const textureQuotaReached = accountQuotas?.remaining_textures === 0;
	const [state, dispatch] = useMinecraftProfilesPageState();
	const {
		deletingProfile,
		file,
		loading,
		model,
		profilePageSize,
		profileName,
		profileSkinUrls,
		query,
		renameDialogOpen,
		renameName,
		renaming,
		selectedUuid,
		textures,
		texturesLoading,
		textureType,
		textureManageDialogOpen,
		uploadName,
		uploadTextureType,
		wardrobeLoading,
		wardrobeTextures,
	} = state;

	usePageTitle(t("profiles.title"));

	// The search draft commits to the profile list query after a debounce.
	const debouncedQuery = useDebouncedValue(
		query.trim(),
		PROFILE_SEARCH_DEBOUNCE_MS,
	);

	const loadProfilePage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: IdCursor | null;
			signal: AbortSignal;
		}) => {
			const params = {
				after_id: cursor?.id,
				limit: profilePageSize,
			};
			const page = await yggdrasilService.listProfiles(
				debouncedQuery ? { ...params, query: debouncedQuery } : params,
				signal,
			);
			return {
				items: page.items,
				nextCursor: page.next_cursor ?? null,
				total: page.total,
			};
		},
		[debouncedQuery, profilePageSize],
	);
	const list = useCursorList<YggdrasilProfile, IdCursor>({
		deps: [debouncedQuery, profilePageSize],
		loadPage: loadProfilePage,
		onError: (error) => toast.error(getApiErrorMessage(error)),
	});
	const profiles = list.items;
	const profileTotal = list.total;
	const profilesLoading = list.loading;

	// Keep the selection anchored: when the loaded page no longer contains the
	// selected profile (deletion, page switch), fall back to the first row.
	useEffect(() => {
		if (
			selectedUuid &&
			profiles.some((profile) => profile.id === selectedUuid)
		) {
			return;
		}
		const fallback = profiles[0]?.id || "";
		if (fallback !== selectedUuid) {
			dispatch({ type: "selectedUuid", value: fallback });
		}
	}, [dispatch, profiles, selectedUuid]);

	// Only the latest textures load may commit state: switching profiles while
	// a request is in flight must not let the stale response overwrite the
	// newly selected profile's textures or loading flag.
	const textureLoadGeneration = useRef(0);
	const textureAbortRef = useRef<AbortController | null>(null);
	const profileSkinUrlsAbortRef = useRef<AbortController | null>(null);
	const wardrobeAbortRef = useRef<AbortController | null>(null);
	const loadTextures = useCallback(
		async (uuid: string, options: { force?: boolean } = {}) => {
			const generation = ++textureLoadGeneration.current;
			textureAbortRef.current?.abort();
			if (!uuid) {
				textureAbortRef.current = null;
				dispatch({ type: "textures", value: [] });
				dispatch({ type: "texturesLoading", value: false });
				return;
			}
			const controller = new AbortController();
			textureAbortRef.current = controller;
			dispatch({ type: "texturesLoading", value: true });
			try {
				const nextTextures = await profileTextureStore.getProfileTextures(
					uuid,
					(requestSignal) =>
						yggdrasilService.listProfileTextures(uuid, requestSignal),
					{ ...options, signal: controller.signal },
				);
				if (generation !== textureLoadGeneration.current) return;
				dispatch({ type: "textures", value: nextTextures });
				dispatch({ type: "texturesLoading", value: false });
			} catch (nextError) {
				if (generation !== textureLoadGeneration.current) return;
				if (isRequestCanceled(nextError)) {
					dispatch({ type: "texturesLoading", value: false });
					return;
				}
				toast.error(getApiErrorMessage(nextError));
				dispatch({ type: "textures", value: [] });
				dispatch({ type: "texturesLoading", value: false });
			} finally {
				if (textureAbortRef.current === controller) {
					textureAbortRef.current = null;
				}
			}
		},
		[dispatch],
	);

	const loadProfileSkinUrls = useCallback(
		async (nextProfiles = profiles, options: { force?: boolean } = {}) => {
			profileSkinUrlsAbortRef.current?.abort();
			if (nextProfiles.length === 0) {
				profileSkinUrlsAbortRef.current = null;
				dispatch({ type: "profileSkinUrls", value: {} });
				return;
			}
			const controller = new AbortController();
			profileSkinUrlsAbortRef.current = controller;
			try {
				const pairs = await Promise.all(
					nextProfiles.map(async (profile) => [
						profile.id,
						await profileTextureStore.getProfileSkinTextureUrl(
							profile.id,
							(requestSignal) =>
								yggdrasilService.listProfileTextures(profile.id, requestSignal),
							{ ...options, signal: controller.signal },
						),
					]),
				);
				if (controller.signal.aborted) return;
				dispatch({
					type: "profileSkinUrls",
					value: Object.fromEntries(pairs),
				});
			} catch (nextError) {
				if (isRequestCanceled(nextError)) return;
				logger.warn("Failed to load Minecraft profile skin avatars", nextError);
				dispatch({ type: "profileSkinUrls", value: {} });
			} finally {
				if (profileSkinUrlsAbortRef.current === controller) {
					profileSkinUrlsAbortRef.current = null;
				}
			}
		},
		[dispatch, profiles],
	);

	useEffect(
		() => () => {
			textureAbortRef.current?.abort();
			profileSkinUrlsAbortRef.current?.abort();
			wardrobeAbortRef.current?.abort();
		},
		[],
	);

	useEffect(() => {
		// Drop the previous profile's textures immediately so the preview panel
		// never shows stale data while the new profile's textures are loading.
		dispatch({ type: "textures", value: [] });
		void loadTextures(selectedUuid);
	}, [dispatch, selectedUuid, loadTextures]);

	// Wardrobe picker for the texture manager dialog: keep the list scoped to
	// the active slot type and ignore stale responses when the tab changes.
	const wardrobeLoadGeneration = useRef(0);
	const loadWardrobeTextures = useCallback(
		async (nextTextureType: MinecraftTextureType) => {
			const generation = ++wardrobeLoadGeneration.current;
			wardrobeAbortRef.current?.abort();
			const controller = new AbortController();
			wardrobeAbortRef.current = controller;
			dispatch({ type: "wardrobeLoading", value: true });
			try {
				const page = await yggdrasilService.listWardrobeTextures(
					{
						limit: WARDROBE_PICKER_LIMIT,
						texture_type: nextTextureType,
					},
					controller.signal,
				);
				if (generation !== wardrobeLoadGeneration.current) return;
				dispatch({ type: "wardrobeTextures", value: page.items });
				dispatch({ type: "wardrobeLoading", value: false });
			} catch (nextError) {
				if (generation !== wardrobeLoadGeneration.current) return;
				if (isRequestCanceled(nextError)) {
					dispatch({ type: "wardrobeLoading", value: false });
					return;
				}
				toast.error(getApiErrorMessage(nextError));
				dispatch({ type: "wardrobeTextures", value: [] });
				dispatch({ type: "wardrobeLoading", value: false });
			} finally {
				if (wardrobeAbortRef.current === controller) {
					wardrobeAbortRef.current = null;
				}
			}
		},
		[dispatch],
	);

	useEffect(() => {
		if (!textureManageDialogOpen) return;
		void loadWardrobeTextures(textureType);
	}, [loadWardrobeTextures, textureManageDialogOpen, textureType]);

	useEffect(() => {
		void loadProfileSkinUrls();
	}, [loadProfileSkinUrls]);

	const selectedProfile = useMemo(
		() => profiles.find((profile) => profile.id === selectedUuid) ?? null,
		[profiles, selectedUuid],
	);
	const searchBusy =
		query.trim() !== debouncedQuery.trim() ||
		(profilesLoading && Boolean(debouncedQuery.trim()));
	const skinTexture =
		textures.find((texture) => texture.texture_type === "skin") ?? null;
	const capeTexture =
		textures.find((texture) => texture.texture_type === "cape") ?? null;
	const activeTexture = textureType === "skin" ? skinTexture : capeTexture;

	const yggdrasilConfig = useFrontendConfigStore((store) => store.yggdrasil);
	const renameUuidRef = useRef("");

	async function createProfile(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (profileQuotaReached) {
			toast.error(t("profiles.quotaReachedToast"));
			return;
		}
		dispatch({ type: "loading", value: true });
		try {
			const created = await yggdrasilService.createProfile({
				name: profileName,
			});
			dispatch({ type: "profileName", value: "" });
			// Reload the first page; the created profile is picked there.
			const page = await list.reloadFirstPage();
			if (page?.items.some((profile) => profile.id === created.id)) {
				dispatch({ type: "selectedUuid", value: created.id });
			}
			void refreshQuotas().catch(() => undefined);
		} catch (nextError) {
			toast.error(getApiErrorMessage(nextError));
		} finally {
			dispatch({ type: "loading", value: false });
		}
	}

	function openRenameDialog(profile: { id: string; name: string }) {
		renameUuidRef.current = profile.id;
		dispatch({ type: "renameName", value: profile.name });
		dispatch({ type: "renameDialogOpen", value: true });
	}

	async function renameProfile(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		const renameUuid = renameUuidRef.current;
		if (!renameUuid || !renameName.trim()) return;
		dispatch({ type: "renaming", value: true });
		try {
			const renamed = await yggdrasilService.renameProfile(renameUuid, {
				name: renameName.trim(),
			});
			dispatch({ type: "renameDialogOpen", value: false });
			renameUuidRef.current = "";
			dispatch({ type: "renameName", value: "" });
			const page = await list.reloadFirstPage();
			if (page?.items.some((profile) => profile.id === renamed.id)) {
				dispatch({ type: "selectedUuid", value: renamed.id });
			}
			toast.success(t("profiles.renameToast"));
		} catch (nextError) {
			toast.error(getApiErrorMessage(nextError));
		} finally {
			dispatch({ type: "renaming", value: false });
		}
	}

	async function deleteProfile() {
		if (!selectedUuid || !selectedProfile) return;
		dispatch({ type: "deletingProfile", value: true });
		try {
			await yggdrasilService.deleteProfile(selectedUuid);
			dispatch({ type: "deleteProfileDialogOpen", value: false });
			dispatch({ type: "selectedUuid", value: "" });
			await list.reloadFirstPage();
			toast.success(t("profiles.deleteProfileToast"));
			void refreshQuotas().catch(() => undefined);
		} catch (nextError) {
			toast.error(getApiErrorMessage(nextError));
		} finally {
			dispatch({ type: "deletingProfile", value: false });
		}
	}

	async function uploadTexture(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (!file) return;
		if (textureQuotaReached) {
			toast.error(t("wardrobe.quotaReachedToast"));
			return;
		}
		if (!(await validateTextureFile(file, uploadTextureType))) return;
		dispatch({ type: "loading", value: true });
		try {
			// Uploading only adds the texture to the wardrobe; binding happens
			// afterwards when the user picks it from the wardrobe list.
			const trimmedName = uploadName.trim();
			const uploaded = await yggdrasilService.uploadWardrobeTexture({
				textureType: uploadTextureType,
				file,
				model,
				...(trimmedName ? { name: trimmedName } : {}),
			});
			dispatch({ type: "textureDialogOpen", value: false });
			dispatch({ type: "file", value: null });
			dispatch({ type: "uploadName", value: "" });
			dispatch({ type: "textureType", value: uploaded.texture_type });
			toast.success(t("profiles.uploadToWardrobeToast"));
			void refreshQuotas().catch(() => undefined);
			await loadWardrobeTextures(uploaded.texture_type);
		} catch (nextError) {
			toast.error(getApiErrorMessage(nextError));
		} finally {
			dispatch({ type: "loading", value: false });
		}
	}

	const { pendingId: bindingTextureId, runWithPending: runBind } =
		usePendingId<number>();

	async function bindWardrobeTexture(
		nextTextureType: MinecraftTextureType,
		textureId: number,
	) {
		if (!selectedUuid) return;
		try {
			await yggdrasilService.bindProfileTexture({
				uuid: selectedUuid,
				textureType: nextTextureType,
				textureId,
			});
			toast.success(t("profiles.bindTextureToast"));
			await loadTextures(selectedUuid, { force: true });
			if (nextTextureType === "skin") {
				await loadProfileSkinUrls(profiles, { force: true });
			}
		} catch (nextError) {
			toast.error(getApiErrorMessage(nextError));
		}
	}

	async function validateTextureFile(
		nextFile: File,
		nextType: MinecraftTextureType,
	) {
		const validation = await validateMinecraftTextureFile(
			nextFile,
			nextType,
			yggdrasilConfig,
		);
		if (validation.ok) return true;
		toast.error(t(validation.key, validation.values ?? {}));
		return false;
	}

	async function selectTextureFile(nextFile: File | null) {
		if (!nextFile) {
			dispatch({ type: "file", value: null });
			return;
		}
		const detected = await detectMinecraftTextureFromFile(nextFile);
		const nextType = detected?.textureType ?? uploadTextureType;
		if (!(await validateTextureFile(nextFile, nextType))) {
			dispatch({ type: "file", value: null });
			return;
		}
		if (nextType !== uploadTextureType) {
			dispatch({ type: "textureType", value: nextType });
			dispatch({ type: "uploadTextureType", value: nextType });
		}
		dispatch({ type: "file", value: nextFile });
	}

	function dropTextureFile(event: DragEvent<HTMLLabelElement>) {
		event.preventDefault();
		dispatch({ type: "dragActive", value: false });
		void selectTextureFile(event.dataTransfer.files.item(0));
	}

	function dragTextureFile(event: DragEvent<HTMLLabelElement>) {
		event.preventDefault();
		dispatch({ type: "dragActive", value: true });
	}

	function leaveTextureDropZone() {
		dispatch({ type: "dragActive", value: false });
	}

	async function deleteTexture() {
		if (!selectedUuid) return;
		dispatch({ type: "loading", value: true });
		try {
			await yggdrasilService.unbindProfileTexture({
				uuid: selectedUuid,
				textureType,
			});
			dispatch({ type: "deleteDialogOpen", value: false });
			toast.success(t("profiles.deleteSuccess"));
			await loadTextures(selectedUuid, { force: true });
			if (textureType === "skin") {
				await loadProfileSkinUrls(profiles, { force: true });
			}
		} catch (nextError) {
			toast.error(getApiErrorMessage(nextError));
		} finally {
			dispatch({ type: "loading", value: false });
		}
	}

	function openTextureDialog(nextTextureType: MinecraftTextureType) {
		dispatch({ type: "uploadTextureType", value: nextTextureType });
		dispatch({ type: "textureType", value: nextTextureType });
		dispatch({
			type: "model",
			value:
				nextTextureType === "skin"
					? (skinTexture?.texture_model ?? model)
					: model,
		});
		dispatch({ type: "file", value: null });
		dispatch({ type: "uploadName", value: "" });
		dispatch({ type: "dragActive", value: false });
		dispatch({ type: "textureDialogOpen", value: true });
	}

	function openDeleteTextureDialog(nextTextureType: MinecraftTextureType) {
		dispatch({ type: "textureType", value: nextTextureType });
		dispatch({ type: "deleteDialogOpen", value: true });
	}

	function changeProfilePageSize(nextPageSize: number) {
		// pageSize is a list dep, so the profile list resets and reloads.
		dispatch({ type: "profilePageSize", value: nextPageSize });
	}

	return {
		activeTexture,
		capeTexture,
		deletingProfile,
		dispatch,
		loading,
		model,
		profileName,
		profileCurrentPage: list.currentPage,
		profileNextDisabled: list.nextPageDisabled,
		profilePageSize,
		profilePrevDisabled: list.prevPageDisabled,
		profileSkinUrls,
		profilesLoading,
		profileTotal,
		profileTotalPages: list.totalPages,
		profiles,
		query,
		renameDialogOpen,
		renameName,
		renaming,
		searchBusy,
		selectedProfile,
		selectedUuid,
		skinTexture,
		state,
		texturesLoading,
		bindingTextureId,
		accountQuotas,
		onBindWardrobeTexture: (
			nextTextureType: MinecraftTextureType,
			textureId: number,
		) =>
			void runBind(textureId, () =>
				bindWardrobeTexture(nextTextureType, textureId),
			),
		profileQuotaReached,
		wardrobeLoading,
		wardrobeTextures,
		onChangePageSize: changeProfilePageSize,
		onCreateProfile: createProfile,
		onDeleteProfile: () => void deleteProfile(),
		onDeleteTexture: () => void deleteTexture(),
		onDragTextureFile: dragTextureFile,
		onDropTextureFile: dropTextureFile,
		onLeaveTextureDropZone: leaveTextureDropZone,
		onOpenDeleteTextureDialog: openDeleteTextureDialog,
		onOpenRenameDialog: openRenameDialog,
		onOpenTextureDialog: openTextureDialog,
		onNextProfilePage: list.goNext,
		onPreviousProfilePage: list.goPrevious,
		onRenameProfile: renameProfile,
		onSelectTextureFile: selectTextureFile,
		onUploadTexture: uploadTexture,
	};
}

export type MinecraftProfilesPageController = ReturnType<
	typeof useMinecraftProfilesPageController
>;
