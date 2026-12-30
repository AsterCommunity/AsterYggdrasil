import { useTranslation } from "react-i18next";
import {
	CapabilityBanList,
	countRestrictedScopes,
} from "@/components/account/CapabilityBanStatus";
import { Icon } from "@/components/ui/icon";
import { cn } from "@/lib/utils";
import type { AccountUserBanInfo } from "@/types/api";

export function OverviewHero({
	bans,
	displayName,
}: {
	bans: AccountUserBanInfo[];
	displayName: string;
}) {
	const { t } = useTranslation();
	const active = bans.length > 0;
	const restrictedScopeCount = countRestrictedScopes(bans);

	return (
		<section
			aria-labelledby="overview-hero-title"
			className="relative overflow-hidden rounded-[1.75rem]"
		>
			<img
				aria-hidden="true"
				src={`${import.meta.env.BASE_URL}static/images/home-hero.webp`}
				alt=""
				className="absolute inset-y-0 right-0 hidden h-full w-[66%] object-cover object-center opacity-95 sm:block dark:opacity-60"
				style={{
					WebkitMaskImage:
						"linear-gradient(to right, transparent 0%, black 40%)",
					maskImage: "linear-gradient(to right, transparent 0%, black 40%)",
				}}
			/>
			<div
				aria-hidden="true"
				className="absolute inset-0 bg-gradient-to-r from-background via-background/85 to-transparent"
			/>
			<div
				className={cn(
					"relative grid gap-6 px-6 py-8 sm:px-9 sm:py-10 lg:py-12",
					active &&
						"lg:grid-cols-[minmax(0,1fr)_minmax(0,24rem)] lg:items-center",
				)}
			>
				<div className="max-w-3xl">
					<h1
						id="overview-hero-title"
						className="text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
					>
						{t("account.welcome", { username: displayName })}
					</h1>
					<p className="mt-3 max-w-xl text-sm leading-6 text-muted-foreground sm:text-base">
						{t("account.overview.subtitle")}
					</p>
					{active ? (
						<p
							role="status"
							className="mt-4 inline-flex w-fit max-w-full flex-wrap items-center gap-2 rounded-full bg-warning/15 px-3 py-1.5 text-xs font-semibold text-warning"
						>
							<Icon name="Warning" className="size-4 shrink-0" />
							<span>
								{t("account.bans.activeSummary", {
									count: restrictedScopeCount,
								})}
							</span>
						</p>
					) : null}
				</div>
				{active ? (
					<aside
						aria-label={t("account.bans.title")}
						className="min-w-0 rounded-2xl bg-card/90 p-4 backdrop-blur-sm sm:p-5"
					>
						<h2 className="text-sm font-semibold text-foreground">
							{t("account.bans.title")}
						</h2>
						<div className="mt-3 max-h-[18rem] overflow-y-auto">
							<CapabilityBanList bans={bans} itemClassName="bg-secondary/50" />
						</div>
					</aside>
				) : null}
			</div>
		</section>
	);
}
