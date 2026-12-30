import { useTranslation } from "react-i18next";
import { DateTimeText } from "@/components/common/DateTimeText";
import { Badge } from "@/components/ui/badge";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import {
	permissionLabel,
	permissionLabels,
	useRegistryPermissions,
} from "@/lib/permissionRegistry";
import { cn } from "@/lib/utils";
import type { AccountUserBanInfo } from "@/types/api";

/**
 * Active capability restrictions for the signed-in account: scope chips,
 * the reason shown to the player and the time window.
 */
export function CapabilityBanList({
	bans,
	itemClassName,
}: {
	bans: AccountUserBanInfo[];
	itemClassName?: string;
}) {
	const { t } = useTranslation();
	const registry = useRegistryPermissions("capability");
	const labels = permissionLabels(
		registry.status === "ready" ? registry.permissions : [],
	);

	return (
		<ul className="grid gap-2">
			{bans.map((ban) => (
				<li
					key={ban.id}
					className={cn("rounded-xl p-3", itemClassName ?? "bg-card/80")}
				>
					<div className="flex flex-wrap items-center gap-1.5">
						{ban.scopes.map((scope) => {
							const descriptor = labels.get(scope);
							return (
								<Badge
									key={scope}
									variant="outline"
									className="max-w-full rounded-md border-border/70 bg-card text-foreground"
								>
									<span className="min-w-0 truncate">
										{descriptor ? permissionLabel(descriptor, t) : scope}
									</span>
								</Badge>
							);
						})}
					</div>
					<p className="mt-2 text-xs leading-5 text-muted-foreground">
						{ban.reason}
					</p>
					<div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
						<span className="inline-flex items-center gap-1">
							<span>{t("account.bans.startsAt")}:</span>
							<DateTimeText value={ban.starts_at} />
						</span>
						<span>
							{ban.expires_at ? (
								<>
									<span>{t("account.bans.expiresAt")}: </span>
									<DateTimeText value={ban.expires_at} />
								</>
							) : (
								t("account.bans.noExpiration")
							)}
						</span>
					</div>
				</li>
			))}
		</ul>
	);
}

/** Counts the distinct restricted capability scopes across active bans. */
export function countRestrictedScopes(bans: AccountUserBanInfo[]) {
	return new Set(bans.flatMap((ban) => ban.scopes)).size;
}

/**
 * Account settings capability state card for the signed-in player: a clear
 * summary when unrestricted, or the active bans when restricted.
 */
export function CapabilityBanStatusCard({
	bans,
	loading,
	unavailable,
}: {
	bans: AccountUserBanInfo[];
	loading: boolean;
	unavailable: boolean;
}) {
	const { t } = useTranslation();

	if (loading) {
		return (
			<section
				aria-busy="true"
				aria-label={t("account.bans.title")}
				className="rounded-2xl bg-card p-5"
			>
				<div className="flex items-center gap-3">
					<Skeleton className="size-10 rounded-xl" />
					<div className="grid gap-2">
						<Skeleton className="h-4 w-28" />
						<Skeleton className="h-3 w-48" />
					</div>
				</div>
			</section>
		);
	}

	if (unavailable) {
		return (
			<section
				aria-labelledby="settings-capability-status-title"
				className="rounded-2xl bg-card p-5"
			>
				<div className="flex items-start gap-3">
					<span className="grid size-10 shrink-0 place-items-center rounded-xl bg-secondary/60 text-muted-foreground">
						<Icon name="Warning" className="size-5" />
					</span>
					<div className="min-w-0">
						<h2
							id="settings-capability-status-title"
							className="text-sm font-semibold text-foreground"
						>
							{t("account.bans.title")}
						</h2>
						<p className="mt-0.5 text-xs leading-5 text-muted-foreground">
							{t("account.bans.unavailable")}
						</p>
					</div>
				</div>
			</section>
		);
	}

	const active = bans.length > 0;
	const restrictedScopeCount = countRestrictedScopes(bans);
	return (
		<section
			aria-labelledby="settings-capability-status-title"
			className={cn("rounded-2xl p-5", active ? "bg-warning/10" : "bg-card")}
		>
			<div className="flex items-start gap-3">
				<span
					className={cn(
						"grid size-10 shrink-0 place-items-center rounded-xl",
						active
							? "bg-warning/15 text-warning"
							: "bg-success/15 text-success",
					)}
				>
					<Icon name={active ? "Warning" : "Check"} className="size-5" />
				</span>
				<div className="min-w-0">
					<h2
						id="settings-capability-status-title"
						className="text-sm font-semibold text-foreground"
					>
						{t("account.bans.title")}
					</h2>
					<p className="mt-0.5 text-xs leading-5 text-muted-foreground">
						{active
							? t("account.bans.activeSummary", {
									count: restrictedScopeCount,
								})
							: t("account.bans.clearSummary")}
					</p>
				</div>
			</div>
			{active ? (
				<div className="mt-4">
					<CapabilityBanList bans={bans} />
				</div>
			) : null}
		</section>
	);
}
