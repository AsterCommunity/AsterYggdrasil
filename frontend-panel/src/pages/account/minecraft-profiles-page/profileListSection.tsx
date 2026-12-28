import type { FormEvent } from "react";
import { useTranslation } from "react-i18next";
import type { MinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import { AdminOffsetPagination } from "@/components/admin/AdminOffsetPagination";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
	ContextMenu,
	ContextMenuContent,
	ContextMenuItem,
	ContextMenuSeparator,
	ContextMenuTrigger,
} from "@/components/ui/context-menu";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftSkinAvatar } from "@/components/yggdrasil/MinecraftSkinAvatar";
import { shortMinecraftProfileUuid } from "@/lib/minecraftProfile";
import { cn } from "@/lib/utils";
import type { YggdrasilProfile } from "@/types/api";

const PROFILE_PAGE_SIZE_OPTIONS = [5, 10] as const;

export function ProfilesPageHeader() {
	const { t } = useTranslation();

	return (
		<header className="max-w-2xl">
			<h1 className="text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl">
				{t("profiles.title")}
			</h1>
			<p className="mt-3 text-sm leading-6 text-muted-foreground sm:text-base">
				{t("profiles.description")}
			</p>
		</header>
	);
}

export function ProfileListSection({
	controller,
}: {
	controller: MinecraftProfilesPageController;
}) {
	const { t } = useTranslation();
	const {
		dispatch,
		loading,
		onChangePageSize,
		onCreateProfile,
		onNextProfilePage,
		onOpenRenameDialog,
		onPreviousProfilePage,
		profileCurrentPage,
		accountQuotas,
		profileName,
		profileNextDisabled,
		profileQuotaReached,
		profilePageSize,
		profilePrevDisabled,
		profileSkinUrls,
		profilesLoading,
		profileTotal,
		profileTotalPages,
		profiles,
		query,
		searchBusy,
		selectedUuid,
	} = controller;

	return (
		<section className="min-w-0 self-start rounded-2xl bg-card p-5 sm:p-6">
			<div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
				<div className="flex items-center gap-2 text-sm font-semibold">
					<Icon name="User" className="size-4 text-primary" />
					{t("profiles.directoryTitle")}
				</div>
				<div className="relative sm:w-64">
					<Icon
						name={searchBusy ? "Spinner" : "MagnifyingGlass"}
						aria-hidden="true"
						data-testid={
							searchBusy ? "profile-search-spinner" : "profile-search-icon"
						}
						className={cn(
							"absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground",
							searchBusy && "animate-spin text-primary",
						)}
					/>
					<Input
						value={query}
						placeholder={t("profiles.searchPlaceholder")}
						className="rounded-xl pl-9"
						onChange={(event) =>
							dispatch({ type: "query", value: event.currentTarget.value })
						}
					/>
				</div>
			</div>

			<div className="mt-5 grid gap-4">
				<ProfileCreateForm
					accountQuotas={accountQuotas}
					loading={loading}
					profileName={profileName}
					profileQuotaReached={profileQuotaReached}
					dispatch={dispatch}
					onSubmit={onCreateProfile}
				/>
				{profilesLoading && profiles.length === 0 ? (
					<ProfileListSkeleton />
				) : (
					<>
						<ProfileList
							dispatch={dispatch}
							profileSkinUrls={profileSkinUrls}
							profiles={profiles}
							query={query}
							selectedUuid={selectedUuid}
							onOpenRenameDialog={onOpenRenameDialog}
						/>
						{profiles.length > 0 ? (
							<AdminOffsetPagination
								currentPage={profileCurrentPage}
								nextDisabled={profileNextDisabled}
								onNext={onNextProfilePage}
								onPageSizeChange={onChangePageSize}
								onPrevious={onPreviousProfilePage}
								pageSize={String(profilePageSize)}
								pageSizeOptions={PROFILE_PAGE_SIZE_OPTIONS.map((pageSize) => ({
									label: t("admin.pagination.pageSizeOption", {
										count: pageSize,
									}),
									value: String(pageSize),
								}))}
								prevDisabled={profilePrevDisabled}
								total={profileTotal}
								totalPages={profileTotalPages}
							/>
						) : null}
					</>
				)}
			</div>
		</section>
	);
}

const PROFILE_LIST_SKELETON_KEYS = [
	"profile-list-skeleton-1",
	"profile-list-skeleton-2",
	"profile-list-skeleton-3",
] as const;

function ProfileListSkeleton() {
	const { t } = useTranslation();
	return (
		<div className="grid gap-2.5" role="status">
			<span className="sr-only">{t("common.loading")}</span>
			{PROFILE_LIST_SKELETON_KEYS.map((key) => (
				<div
					key={key}
					className="flex items-center gap-3 rounded-xl bg-secondary/45 p-2.5"
				>
					<Skeleton className="size-12 shrink-0 rounded-xl" />
					<div className="grid min-w-0 flex-1 gap-2">
						<Skeleton className="h-3.5 w-28" />
						<Skeleton className="h-3 w-40" />
					</div>
					<Skeleton className="size-8 shrink-0 rounded-lg" />
				</div>
			))}
		</div>
	);
}

type ProfilesDispatch = MinecraftProfilesPageController["dispatch"];

function ProfileCreateForm({
	accountQuotas,
	dispatch,
	loading,
	onSubmit,
	profileName,
	profileQuotaReached,
}: {
	accountQuotas: MinecraftProfilesPageController["accountQuotas"];
	dispatch: ProfilesDispatch;
	loading: boolean;
	onSubmit: (event: FormEvent<HTMLFormElement>) => void;
	profileName: string;
	profileQuotaReached: boolean;
}) {
	const { t } = useTranslation();
	const quotaHint =
		accountQuotas && accountQuotas.max_profiles > 0
			? profileQuotaReached
				? t("profiles.quotaReached", {
						used: accountQuotas.used_profiles,
						max: accountQuotas.max_profiles,
					})
				: t("profiles.quotaRemaining", {
						used: accountQuotas.used_profiles,
						max: accountQuotas.max_profiles,
						remaining: accountQuotas.remaining_profiles ?? 0,
					})
			: null;

	return (
		<div className="rounded-xl bg-secondary/45 p-4">
			<div className="text-sm font-semibold">{t("profiles.createTitle")}</div>
			<p className="mt-1 text-xs leading-5 text-muted-foreground">
				{t("profiles.createDescription")}
			</p>
			{quotaHint ? (
				<p
					role="status"
					className={cn(
						"mt-1.5 text-xs",
						profileQuotaReached
							? "font-medium text-destructive"
							: "text-muted-foreground",
					)}
				>
					{quotaHint}
				</p>
			) : null}
			<form
				className="mt-3 grid min-w-0 gap-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end"
				onSubmit={onSubmit}
			>
				<div className="grid gap-1.5">
					<Label htmlFor="profile-name">{t("profiles.profileName")}</Label>
					<Input
						id="profile-name"
						value={profileName}
						placeholder={t("profiles.createPlaceholder")}
						required
						className="rounded-xl bg-card"
						onChange={(event) =>
							dispatch({
								type: "profileName",
								value: event.currentTarget.value,
							})
						}
					/>
				</div>
				<Button
					type="submit"
					disabled={loading || !profileName.trim() || profileQuotaReached}
					className="rounded-xl sm:min-w-28"
				>
					<Icon name={loading ? "Spinner" : "Plus"} className="size-4" />
					{t("common.create")}
				</Button>
			</form>
		</div>
	);
}

function ProfileList({
	dispatch,
	onOpenRenameDialog,
	profileSkinUrls,
	profiles,
	query,
	selectedUuid,
}: {
	dispatch: ProfilesDispatch;
	onOpenRenameDialog: (profile: { id: string; name: string }) => void;
	profileSkinUrls: Record<string, string | null>;
	profiles: YggdrasilProfile[];
	query: string;
	selectedUuid: string;
}) {
	const { t } = useTranslation();

	if (profiles.length === 0 && !query.trim()) {
		return (
			<div className="rounded-xl bg-secondary/40 px-4 py-8 text-center">
				<div className="grid mx-auto size-11 place-items-center rounded-xl bg-primary-soft text-primary">
					<Icon name="User" className="size-5" />
				</div>
				<div className="mt-3 font-semibold text-foreground">
					{t("profiles.noProfiles")}
				</div>
				<p className="mt-1.5 text-sm leading-6 text-muted-foreground">
					{t("profiles.noProfilesDescription")}
				</p>
			</div>
		);
	}

	if (profiles.length === 0) {
		return (
			<div className="rounded-xl bg-secondary/40 px-4 py-8 text-center text-sm text-muted-foreground">
				{t("profiles.noSearchResults")}
			</div>
		);
	}

	return (
		<div className="grid gap-2.5">
			{profiles.map((profile) => (
				<ProfileCard
					key={profile.id}
					dispatch={dispatch}
					profile={profile}
					skinUrl={profileSkinUrls[profile.id] ?? null}
					selected={profile.id === selectedUuid}
					onOpenRenameDialog={onOpenRenameDialog}
				/>
			))}
		</div>
	);
}

function ProfileCard({
	dispatch,
	onOpenRenameDialog,
	profile,
	selected,
	skinUrl,
}: {
	dispatch: ProfilesDispatch;
	onOpenRenameDialog: (profile: { id: string; name: string }) => void;
	profile: YggdrasilProfile;
	selected: boolean;
	skinUrl: string | null;
}) {
	const { t } = useTranslation();

	return (
		<ContextMenu>
			<ContextMenuTrigger
				data-testid={`profile-card-${profile.id}`}
				className={cn(
					"flex items-center gap-2 rounded-xl p-2.5 transition-colors duration-150",
					selected
						? "bg-primary-soft/75"
						: "bg-secondary/45 hover:bg-secondary/75",
				)}
			>
				<button
					type="button"
					onClick={() => dispatch({ type: "selectedUuid", value: profile.id })}
					className="flex min-w-0 flex-1 items-center gap-3 rounded-lg px-1 py-0.5 text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/30"
				>
					<MinecraftSkinAvatar
						name={profile.name}
						testId={`profile-skin-avatar-${profile.id}`}
						imageTestId={`profile-skin-avatar-image-${profile.id}`}
						skinUrl={skinUrl}
						className="size-12"
					/>
					<span className="min-w-0 flex-1">
						<span className="flex min-w-0 items-center gap-2">
							<span className="truncate font-semibold text-foreground">
								{profile.name}
							</span>
							{selected ? (
								<Badge
									variant="outline"
									className="shrink-0 rounded-md border-primary/25 bg-card text-primary"
								>
									{t("profiles.selected")}
								</Badge>
							) : null}
						</span>
						<span className="mt-0.5 block truncate font-mono text-[11px] text-muted-foreground">
							{shortMinecraftProfileUuid(profile.id)}
						</span>
					</span>
				</button>
				<DropdownMenu>
					<DropdownMenuTrigger
						render={
							<Button
								type="button"
								size="icon"
								variant="ghost"
								data-testid={`profile-actions-${profile.id}`}
								aria-label={t("profiles.moreActionsFor", {
									name: profile.name,
								})}
							/>
						}
					>
						<Icon name="DotsThree" className="size-5" />
					</DropdownMenuTrigger>
					<DropdownMenuContent
						align="end"
						className="w-44 border-border/70 bg-popover/95 p-1.5 text-popover-foreground shadow-xl shadow-black/10 backdrop-blur-xl"
					>
						<ProfileCardMenuItems
							dispatch={dispatch}
							onOpenRenameDialog={onOpenRenameDialog}
							profile={profile}
						/>
					</DropdownMenuContent>
				</DropdownMenu>
			</ContextMenuTrigger>
			<ContextMenuContent className="w-44 border-border/70 bg-popover/95 p-1.5 text-popover-foreground shadow-xl shadow-black/10 backdrop-blur-xl">
				<ProfileCardMenuItems
					dispatch={dispatch}
					onOpenRenameDialog={onOpenRenameDialog}
					profile={profile}
				/>
			</ContextMenuContent>
		</ContextMenu>
	);
}

function ProfileCardMenuItems({
	dispatch,
	onOpenRenameDialog,
	profile,
}: {
	dispatch: ProfilesDispatch;
	onOpenRenameDialog: (profile: { id: string; name: string }) => void;
	profile: YggdrasilProfile;
}) {
	const { t } = useTranslation();

	return (
		<>
			<ContextMenuItem
				render={
					<button
						type="button"
						data-testid={`profile-textures-action-${profile.id}`}
					/>
				}
				className="flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm transition-colors hover:bg-accent focus:bg-accent"
				onClick={() => {
					dispatch({ type: "selectedUuid", value: profile.id });
					dispatch({ type: "textureManageDialogOpen", value: true });
				}}
			>
				<Icon name="TShirt" className="size-4 text-muted-foreground" />
				<span>{t("profiles.manageTexturesAction")}</span>
			</ContextMenuItem>
			<ContextMenuItem
				render={
					<button
						type="button"
						data-testid={`profile-rename-action-${profile.id}`}
					/>
				}
				className="flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm transition-colors hover:bg-accent focus:bg-accent"
				onClick={() => onOpenRenameDialog(profile)}
			>
				<Icon name="PencilSimple" className="size-4 text-muted-foreground" />
				<span>{t("profiles.renameShortAction")}</span>
			</ContextMenuItem>
			<ContextMenuSeparator className="my-1 h-px bg-border/60" />
			<ContextMenuItem
				render={
					<button
						type="button"
						data-testid={`profile-card-delete-action-${profile.id}`}
					/>
				}
				variant="destructive"
				className="flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm text-destructive transition-colors hover:bg-destructive/10 focus:bg-destructive/10"
				onClick={() => {
					dispatch({ type: "selectedUuid", value: profile.id });
					dispatch({ type: "deleteProfileDialogOpen", value: true });
				}}
			>
				<Icon name="Trash" className="size-4" />
				<span>{t("profiles.deleteProfileAction")}</span>
			</ContextMenuItem>
		</>
	);
}
