import { useTranslation } from "react-i18next";
import { DateTimeText } from "@/components/common/DateTimeText";
import { Badge } from "@/components/ui/badge";
import { Icon } from "@/components/ui/icon";
import {
	permissionLabel,
	permissionLabels,
	useRegistryPermissions,
} from "@/lib/permissionRegistry";
import type { AccountUserBanInfo } from "@/types/api";

/**
 * Active capability restrictions only: a quiet alert strip that stays out of
 * the way when the account has no effective bans.
 */
export function CapabilityRestrictionAlert({
	bans,
}: {
	bans: AccountUserBanInfo[];
}) {
	const { t } = useTranslation();
	const registry = useRegistryPermissions("capability");
	const labels = permissionLabels(
		registry.status === "ready" ? registry.permissions : [],
	);

	if (bans.length === 0) return null;

	return (
		<section
			role="status"
			aria-labelledby="overview-capability-alert-title"
			className="rounded-2xl bg-warning/10 px-5 py-4"
		>
			<div className="grid grid-cols-[auto_minmax(0,1fr)] gap-3">
				<div className="grid size-10 place-items-center rounded-xl bg-warning/15 text-warning">
					<Icon name="Warning" className="size-5" />
				</div>
				<div className="min-w-0">
					<h2
						id="overview-capability-alert-title"
						className="text-sm font-semibold text-foreground"
					>
						{t("account.overview.capabilityRestrictedTitle")}
					</h2>
					<p className="mt-0.5 text-xs leading-5 text-muted-foreground">
						{t("account.overview.capabilityRestrictedSummary", {
							count: bans.length,
						})}
					</p>
					<div className="mt-3 grid gap-2">
						{bans.map((ban) => {
							const reason = ban.public_reason || ban.reason;
							return (
								<div key={ban.id} className="rounded-xl bg-card/80 px-3 py-2.5">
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
														{descriptor
															? permissionLabel(descriptor, t)
															: scope}
													</span>
												</Badge>
											);
										})}
									</div>
									<div className="mt-1.5 text-xs leading-5 text-muted-foreground">
										{reason}
									</div>
									<DateTimeText
										value={ban.starts_at}
										className="mt-1 block text-[11px] text-muted-foreground"
									/>
								</div>
							);
						})}
					</div>
				</div>
			</div>
		</section>
	);
}
