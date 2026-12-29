import { useTranslation } from "react-i18next";
import { Icon, type IconName } from "@/components/ui/icon";
import { useResourceQuery } from "@/hooks/useResourceQuery";
import { cn } from "@/lib/utils";
import { authService } from "@/services/authService";
import { isRequestCanceled } from "@/services/http";
import type { AuthUserInfo } from "@/types/api";
import type { AccountSettingsTab } from "./useAccountSettingsPageController";

export function SecuritySummaryCard({
	onNavigate,
	user,
}: {
	onNavigate: (tab: AccountSettingsTab) => void;
	user: AuthUserInfo;
}) {
	const { t } = useTranslation();
	const { data: countsData } = useResourceQuery<{
		passkeys: number;
		sessions: number;
	}>({
		deps: [],
		load: async ({ signal }) => {
			const totalOf = async (request: Promise<{ total: number }>) => {
				try {
					return (await request).total;
				} catch (error) {
					if (isRequestCanceled(error)) throw error;
					return 0;
				}
			};
			const [passkeys, sessions] = await Promise.all([
				totalOf(authService.listPasskeysPage({ limit: 1 }, signal)),
				totalOf(authService.sessionsPage({ limit: 1 }, signal)),
			]);
			return { passkeys, sessions };
		},
	});
	const counts = countsData ?? { passkeys: 0, sessions: 0 };

	const hasPassword = user.has_password ?? true;
	const emailProven = user.email_standing === "proven";
	const completedCount =
		Number(hasPassword) +
		Number(emailProven) +
		Number(counts.passkeys > 0) +
		Number(counts.sessions > 0);
	const items: ReadonlyArray<{
		ok: boolean;
		icon: IconName;
		label: string;
		subtitle: string;
		tab: AccountSettingsTab;
	}> = [
		{
			ok: hasPassword,
			icon: "Lock",
			label: t("personalSettings.statusPassword"),
			subtitle: hasPassword
				? t("personalSettings.statusPasswordSet")
				: t("personalSettings.statusPasswordMissing"),
			tab: "security",
		},
		{
			ok: emailProven,
			icon: "EnvelopeSimple",
			label: t("personalSettings.email"),
			subtitle: t(`personalSettings.emailStanding.${user.email_standing}`),
			tab: "security",
		},
		{
			ok: counts.passkeys > 0,
			icon: "Key",
			label: t("personalSettings.sections.passkeys"),
			subtitle:
				counts.passkeys > 0
					? t("personalSettings.statusPasskeysAdded", {
							count: counts.passkeys,
						})
					: t("personalSettings.statusPasskeysMissing"),
			tab: "passkeys",
		},
		{
			ok: counts.sessions > 0,
			icon: "Monitor",
			label: t("personalSettings.statusSessions"),
			subtitle:
				counts.sessions > 0
					? t("personalSettings.statusSessionsCount", {
							count: counts.sessions,
						})
					: t("personalSettings.statusSessionsNone"),
			tab: "sessions",
		},
	];

	return (
		<section
			aria-labelledby="settings-security-status-title"
			className="rounded-2xl bg-card p-5"
		>
			<div className="flex flex-wrap items-center justify-between gap-2">
				<div className="flex items-baseline gap-3">
					<h2
						id="settings-security-status-title"
						className="text-sm font-semibold text-foreground"
					>
						{t("personalSettings.statusTitle")}
					</h2>
					<span className="text-xs text-muted-foreground">
						{t("personalSettings.statusCompleted", {
							completed: completedCount,
							total: items.length,
						})}
					</span>
				</div>
				<button
					type="button"
					onClick={() => onNavigate("sessions")}
					className="inline-flex items-center gap-1.5 rounded-sm text-xs font-medium text-muted-foreground transition-colors hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
				>
					{t("personalSettings.statusSessionsCount", {
						count: counts.sessions,
					})}
					<span className="text-foreground">
						{t("personalSettings.statusManage")}
					</span>
					<Icon name="ArrowRight" className="size-3.5" />
				</button>
			</div>
			<div className="mt-3 grid gap-2 sm:grid-cols-2 xl:grid-cols-4">
				{items.map((item) => (
					<button
						key={item.label}
						type="button"
						onClick={() => onNavigate(item.tab)}
						className="flex min-w-0 items-center gap-2.5 rounded-xl bg-secondary/55 px-3 py-2.5 text-left transition-colors hover:bg-secondary focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
					>
						<span
							className={cn(
								"grid size-7 shrink-0 place-items-center rounded-full",
								item.ok
									? "bg-success/15 text-success"
									: "bg-warning/15 text-warning",
							)}
						>
							<Icon
								name={item.ok ? "Check" : "CircleAlert"}
								className="size-4"
							/>
						</span>
						<span className="min-w-0 flex-1">
							<span className="flex items-center gap-1.5">
								<Icon
									name={item.icon}
									className="size-3.5 shrink-0 text-muted-foreground"
								/>
								<span className="truncate text-sm font-medium text-foreground">
									{item.label}
								</span>
							</span>
							<span className="mt-0.5 block truncate text-xs text-muted-foreground">
								{item.subtitle}
							</span>
						</span>
					</button>
				))}
			</div>
		</section>
	);
}
