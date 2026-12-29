import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import { handleApiError } from "@/hooks/useApiError";
import { useClipboard } from "@/hooks/useClipboard";
import { useCursorList } from "@/hooks/useCursorList";
import {
	managedPageSizeField,
	useManagedListQueryState,
} from "@/hooks/useManagedListQueryState";
import { usePageTitle } from "@/hooks/usePageTitle";
import { adminExternalAuthService } from "@/services/adminService";
import type {
	AdminExternalAuthProviderInfo,
	AdminExternalAuthProviderPage,
	ExternalAuthProviderKindInfo,
} from "@/types/api";
import {
	DEFAULT_EXTERNAL_AUTH_PAGE_SIZE,
	EXTERNAL_AUTH_PAGE_SIZE_OPTIONS,
	formatTestResult,
	sortExternalAuthProviderKinds,
} from "./shared";

type ProviderCursor = NonNullable<AdminExternalAuthProviderPage["next_cursor"]>;

export function useAdminExternalAuthPageController() {
	const { t } = useTranslation();
	const [searchParams, setSearchParams] = useSearchParams();
	usePageTitle(t("admin.externalAuth.title"));

	const { query, setQuery } = useManagedListQueryState<{
		pageSize: (typeof EXTERNAL_AUTH_PAGE_SIZE_OPTIONS)[number];
	}>({
		schema: {
			pageSize: managedPageSizeField(
				EXTERNAL_AUTH_PAGE_SIZE_OPTIONS,
				DEFAULT_EXTERNAL_AUTH_PAGE_SIZE,
			),
		},
		searchParams,
		setSearchParams,
	});
	const pageSize = query.pageSize;
	const [providerKinds, setProviderKinds] = useState<
		ExternalAuthProviderKindInfo[]
	>([]);
	const [deletingProvider, setDeletingProvider] =
		useState<AdminExternalAuthProviderInfo | null>(null);
	const [testingId, setTestingId] = useState<number | null>(null);
	const { copy } = useClipboard();

	const loadProviderPage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: ProviderCursor | null;
			signal: AbortSignal;
		}) => {
			const page = await adminExternalAuthService.list(
				{
					limit: pageSize,
					after_display_name: cursor?.value,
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
		[pageSize],
	);
	const list = useCursorList<AdminExternalAuthProviderInfo, ProviderCursor>({
		deps: [pageSize],
		loadPage: loadProviderPage,
		onError: handleApiError,
	});
	const { currentPage } = list;
	const totalPages = Math.max(currentPage, Math.ceil(list.total / pageSize));

	// Provider kinds are static metadata for the whole page; load them once.
	useEffect(() => {
		const controller = new AbortController();
		adminExternalAuthService
			.kinds(controller.signal)
			.then((kinds) => {
				if (!controller.signal.aborted) {
					setProviderKinds(sortExternalAuthProviderKinds(kinds));
				}
			})
			.catch((error) => {
				if (!controller.signal.aborted) {
					handleApiError(error);
				}
			});
		return () => controller.abort();
	}, []);

	const updatePagination = useCallback(
		({
			pageSize: nextPageSize = pageSize,
		}: {
			pageSize?: (typeof EXTERNAL_AUTH_PAGE_SIZE_OPTIONS)[number];
		}) => {
			setQuery({ pageSize: nextPageSize });
		},
		[pageSize, setQuery],
	);

	async function copyCallback(value: string) {
		if (await copy(value)) {
			toast.success(t("common.copied"));
		} else {
			toast.error(t("errors.unexpected_error"));
		}
	}

	async function testProvider(provider: AdminExternalAuthProviderInfo) {
		try {
			setTestingId(provider.id);
			const result = await adminExternalAuthService.test(provider.id);
			toast.success(formatTestResult(t, result));
		} catch (error) {
			handleApiError(error);
		} finally {
			setTestingId(null);
		}
	}

	async function deleteProvider() {
		const provider = deletingProvider;
		if (!provider) return;
		try {
			await adminExternalAuthService.delete(provider.id);
			setDeletingProvider(null);
			toast.success(t("admin.externalAuth.deleted"));
			await list.reload();
		} catch (error) {
			handleApiError(error);
		}
	}

	return {
		currentPage,
		deletingProvider,
		list,
		pageSize,
		providerKinds,
		testingId,
		totalPages,
		updatePagination,
		actions: {
			copyCallback,
			deleteProvider,
			setDeletingProvider,
			testProvider,
		},
	};
}

export type AdminExternalAuthPageController = ReturnType<
	typeof useAdminExternalAuthPageController
>;
