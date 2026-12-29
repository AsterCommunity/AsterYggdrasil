import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import {
	Link,
	useLocation,
	useNavigate,
	useSearchParams,
} from "react-router-dom";
import {
	ADMIN_TABLE_MONO_TEXT_CLASS,
	ADMIN_TABLE_MUTED_TEXT_CLASS,
	AdminTableCell,
	AdminTableHead,
	AdminTableHeader,
	AdminTableRow,
} from "@/components/common/AdminTable";
import { AdminTableList } from "@/components/common/AdminTableList";
import { DateTimeText } from "@/components/common/DateTimeText";
import { FilterToolbar } from "@/components/common/FilterToolbar";
import { ListPagination } from "@/components/common/ListPagination";
import { RefreshButton } from "@/components/common/RefreshButton";
import { UserIdentity } from "@/components/common/UserIdentity";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { MinecraftProfileAvatar } from "@/components/yggdrasil/MinecraftProfileAvatar";
import { useAdminUsersByIds } from "@/hooks/useAdminUsersByIds";
import { handleApiError } from "@/hooks/useApiError";
import { useCursorList } from "@/hooks/useCursorList";
import { useDebouncedQueryDraft } from "@/hooks/useDebouncedQueryDraft";
import {
	managedPageSizeField,
	managedStringField,
	useManagedListQueryState,
} from "@/hooks/useManagedListQueryState";
import { usePageTitle } from "@/hooks/usePageTitle";
import { getUserDisplayName } from "@/lib/user";
import { adminReturnToState } from "@/router/returnTo";
import { adminMinecraftProfilePath, adminUserPath } from "@/router/routePaths";
import { adminMinecraftProfileService } from "@/services/adminService";
import type { AdminMinecraftProfileInfo, AdminUserInfo } from "@/types/api";

const PROFILE_PAGE_SIZE_OPTIONS = [20, 50, 100] as const;
const DEFAULT_PROFILE_PAGE_SIZE = 20 as const;
type ProfilePageSize = (typeof PROFILE_PAGE_SIZE_OPTIONS)[number];
type ProfileCursor = { id: number };

export default function AdminMinecraftProfilesPage() {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const location = useLocation();
	const [searchParams, setSearchParams] = useSearchParams();
	usePageTitle(t("admin.minecraftProfilesPage.pageTitle"));

	const { query, setQuery } = useManagedListQueryState<{
		query: string;
		pageSize: ProfilePageSize;
	}>({
		schema: {
			query: managedStringField("query"),
			pageSize: managedPageSizeField(
				PROFILE_PAGE_SIZE_OPTIONS,
				DEFAULT_PROFILE_PAGE_SIZE,
			),
		},
		searchParams,
		setSearchParams,
	});
	const { pageSize } = query;
	const committedQuery = query.query;
	const {
		draft: searchDraft,
		resetDraft: resetSearchDraft,
		setDraft: setSearchDraft,
	} = useDebouncedQueryDraft({
		initial: committedQuery,
		sourceKey: committedQuery,
		normalize: (value) => value.trim(),
		onCommit: (value) => setQuery({ query: value }),
	});

	const loadProfilePage = useCallback(
		async ({
			cursor,
			signal,
		}: {
			cursor: ProfileCursor | null;
			signal: AbortSignal;
		}) => {
			const page = await adminMinecraftProfileService.list(
				{
					limit: pageSize,
					after_id: cursor?.id,
					query: committedQuery || undefined,
				},
				signal,
			);
			return {
				items: page.items,
				nextCursor: page.next_cursor ?? null,
				total: page.total,
			};
		},
		[committedQuery, pageSize],
	);
	const list = useCursorList<AdminMinecraftProfileInfo, ProfileCursor>({
		deps: [committedQuery, pageSize],
		loadPage: loadProfilePage,
		onError: handleApiError,
	});
	const { currentPage, totalPages } = {
		currentPage: list.currentPage,
		totalPages: Math.max(list.currentPage, Math.ceil(list.total / pageSize)),
	};
	const activeFilterCount = committedQuery.length > 0 ? 1 : 0;
	const usersById = useAdminUsersByIds(
		list.items.map((profile) => profile.user_id),
	);

	const resetFilters = useCallback(() => {
		resetSearchDraft();
		setQuery({ query: "" });
	}, [resetSearchDraft, setQuery]);

	const pagination = useMemo(
		() => (
			<ListPagination
				total={list.total}
				currentPage={currentPage}
				totalPages={totalPages}
				pageSize={pageSize}
				pageSizeOptions={PROFILE_PAGE_SIZE_OPTIONS}
				prevDisabled={list.prevPageDisabled}
				nextDisabled={list.nextPageDisabled}
				onPrevious={list.goPrevious}
				onNext={list.goNext}
				onPageSizeChange={(next) => {
					setQuery({ pageSize: next });
				}}
			/>
		),
		[
			currentPage,
			list.goNext,
			list.goPrevious,
			list.nextPageDisabled,
			list.prevPageDisabled,
			list.total,
			pageSize,
			setQuery,
			totalPages,
		],
	);

	const headerRow = useMemo(
		() => (
			<AdminTableHeader>
				<AdminTableRow>
					<AdminTableHead className="min-w-[260px]">
						{t("common.name")}
					</AdminTableHead>
					<AdminTableHead className="w-40">
						{t("admin.minecraftProfilesPage.owner")}
					</AdminTableHead>
					<AdminTableHead className="w-32">
						{t("admin.minecraftProfilesPage.model")}
					</AdminTableHead>
					<AdminTableHead className="w-44">
						{t("admin.minecraftProfilesPage.uploadableTextures")}
					</AdminTableHead>
					<AdminTableHead className="w-44">
						{t("admin.minecraftProfilesPage.updated")}
					</AdminTableHead>
				</AdminTableRow>
			</AdminTableHeader>
		),
		[t],
	);

	return (
		<AppPageShell>
			<AdminPageHeader
				title={t("admin.minecraftProfilesPage.pageTitle")}
				description={t("admin.minecraftProfilesPage.pageDescription")}
				actions={
					<RefreshButton
						loading={list.loading}
						onClick={() => void list.reload()}
					/>
				}
				toolbar={
					<FilterToolbar
						activeFilterCount={activeFilterCount}
						onResetFilters={resetFilters}
						search={{
							value: searchDraft,
							onChange: setSearchDraft,
							placeholder: t("admin.minecraftProfilesPage.searchPlaceholder"),
						}}
					/>
				}
			/>

			<AdminTableList
				loading={list.loading}
				items={list.items}
				columns={5}
				rows={6}
				emptyIcon={<Icon name="User" className="size-5" />}
				emptyTitle={t("admin.minecraftProfilesPage.emptyTitle")}
				emptyDescription={t("admin.minecraftProfilesPage.emptyDescription")}
				filtered={activeFilterCount > 0}
				filteredEmptyTitle={t("admin.minecraftProfilesPage.filteredEmptyTitle")}
				filteredEmptyDescription={t(
					"admin.minecraftProfilesPage.filteredEmptyDescription",
				)}
				filteredEmptyAction={
					<Button type="button" variant="outline" onClick={resetFilters}>
						{t("admin.clearFilters")}
					</Button>
				}
				headerRow={headerRow}
				pagination={pagination}
				renderRow={(profile) => (
					<AdminMinecraftProfileRow
						key={profile.id}
						ownerUser={usersById[profile.user_id] ?? null}
						profile={profile}
						onOpen={() =>
							void navigate(adminMinecraftProfilePath(profile.uuid), {
								state: adminReturnToState(location),
							})
						}
					/>
				)}
			/>
		</AppPageShell>
	);
}

function AdminMinecraftProfileRow({
	onOpen,
	ownerUser,
	profile,
}: {
	onOpen: () => void;
	ownerUser: AdminUserInfo | null;
	profile: AdminMinecraftProfileInfo;
}) {
	const { t } = useTranslation();
	const location = useLocation();
	const uploadableTextures = profile.uploadable_textures
		.split(",")
		.map((value) => value.trim())
		.filter(Boolean);

	return (
		<AdminTableRow
			className="cursor-pointer"
			tabIndex={0}
			onClick={onOpen}
			onKeyDown={(event) => {
				if (event.key === "Enter" || event.key === " ") {
					event.preventDefault();
					onOpen();
				}
			}}
		>
			<AdminTableCell>
				<div className="flex min-w-0 items-center gap-3">
					<MinecraftProfileAvatar
						name={profile.name}
						profileUuid={profile.uuid}
						className="size-10"
					/>
					<div className="min-w-0">
						<div className="truncate font-medium text-foreground">
							{profile.name}
						</div>
						<div className={ADMIN_TABLE_MONO_TEXT_CLASS}>{profile.uuid}</div>
					</div>
				</div>
			</AdminTableCell>
			<AdminTableCell>
				{ownerUser ? (
					<Link
						to={adminUserPath(ownerUser.id)}
						state={adminReturnToState(location)}
						className="flex min-w-0 items-center rounded-md outline-none transition-colors hover:text-primary focus-visible:ring-3 focus-visible:ring-ring/35"
						onClick={(event) => event.stopPropagation()}
						onKeyDown={(event) => event.stopPropagation()}
					>
						<UserIdentity
							avatar={ownerUser.profile.avatar}
							id={ownerUser.id}
							name={getUserDisplayName(ownerUser)}
							username={ownerUser.username}
						/>
					</Link>
				) : (
					<span className={ADMIN_TABLE_MUTED_TEXT_CLASS}>
						{t("admin.minecraftProfilesPage.ownerUser", {
							id: profile.user_id,
						})}
					</span>
				)}
			</AdminTableCell>
			<AdminTableCell>
				<Badge
					variant="outline"
					className="rounded-md bg-secondary font-mono text-muted-foreground"
				>
					{profile.texture_model}
				</Badge>
			</AdminTableCell>
			<AdminTableCell>
				{uploadableTextures.length > 0 ? (
					<div className="flex flex-wrap gap-1.5">
						{uploadableTextures.map((type) => (
							<Badge
								key={type}
								variant="outline"
								className="rounded-md bg-secondary text-muted-foreground"
							>
								{t(`wardrobe.type.${type}`)}
							</Badge>
						))}
					</div>
				) : (
					<span className={ADMIN_TABLE_MUTED_TEXT_CLASS}>-</span>
				)}
			</AdminTableCell>
			<AdminTableCell>
				<DateTimeText
					value={profile.updated_at}
					className={ADMIN_TABLE_MUTED_TEXT_CLASS}
				/>
			</AdminTableCell>
		</AdminTableRow>
	);
}
