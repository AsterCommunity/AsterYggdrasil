import { useCallback, useReducer } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ListPagination } from "@/components/common/ListPagination";
import { RefreshButton } from "@/components/common/RefreshButton";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { getApiErrorMessage } from "@/hooks/useApiError";
import { useCursorList } from "@/hooks/useCursorList";
import {
	externalAuthKindIconPath,
	normalizeExternalAuthIconUrl,
} from "@/lib/externalAuthProviders";
import { cn } from "@/lib/utils";
import { externalAuthService } from "@/services/externalAuthService";
import type { DateTimeIdCursor, ExternalAuthLinkInfo } from "@/types/api";

const EXTERNAL_AUTH_LINK_PAGE_SIZE = 20;

type ExternalAuthLinksState = {
	busyIds: ReadonlySet<number>;
};

type ExternalAuthLinksAction =
	| { type: "set_busy_id"; value: number }
	| { type: "clear_busy_id"; value: number };

const externalAuthLinksInitialState: ExternalAuthLinksState = {
	busyIds: new Set(),
};

function externalAuthLinksReducer(
	state: ExternalAuthLinksState,
	action: ExternalAuthLinksAction,
): ExternalAuthLinksState {
	switch (action.type) {
		case "set_busy_id": {
			// Tracked per id: a second unbind must not re-enable the first
			// row's button while its request is still in flight.
			if (state.busyIds.has(action.value)) return state;
			const busyIds = new Set(state.busyIds);
			busyIds.add(action.value);
			return { ...state, busyIds };
		}
		case "clear_busy_id": {
			const busyIds = new Set(state.busyIds);
			busyIds.delete(action.value);
			return { ...state, busyIds };
		}
	}
}

function LinkProviderIcon({
	iconUrl,
	kind,
}: {
	iconUrl: string | null | undefined;
	kind: ExternalAuthLinkInfo["provider_kind"];
}) {
	const configuredIcon = normalizeExternalAuthIconUrl(iconUrl);
	const kindIcon = externalAuthKindIconPath(kind);

	return (
		<img
			src={configuredIcon || kindIcon}
			alt=""
			className="size-8 rounded-lg bg-secondary/60 object-contain p-1"
			onError={(event) => {
				if (
					configuredIcon &&
					event.currentTarget.dataset.fallbackTried !== "1"
				) {
					event.currentTarget.dataset.fallbackTried = "1";
					event.currentTarget.src = kindIcon;
				}
			}}
		/>
	);
}

export function ExternalAuthLinksSection() {
	const { t } = useTranslation();
	const [state, dispatch] = useReducer(
		externalAuthLinksReducer,
		externalAuthLinksInitialState,
	);
	const { busyIds } = state;

	const loadLinkPage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: DateTimeIdCursor | null;
			signal: AbortSignal;
		}) => {
			const page = await externalAuthService.listLinksPage(
				{
					limit: EXTERNAL_AUTH_LINK_PAGE_SIZE,
					after_created_at: cursor?.value,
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
		[],
	);
	const list = useCursorList<ExternalAuthLinkInfo, DateTimeIdCursor>({
		deps: [],
		loadPage: loadLinkPage,
		onError: (error: unknown) => toast.error(getApiErrorMessage(error)),
	});
	const { loading, total: linkTotal } = list;
	const links = list.items;

	async function unlink(link: ExternalAuthLinkInfo) {
		dispatch({ type: "set_busy_id", value: link.id });
		try {
			await externalAuthService.deleteLink(link.id);
			await list.reload();
			toast.success(t("personalSettings.externalAuthUnlinked"));
		} catch (error) {
			toast.error(getApiErrorMessage(error));
		} finally {
			dispatch({ type: "clear_busy_id", value: link.id });
		}
	}

	return (
		<div className="grid gap-4">
			<div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
				<div>
					<h3 className="text-base font-semibold text-foreground">
						{t("personalSettings.externalAuthTitle")}
					</h3>
					<p className="mt-1 text-sm leading-6 text-muted-foreground">
						{t("personalSettings.externalAuthDescription")}
					</p>
				</div>
				<RefreshButton loading={loading} onClick={() => void list.reload()} />
			</div>

			<div className="divide-y divide-border/60">
				{loading ? (
					<div className="py-4 text-sm text-muted-foreground">
						{t("common.loading")}
					</div>
				) : links.length === 0 ? (
					<div className="py-4 text-sm text-muted-foreground">
						{t("personalSettings.externalAuthEmpty")}
					</div>
				) : (
					links.map((link) => (
						<div
							key={link.id}
							className="grid gap-3 py-4 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center"
						>
							<div className="flex min-w-0 items-center gap-3">
								<LinkProviderIcon
									iconUrl={link.provider_icon_url}
									kind={link.provider_kind}
								/>
								<div className="min-w-0">
									<div className="truncate text-sm font-semibold">
										{link.provider_display_name}
									</div>
									<div className="mt-1 truncate text-xs text-muted-foreground">
										{link.email_snapshot ||
											link.display_name_snapshot ||
											link.subject}
									</div>
								</div>
							</div>
							<div className="flex flex-wrap items-center gap-2 sm:justify-end">
								<Badge variant="outline" className="rounded-md">
									{link.provider_kind}
								</Badge>
								<Button
									type="button"
									size="sm"
									variant="outline"
									disabled={busyIds.has(link.id)}
									onClick={() => void unlink(link)}
									className="border-destructive/35 text-destructive hover:border-destructive/60 hover:bg-destructive/10 hover:text-destructive"
								>
									<Icon
										name={busyIds.has(link.id) ? "Spinner" : "Trash"}
										className={cn(
											"mr-2 size-4",
											busyIds.has(link.id) && "animate-spin",
										)}
									/>
									{t("personalSettings.externalAuthUnlink")}
								</Button>
							</div>
						</div>
					))
				)}
			</div>
			<ListPagination
				currentPage={list.currentPage}
				nextDisabled={list.nextPageDisabled}
				onNext={list.goNext}
				onPrevious={list.goPrevious}
				pageSize={EXTERNAL_AUTH_LINK_PAGE_SIZE}
				prevDisabled={list.prevPageDisabled}
				total={linkTotal}
				totalPages={list.totalPages}
			/>
		</div>
	);
}
