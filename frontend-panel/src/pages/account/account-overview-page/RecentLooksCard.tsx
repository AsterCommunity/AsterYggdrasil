import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftTextureImagePreview } from "@/components/yggdrasil/MinecraftTextureImagePreview";
import { cn } from "@/lib/utils";
import { accountPaths } from "@/router/routePaths";
import type { MinecraftWardrobeTextureMetadata } from "@/types/api";

const RECENT_LOOK_SKELETON_KEYS = [
	"recent-look-skeleton-1",
	"recent-look-skeleton-2",
	"recent-look-skeleton-3",
	"recent-look-skeleton-4",
] as const;

export function RecentLooksCard({
	loading,
	textures,
}: {
	loading: boolean;
	textures: MinecraftWardrobeTextureMetadata[];
}) {
	const { t } = useTranslation();

	return (
		<section
			aria-labelledby="overview-recent-title"
			className="min-w-0 rounded-2xl bg-card p-6"
		>
			<div className="flex items-center justify-between gap-3">
				<div className="flex items-center gap-2">
					<Icon name="Clock" className="size-5 text-primary" />
					<h2
						id="overview-recent-title"
						className="text-xl font-semibold tracking-normal text-foreground"
					>
						{t("account.overview.recentTitle")}
					</h2>
				</div>
				<Link
					to={accountPaths.wardrobe}
					className="inline-flex items-center gap-1 rounded-sm text-xs font-semibold text-primary hover:underline focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
				>
					{t("account.overview.recentViewAll")}
					<Icon name="ArrowRight" className="size-3.5" />
				</Link>
			</div>

			{loading ? (
				<div
					className="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-4"
					role="status"
				>
					<span className="sr-only">{t("account.overview.recentLoading")}</span>
					{RECENT_LOOK_SKELETON_KEYS.map((key) => (
						<Skeleton key={key} className="h-40 rounded-xl" />
					))}
				</div>
			) : textures.length === 0 ? (
				<div className="mt-4 grid place-items-center rounded-xl bg-secondary/40 px-4 py-6 text-center">
					<div className="text-sm font-semibold text-foreground">
						{t("account.overview.recentEmptyTitle")}
					</div>
					<p className="mt-1.5 max-w-sm text-xs leading-5 text-muted-foreground">
						{t("account.overview.recentEmptyDescription")}
					</p>
					<Link
						to={accountPaths.wardrobe}
						className={cn(
							buttonVariants({ variant: "outline", size: "sm" }),
							"mt-4 h-9 rounded-full px-4 transition-[background-color,border-color,color,box-shadow,translate] duration-150 ease-out hover:-translate-y-0.5 motion-reduce:transition-none motion-reduce:hover:translate-y-0",
						)}
					>
						<Icon name="Upload" className="size-4" />
						{t("account.overview.recentAdd")}
					</Link>
				</div>
			) : (
				<div className="mt-4 grid grid-cols-2 gap-3 sm:grid-cols-4">
					{textures.map((texture) => (
						<Link
							key={texture.id}
							to={accountPaths.wardrobe}
							className="group min-w-0 rounded-xl focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
						>
							<div className="overflow-hidden rounded-xl bg-secondary transition-transform duration-150 group-hover:-translate-y-0.5 motion-reduce:transition-none motion-reduce:group-hover:translate-y-0">
								<MinecraftTextureImagePreview
									alt={texture.name}
									aspect="portrait"
									className="aspect-auto h-40"
									previewUrl={texture.preview_url}
									textureUrl={texture.url}
								/>
							</div>
							<div className="mt-2 min-w-0">
								<div className="truncate text-xs font-semibold text-foreground">
									{texture.name}
								</div>
								<div className="mt-0.5 text-[11px] text-muted-foreground">
									{t(`wardrobe.type.${texture.texture_type}`)}
								</div>
							</div>
						</Link>
					))}
					<Link
						to={accountPaths.wardrobe}
						className="flex min-h-40 flex-col items-center justify-center gap-2 rounded-xl bg-secondary/45 px-3 text-center text-xs font-semibold text-muted-foreground transition-[background-color,color,translate] duration-200 ease-out hover:-translate-y-0.5 hover:bg-primary-soft hover:text-primary focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none motion-reduce:transition-none motion-reduce:hover:translate-y-0"
					>
						<Icon name="Plus" className="size-6" />
						{t("account.overview.recentAdd")}
					</Link>
				</div>
			)}
		</section>
	);
}
