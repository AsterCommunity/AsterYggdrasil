import {
	type FormEvent,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
} from "react";
import { useTranslation } from "react-i18next";
import {
	useLocation,
	useNavigate,
	useParams,
	useSearchParams,
} from "react-router-dom";
import { toast } from "sonner";
import { handleApiError } from "@/hooks/useApiError";
import { useCursorList } from "@/hooks/useCursorList";
import {
	managedEnumField,
	managedPageSizeField,
	managedRemovedField,
	managedStringField,
	useManagedListQueryState,
} from "@/hooks/useManagedListQueryState";
import { usePendingId } from "@/hooks/usePendingId";
import { adminReturnPathGuards, readAdminReturnTo } from "@/router/returnTo";
import { adminPaths } from "@/router/routePaths";
import { adminTextureLibraryService } from "@/services/adminService";
import { isRequestCanceled } from "@/services/http";
import type {
	MinecraftTextureLibraryStatus,
	MinecraftTextureType,
	ReviewTextureLibraryTextureRequest,
} from "@/types/api";
import {
	ALL_VALUE,
	DEFAULT_TEXTURE_PAGE_SIZE,
	type DeleteDialogState,
	type FilterValue,
	type LibraryTexture,
	type PublishedFilter,
	parseTextureId,
	publishedToQuery,
	type ReviewAction,
	type ReviewDialogState,
	TEXTURE_PAGE_SIZE_OPTIONS,
	type TextureCursor,
	type TexturePageMode,
	type TexturePageSize,
} from "./libraryTextureView";

export function useTextureLibraryTexturesController(mode: TexturePageMode) {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const location = useLocation();
	const detailBackPath =
		readAdminReturnTo(location.state, adminReturnPathGuards.textureDetail) ??
		adminPaths.textureLibrary;
	const [searchParams, setSearchParams] = useSearchParams();
	const params = useParams();
	const textureId = parseTextureId(params.textureId);
	const detailMode = mode === "detail";
	const [detailTexture, setDetailTexture] = useState<LibraryTexture | null>(
		null,
	);
	const [detailLoading, setDetailLoading] = useState(detailMode);
	const [reviewDialog, setReviewDialog] = useState<ReviewDialogState | null>(
		null,
	);
	const [deleteDialog, setDeleteDialog] = useState<DeleteDialogState | null>(
		null,
	);
	const [reviewNote, setReviewNote] = useState("");
	const { pendingId: submittingTextureId, runWithPending: runTextureAction } =
		usePendingId<number>();

	const modeDefaults = useMemo(
		(): {
			libraryStatus: FilterValue<MinecraftTextureLibraryStatus>;
			published: PublishedFilter;
		} => ({
			libraryStatus:
				mode === "reviews"
					? ("pending_review" as MinecraftTextureLibraryStatus)
					: ALL_VALUE,
			published: mode === "reviews" ? "not_published" : ALL_VALUE,
		}),
		[mode],
	);
	const querySchema = useMemo(
		() => ({
			keyword: managedStringField("keyword"),
			// ALL_VALUE must be an accepted option, not just a default: the
			// parser falls back to defaultValue for anything outside `options`,
			// so a user-selected "__all__" written to the URL would bounce back
			// to the reviews default on the next render.
			libraryStatus: managedEnumField(
				"libraryStatus",
				[ALL_VALUE, "private", "pending_review", "published", "rejected"],
				modeDefaults.libraryStatus,
			),
			offset: managedRemovedField("offset"),
			pageSize: managedPageSizeField(
				TEXTURE_PAGE_SIZE_OPTIONS,
				DEFAULT_TEXTURE_PAGE_SIZE,
			),
			published: managedEnumField(
				"published",
				[ALL_VALUE, "published", "not_published"],
				modeDefaults.published,
			),
			textureType: managedEnumField("textureType", ["skin", "cape"], ALL_VALUE),
		}),
		[modeDefaults],
	);
	const { query: filters, setQuery } = useManagedListQueryState<{
		keyword: string;
		libraryStatus: FilterValue<MinecraftTextureLibraryStatus>;
		offset: null;
		pageSize: TexturePageSize;
		published: PublishedFilter;
		textureType: FilterValue<MinecraftTextureType>;
	}>({
		schema: querySchema,
		searchParams,
		setSearchParams,
	});
	const { keyword, libraryStatus, pageSize, published, textureType } = filters;

	const listQuery = useMemo(
		() => ({
			limit: pageSize,
			keyword: keyword || undefined,
			texture_type: textureType === ALL_VALUE ? undefined : textureType,
			library_status: libraryStatus === ALL_VALUE ? undefined : libraryStatus,
			published: publishedToQuery(published),
		}),
		[keyword, libraryStatus, pageSize, published, textureType],
	);

	const loadTexturePage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: TextureCursor | null;
			signal: AbortSignal;
		}) => {
			const page = await adminTextureLibraryService.listTextures(
				{
					...listQuery,
					after_updated_at: cursor?.value,
					after_id: cursor?.id,
				},
				signal,
			);
			return {
				items: page.items,
				nextCursor: page.next_cursor ?? null,
				total: page.total,
			};
		},
		[listQuery],
	);
	const list = useCursorList<LibraryTexture, TextureCursor>({
		deps: [pageSize, keyword, textureType, libraryStatus, published],
		enabled: !detailMode,
		loadPage: loadTexturePage,
		onError: handleApiError,
	});
	const reload = list.reload;

	// Detail loads are numbered: when the URL switches from texture A to B and
	// A's response lands after B's, A must not overwrite the displayed detail
	// or its loading flag. Only the latest issued request may commit state.
	const detailRequestGeneration = useRef(0);
	const detailAbortRef = useRef<AbortController | null>(null);
	const loadDetailTexture = useCallback(async () => {
		const generation = ++detailRequestGeneration.current;
		detailAbortRef.current?.abort();
		if (!detailMode) return;
		if (!textureId) {
			detailAbortRef.current = null;
			setDetailTexture(null);
			setDetailLoading(false);
			return;
		}
		const controller = new AbortController();
		detailAbortRef.current = controller;
		setDetailLoading(true);
		try {
			const texture = await adminTextureLibraryService.getTexture(
				textureId,
				controller.signal,
			);
			if (generation !== detailRequestGeneration.current) return;
			setDetailTexture(texture);
			setDetailLoading(false);
		} catch (error) {
			if (generation !== detailRequestGeneration.current) return;
			if (isRequestCanceled(error)) {
				setDetailLoading(false);
				return;
			}
			setDetailTexture((current) =>
				current?.id === textureId ? current : null,
			);
			setDetailLoading(false);
			handleApiError(error);
		} finally {
			if (detailAbortRef.current === controller) {
				detailAbortRef.current = null;
			}
		}
	}, [detailMode, textureId]);

	useEffect(() => {
		void loadDetailTexture();
		return () => {
			detailAbortRef.current?.abort();
			detailAbortRef.current = null;
		};
	}, [loadDetailTexture]);

	const currentPage = list.currentPage;
	const totalPages = Math.max(1, Math.ceil(list.total / pageSize));
	const activeFilterCount =
		(keyword ? 1 : 0) +
		(textureType !== ALL_VALUE ? 1 : 0) +
		(libraryStatus !== modeDefaults.libraryStatus ? 1 : 0) +
		(published !== modeDefaults.published ? 1 : 0);
	const filtered = activeFilterCount > 0;

	const setFilters = useCallback(
		(nextValues: {
			keyword?: string;
			libraryStatus?: FilterValue<MinecraftTextureLibraryStatus>;
			pageSize?: TexturePageSize;
			published?: PublishedFilter;
			textureType?: FilterValue<MinecraftTextureType>;
		}) => {
			// The cursor list resets itself: every filter value is a list dep.
			setQuery(nextValues);
		},
		[setQuery],
	);

	const resetFilters = useCallback(() => {
		setQuery({
			keyword: "",
			libraryStatus: modeDefaults.libraryStatus,
			pageSize: DEFAULT_TEXTURE_PAGE_SIZE,
			published: modeDefaults.published,
			textureType: ALL_VALUE,
		});
	}, [modeDefaults, setQuery]);

	function openReviewDialog(action: ReviewAction, texture: LibraryTexture) {
		// Pin the submission identity. Reloading cannot retarget this decision.
		setReviewDialog({
			action,
			textureId: texture.id,
			roundId: texture.library_round_id ?? null,
		});
		setReviewNote(texture.library_review_note ?? "");
	}

	function closeReviewDialog() {
		if (submittingTextureId !== null) return;
		setReviewDialog(null);
		setReviewNote("");
	}

	function resolveReviewTexture(textureId: number): LibraryTexture | null {
		return (
			list.items.find((candidate) => candidate.id === textureId) ??
			(detailTexture?.id === textureId ? detailTexture : null)
		);
	}

	// The dialog hides itself as soon as its texture leaves the page data, but
	// the pinned review target and draft note would otherwise survive and
	// reopen the dialog if the texture shows up again later. Drop them once
	// the texture is gone; an in-flight submit keeps its state until it
	// settles, then this re-runs.
	const reviewTextureMissing =
		reviewDialog !== null &&
		resolveReviewTexture(reviewDialog.textureId) === null;
	useEffect(() => {
		if (!reviewTextureMissing || submittingTextureId !== null) return;
		setReviewDialog(null);
		setReviewNote("");
	}, [reviewTextureMissing, submittingTextureId]);

	function closeDeleteDialog(open: boolean) {
		if (open || submittingTextureId !== null) return;
		setDeleteDialog(null);
	}

	async function submitReviewAction(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (!reviewDialog) return;
		if (reviewDialog.action === "reject" && !reviewNote.trim()) {
			toast.error(t("admin.textureLibraryTexturesPage.reviewNoteRequired"));
			return;
		}

		// Reloaded data must still describe the exact round opened in the dialog.
		const actionTexture = resolveReviewTexture(reviewDialog.textureId);
		if (actionTexture === null) {
			// The texture left the current page state (filter change, reload);
			// the server may still know an active round, so ask for a reload
			// rather than guessing.
			toast.error(t("admin.textureLibraryTexturesPage.reviewUnavailable"));
			return;
		}
		const actionTextureId = actionTexture.id;
		// Review decisions target the texture's current review round.
		// Textures that never joined the library have no round to act on;
		// the row and detail actions disable themselves in that case, so
		// this guard only fires on a round that vanished between render and
		// submit.
		const actionRoundId = reviewDialog.roundId;
		if (
			actionRoundId == null ||
			actionTexture.library_round_id !== actionRoundId
		) {
			toast.error(t("admin.textureLibraryTexturesPage.reviewUnavailable"));
			return;
		}
		const payload: ReviewTextureLibraryTextureRequest = {
			review_note: reviewNote.trim() || null,
		};
		await runTextureAction(actionTextureId, async () => {
			try {
				const updated =
					reviewDialog.action === "approve"
						? await adminTextureLibraryService.approveTexture(
								actionRoundId,
								payload,
							)
						: reviewDialog.action === "reject"
							? await adminTextureLibraryService.rejectTexture(
									actionRoundId,
									payload,
								)
							: await adminTextureLibraryService.unpublishTexture(
									actionRoundId,
									payload,
								);
				list.setItems((current) =>
					current.map((texture) =>
						texture.id === updated.id ? updated : texture,
					),
				);
				setDetailTexture((current) =>
					current?.id === updated.id ? updated : current,
				);
				toast.success(
					t(`admin.textureLibraryTexturesPage.${reviewDialog.action}Success`),
				);
				setReviewDialog(null);
				setReviewNote("");
				if (!detailMode) await reload();
			} catch (error) {
				handleApiError(error);
			}
		});
	}

	async function confirmDeleteTexture() {
		if (!deleteDialog) return;
		const deletingTextureId = deleteDialog.texture.id;
		await runTextureAction(deletingTextureId, async () => {
			try {
				await adminTextureLibraryService.deleteTexture(deletingTextureId);
				list.setItems((current) =>
					current.filter((texture) => texture.id !== deletingTextureId),
				);
				setDetailTexture((current) =>
					current?.id === deletingTextureId ? null : current,
				);
				toast.success(t("admin.textureLibraryTexturesPage.deleteSuccess"));
				setDeleteDialog(null);
				if (detailMode) {
					navigate(detailBackPath, { replace: true });
				} else {
					await reload();
				}
			} catch (error) {
				handleApiError(error);
			}
		});
	}

	return {
		activeFilterCount,
		closeDeleteDialog,
		closeReviewDialog,
		confirmDeleteTexture,
		currentPage,
		deleteDialog,
		detailLoading,
		detailMode,
		detailTexture,
		filtered,
		filters: {
			keyword,
			libraryStatus,
			pageSize,
			published,
			textureType,
		},
		list,
		loadDetailTexture,
		openReviewDialog,
		resetFilters,
		resolveReviewTexture,
		reviewDialog,
		reviewNote,
		setDeleteDialog,
		setFilters,
		setReviewNote,
		submitReviewAction,
		submittingTextureId,
		textureId,
		totalPages,
	};
}
