import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Badge } from "@/components/ui/badge";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftPreviewPanel } from "@/components/yggdrasil/MinecraftPreviewPanel";
import { MinecraftSkinAvatar } from "@/components/yggdrasil/MinecraftSkinAvatar";
import { useClipboard } from "@/hooks/useClipboard";
import { shortMinecraftProfileUuid } from "@/lib/minecraftProfile";
import { cn } from "@/lib/utils";
import { accountPaths } from "@/router/routePaths";
import type { AccountOverviewData } from "./useAccountOverviewData";

export function IdentityCard({ data }: { data: AccountOverviewData }) {
	const { t } = useTranslation();
	const { copied, copy } = useClipboard();
	const primary = data.profiles[0] ?? null;
	const extraProfiles = data.profiles.slice(1);
	const hiddenCount = Math.max(0, data.profileTotal - data.profiles.length);
	const loading = data.identitiesLoading;

	const shortId = primary ? shortMinecraftProfileUuid(primary.id) : "";

	return (
		<section
			aria-labelledby="overview-identity-title"
			className="flex min-w-0 flex-col rounded-2xl bg-card p-6"
		>
			<div className="flex items-center justify-between gap-3">
				<Badge
					variant="outline"
					className="gap-1.5 rounded-lg border-border/60 bg-primary-soft/70 px-2.5 py-1 text-[11px] font-semibold tracking-[0.12em] text-primary uppercase"
				>
					<Icon name="User" className="size-3.5" />
					{t("account.overview.identitiesEyebrow")}
				</Badge>
				<Link
					to={accountPaths.profiles}
					className="inline-flex items-center gap-1 rounded-sm text-xs font-semibold text-primary hover:underline focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
				>
					{t("account.overview.manageAll")}
					<Icon name="ArrowRight" className="size-3.5" />
				</Link>
			</div>

			{loading ? (
				<div
					className="mt-5 grid flex-1 gap-4 sm:grid-cols-[minmax(0,1fr)_14rem]"
					role="status"
				>
					<span className="sr-only">
						{t("account.overview.identitiesLoading")}
					</span>
					<div className="grid content-center gap-3">
						<Skeleton className="h-9 w-40" />
						<Skeleton className="h-4 w-28" />
						<Skeleton className="h-4 w-48" />
						<Skeleton className="h-10 w-32 rounded-full" />
					</div>
					<Skeleton className="h-56 w-full rounded-2xl" />
				</div>
			) : primary ? (
				<div className="mt-4 grid flex-1 items-center gap-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,14rem)]">
					<div className="min-w-0">
						<h2
							id="overview-identity-title"
							className="truncate text-3xl font-semibold tracking-normal text-foreground"
						>
							{primary.name}
						</h2>
						<p className="mt-1 text-sm text-muted-foreground">
							{t("account.overview.identityType")}
						</p>
						<div className="mt-3 flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
							<span className="font-mono text-xs tracking-wide sm:text-sm">
								UUID · {shortId}
							</span>
							<button
								type="button"
								className="inline-flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
								aria-label={t("account.overview.uuidCopy")}
								title={t("account.overview.uuidCopy")}
								onClick={() => void copy(primary.id)}
							>
								<Icon
									name={copied ? "Check" : "Copy"}
									className={cn("size-4", copied && "text-primary")}
								/>
							</button>
						</div>

						{extraProfiles.length > 0 ? (
							<div className="mt-4 flex flex-wrap items-center gap-2">
								{extraProfiles.map((profile) => (
									<Link
										key={profile.id}
										to={accountPaths.profiles}
										className="inline-flex items-center gap-1.5 rounded-full border border-border/70 bg-secondary/50 py-1 pr-2.5 pl-1 text-xs font-medium text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
									>
										<MinecraftSkinAvatar
											name={profile.name}
											skinUrl={data.profileSkinUrls[profile.id] ?? null}
											className="size-5 rounded-full"
										/>
										<span className="max-w-24 truncate">{profile.name}</span>
									</Link>
								))}
								{hiddenCount > 0 ? (
									<span className="text-xs text-muted-foreground">
										{t("account.overview.moreIdentities", {
											count: hiddenCount,
										})}
									</span>
								) : null}
							</div>
						) : null}

						<Link
							to={accountPaths.profiles}
							className={cn(
								buttonVariants({ variant: "default", size: "lg" }),
								"mt-5 h-10 rounded-full px-5 text-sm font-semibold",
							)}
						>
							{t("account.overview.manageIdentity")}
							<Icon name="ArrowRight" className="size-4" />
						</Link>
					</div>

					<div className="min-w-0">
						{data.primaryTexturesLoading ? (
							<Skeleton className="h-56 w-full rounded-2xl" />
						) : (
							<MinecraftPreviewPanel
								label={primary.name}
								playerName={primary.name}
								skinUrl={data.primarySkinUrl}
								capeUrl={data.primaryCapeUrl}
								showHeader={false}
								emptyTitle={t("account.overview.identityNoSkinTitle")}
								emptyDescription={t(
									"account.overview.identityNoSkinDescription",
								)}
								failedTitle={t("profiles.previewFailedTitle")}
								failedDescription={t("profiles.previewFailedDescription")}
								noSkinLabel={t("profiles.noSkinTexture")}
								className="rounded-2xl border-border/50 bg-transparent shadow-none"
								frameClassName="h-[15rem] sm:h-[16.5rem]"
								skeletonClassName="h-[15rem] sm:h-[16.5rem]"
							/>
						)}
					</div>
				</div>
			) : (
				<div className="mt-5 flex flex-1 flex-col items-start justify-center rounded-2xl bg-secondary/45 p-6 sm:items-center sm:text-center">
					<div className="grid size-12 place-items-center rounded-2xl bg-primary-soft text-primary">
						<Icon name="User" className="size-6" />
					</div>
					<h2
						id="overview-identity-title"
						className="mt-4 text-lg font-semibold text-foreground"
					>
						{t("account.overview.identityEmptyTitle")}
					</h2>
					<p className="mt-1.5 max-w-sm text-sm leading-6 text-muted-foreground">
						{t("account.overview.identityEmptyDescription")}
					</p>
					<Link
						to={accountPaths.profiles}
						className={cn(
							buttonVariants({ variant: "default" }),
							"mt-4 h-10 rounded-full px-5",
						)}
					>
						<Icon name="Plus" className="size-4" />
						{t("account.overview.createFirstIdentity")}
					</Link>
				</div>
			)}
		</section>
	);
}
