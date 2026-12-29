import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { getApiErrorMessage } from "@/hooks/useApiError";
import { useCursorList } from "@/hooks/useCursorList";
import { useDebouncedValue } from "@/hooks/useDebouncedValue";
import { useTextureTagPager } from "@/hooks/useTextureTagPager";
import { yggdrasilService } from "@/services/yggdrasilService";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { textureTagStore } from "@/stores/textureTagStore";
import type {
	MinecraftTextureType,
	PublicTextureLibraryTextureMetadata,
	TextureListCursor,
	TextureTagSearchMethod,
} from "@/types/api";

const TAG_FILTER_APPLY_DEBOUNCE_MS = 240;
const LIBRARY_SEARCH_DEBOUNCE_MS = 300;

function sameNumberArray(left: number[], right: number[]) {
	return (
		left.length === right.length &&
		left.every((value, index) => value === right[index])
	);
}

export function usePublicTextureLibraryController(defaultPageSize: number) {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);
	const textureLibraryEnabled = useFrontendConfigStore(
		(state) => state.textureLibrary.enabled,
	);
	const [textureType, setTextureType] = useState<MinecraftTextureType | "all">(
		"all",
	);
	const [selectedTagIds, setSelectedTagIds] = useState<number[]>([]);
	const [draftTagIds, setDraftTagIds] = useState<number[]>([]);
	const [tagFilterOpen, setTagFilterOpen] = useState(false);
	const [tagSearchMethod, setTagSearchMethod] =
		useState<TextureTagSearchMethod>("all");
	const [query, setQuery] = useState("");
	const [pageSize, setPageSize] = useState<number>(defaultPageSize);
	const serverName = branding.title || t("home.titleFallback");
	const debouncedQuery = useDebouncedValue(
		query.trim(),
		LIBRARY_SEARCH_DEBOUNCE_MS,
	);

	const tagPager = useTextureTagPager({
		loadPage: (params, signal) =>
			textureTagStore.getPublicTextureTagPage(
				params,
				(requestSignal) =>
					yggdrasilService.listPublicTextureLibraryTags(params, requestSignal),
				{ signal },
			),
		onError: (error) => toast.error(getApiErrorMessage(error)),
		retainedTagIds: draftTagIds,
	});
	const {
		ensureLoaded: ensureTagsLoaded,
		hasMore: hasMoreTags,
		loadMore: loadMoreTags,
		loading: tagLoading,
		search: searchTags,
		tags,
	} = tagPager;

	const loadTexturePage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: TextureListCursor | null;
			signal: AbortSignal;
		}) => {
			// The search box is relevance-ranked text search (`q`); its cursor
			// carries the rank of the last item.
			const page = await yggdrasilService.listPublicTextureLibraryTextures(
				{
					limit: pageSize,
					after_updated_at: cursor?.value,
					after_id: cursor?.id,
					after_rank: cursor?.rank ?? undefined,
					q: debouncedQuery || undefined,
					texture_type: textureType === "all" ? undefined : textureType,
					tag_ids: selectedTagIds.length > 0 ? selectedTagIds : undefined,
					tag_search_method:
						selectedTagIds.length > 0 ? tagSearchMethod : undefined,
				},
				signal,
			);
			return {
				items: page.items,
				nextCursor: page.next_cursor ?? null,
				total: page.total,
			};
		},
		[debouncedQuery, pageSize, selectedTagIds, tagSearchMethod, textureType],
	);
	const list = useCursorList<
		PublicTextureLibraryTextureMetadata,
		TextureListCursor
	>({
		deps: [
			pageSize,
			debouncedQuery,
			textureType,
			selectedTagIds,
			tagSearchMethod,
		],
		enabled: textureLibraryEnabled,
		loadPage: loadTexturePage,
		onError: (error) => toast.error(getApiErrorMessage(error)),
	});
	const { loading, total } = list;
	const textures = list.items;
	const resetCursor = list.reset;
	const searchBusy =
		query.trim() !== debouncedQuery || (loading && Boolean(debouncedQuery));

	// Draft tag selections commit after a short debounce so quick toggles
	// collapse into one request.
	const debouncedDraftTagIds = useDebouncedValue(
		draftTagIds,
		TAG_FILTER_APPLY_DEBOUNCE_MS,
	);
	useEffect(() => {
		setSelectedTagIds((current) =>
			sameNumberArray(current, debouncedDraftTagIds)
				? current
				: debouncedDraftTagIds,
		);
	}, [debouncedDraftTagIds]);

	useEffect(() => {
		if (textureLibraryEnabled && tagFilterOpen) {
			ensureTagsLoaded();
		}
	}, [ensureTagsLoaded, tagFilterOpen, textureLibraryEnabled]);

	const selectedTags = useMemo(
		() => tags.filter((tag) => draftTagIds.includes(tag.id)),
		[tags, draftTagIds],
	);

	function clearFilters() {
		setDraftTagIds([]);
		setTextureType("all");
	}

	function changeTagSearchMethod(nextMethod: TextureTagSearchMethod) {
		// The search method is a list dep, so the list resets itself.
		setTagSearchMethod(nextMethod);
	}

	const currentPage = list.currentPage;
	const totalPages = Math.max(1, Math.ceil(total / pageSize));

	return {
		branding,
		draftTagIds,
		changePageSize: (nextPageSize: number) => {
			setPageSize(nextPageSize);
			resetCursor();
		},
		changeTagSearchMethod,
		clearFilters,
		currentPage,
		list,
		loading,
		pageSize,
		query,
		searchBusy,
		searchTags,
		selectedTags,
		serverName,
		setDraftTagIds,
		setQuery,
		setTagFilterOpen,
		tagFilterOpen,
		tagLoading,
		tagSearchMethod,
		textureLibraryEnabled,
		textures,
		total,
		totalPages,
		textureType,
		setTextureType,
		hasMoreTags,
		loadMoreTags,
		tags,
	};
}
