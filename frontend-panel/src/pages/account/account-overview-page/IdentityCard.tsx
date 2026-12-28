import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftPreviewPanel } from "@/components/yggdrasil/MinecraftPreviewPanel";
import { cn } from "@/lib/utils";
import { accountPaths } from "@/router/routePaths";
import type { AccountOverviewData } from "./useAccountOverviewData";

export function IdentityCard({ data }: { data: AccountOverviewData }) {
	const { t } = useTranslation();
	const primary = data.profiles[0] ?? null;
	const loading = data.identitiesLoading;

	return (
		<section
			aria-labelledby="overview-identity-title"
			className="flex min-w-0 flex-col rounded-2xl bg-card p-6"
		>
			<div className="flex items-center justify-between gap-3">
				<div className="flex items-center gap-2">
					<Icon name="User" className="size-5 text-primary" />
					<h2
						id="overview-identity-title"
						className="text-xl font-semibold tracking-normal text-foreground"
					>
						{t("account.overview.identitiesTitle")}
					</h2>
				</div>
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
						<Skeleton className="h-10 w-32 rounded-full" />
					</div>
					<Skeleton className="h-[11.5rem] w-full rounded-2xl sm:h-[12.5rem]" />
				</div>
			) : primary ? (
				<div className="mt-4 grid flex-1 items-center gap-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,14rem)]">
					<div className="min-w-0">
						<h3 className="truncate text-3xl font-semibold tracking-normal text-foreground">
							{primary.name}
						</h3>
						<p className="mt-1 text-sm text-muted-foreground">
							{t("account.overview.identityType")}
						</p>
						<Link
							to={accountPaths.profiles}
							className={cn(
								buttonVariants({ variant: "default", size: "lg" }),
								"mt-4 h-10 rounded-full px-5 text-sm font-semibold",
							)}
						>
							{t("account.overview.manageIdentity")}
							<Icon name="ArrowRight" className="size-4" />
						</Link>
					</div>

					<div className="min-w-0">
						{data.primaryTexturesLoading ? (
							<Skeleton className="h-[11.5rem] w-full rounded-2xl sm:h-[12.5rem]" />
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
								frameClassName="h-[11.5rem] sm:h-[12.5rem]"
								skeletonClassName="h-[11.5rem] sm:h-[12.5rem]"
							/>
						)}
					</div>
				</div>
			) : (
				<div className="mt-5 flex flex-1 flex-col items-start justify-center rounded-2xl bg-secondary/45 p-6 sm:items-center sm:text-center">
					<div className="grid size-12 place-items-center rounded-2xl bg-primary-soft text-primary">
						<Icon name="User" className="size-6" />
					</div>
					<h3 className="mt-4 text-lg font-semibold text-foreground">
						{t("account.overview.identityEmptyTitle")}
					</h3>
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
