import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { ActivityTrendChart } from "@/components/admin/admin-overview-page/OverviewTrendChartContent";
import { DateTimeText } from "@/components/common/DateTimeText";
import { RefreshButton } from "@/components/common/RefreshButton";
import { StatusIndicator } from "@/components/common/StatusIndicator";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AdminSurface } from "@/components/layout/AdminSurface";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Badge } from "@/components/ui/badge";
import { Icon, type IconName } from "@/components/ui/icon";
import { usePageTitle } from "@/hooks/usePageTitle";
import { useResourceQuery } from "@/hooks/useResourceQuery";
import {
	formatAuditDetail,
	formatAuditSummary,
	formatAuditTarget,
} from "@/lib/audit";
import { formatDurationSeconds } from "@/lib/dateTime";
import { cn } from "@/lib/utils";
import { adminPaths } from "@/router/routePaths";
import { adminOverviewService } from "@/services/adminService";
import type {
	AdminOverview,
	AdminOverviewServiceStatus,
	AdminOverviewSummary,
	AdminOverviewSystemHealthSummary,
	AuditLogEntry,
} from "@/types/api";

export default function AdminOverviewPage() {
	const { t } = useTranslation();
	const {
		data: overview,
		error,
		loading,
		reload,
	} = useResourceQuery<AdminOverview>({
		deps: [],
		load: ({ signal }) => adminOverviewService.get(signal),
	});

	usePageTitle(t("admin.overview.title"));

	return (
		<AppPageShell className="gap-5">
			<AdminPageHeader
				title={t("admin.overview.title")}
				description={t("admin.overview.description")}
				actions={
					<RefreshButton loading={loading} onClick={() => void reload()} />
				}
			/>
			<SystemHealthBanner
				error={error}
				health={overview?.system_health}
				loading={loading}
				onRetry={() => void reload()}
			/>
			<SummaryGrid summary={overview?.summary} loading={loading} />
			<div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_22rem]">
				<div className="min-w-0 space-y-4">
					<ActivityTrendChart
						loading={loading}
						trend={overview?.activity_trend ?? []}
					/>
					<RecentActivityPanel
						items={overview?.recent_activity ?? []}
						loading={loading}
					/>
				</div>
				<aside className="space-y-4 xl:sticky xl:top-6 xl:self-start">
					<ServiceStatusPanel
						services={overview?.services ?? []}
						loading={loading}
						summary={overview?.summary}
					/>
					<SystemInfoPanel overview={overview} loading={loading} />
				</aside>
			</div>
		</AppPageShell>
	);
}

function SystemHealthBanner({
	error,
	health,
	loading,
	onRetry,
}: {
	error?: string | null;
	health?: AdminOverviewSystemHealthSummary;
	loading: boolean;
	onRetry: () => void;
}) {
	const { t } = useTranslation();

	if (loading && !health && !error) {
		return (
			<AdminSurface className="flex items-center gap-3 p-4 text-sm text-muted-foreground">
				<Icon name="Spinner" className="size-4 animate-spin" />
				<span>{t("admin.overview.loadingStatus")}</span>
			</AdminSurface>
		);
	}

	const currentHealth = error
		? ({
				checked_at: null,
				components: [
					{
						message: error,
						name: "admin_overview",
						status: "unhealthy",
					},
				],
				status: "unhealthy",
				summary: t("admin.overview.loadErrorTitle"),
			} satisfies AdminOverviewSystemHealthSummary)
		: (health ??
			({
				checked_at: null,
				components: [],
				status: "unknown",
				summary: null,
			} satisfies AdminOverviewSystemHealthSummary));
	const presentation = systemHealthPresentation(currentHealth.status);
	const isIssue =
		currentHealth.status === "degraded" || currentHealth.status === "unhealthy";
	const issueComponents = currentHealth.components.filter(
		(component) => component.status !== "healthy",
	);
	const message = isIssue
		? issueComponents.length > 0
			? t("admin.overview.systemHealth.issueSummary", {
					components: issueComponents
						.map((component) => formatHealthComponentName(t, component.name))
						.join(t("admin.overview.systemHealth.issueSeparator")),
				})
			: currentHealth.summary || t("admin.overview.systemHealth.noSummary")
		: currentHealth.status === "healthy"
			? t("admin.overview.systemHealth.healthyDesc")
			: t("admin.overview.systemHealth.unknownDesc");

	return (
		<AdminSurface className={cn("p-4", presentation.className)}>
			<div className="flex flex-col gap-3 md:flex-row md:items-start md:justify-between">
				<div className="flex min-w-0 items-start gap-3">
					<span
						className={cn(
							"mt-0.5 grid size-9 shrink-0 place-items-center rounded-lg",
							presentation.iconClassName,
						)}
					>
						<Icon name={presentation.icon} className="size-5" />
					</span>
					<div className="min-w-0">
						<div className="flex flex-wrap items-center gap-2">
							<h2 className="text-sm font-semibold">
								{t(presentation.titleKey)}
							</h2>
							<Badge
								variant="outline"
								className="bg-background/60 text-current"
							>
								{currentHealth.checked_at ? (
									<>
										{t("admin.overview.systemHealth.checkedAt")}{" "}
										<DateTimeText value={currentHealth.checked_at} />
									</>
								) : (
									t("admin.overview.systemHealth.notChecked")
								)}
							</Badge>
						</div>
						<p className="mt-1 break-words text-sm text-current/80">
							{message}
						</p>
						{isIssue && issueComponents.length > 0 ? (
							<div className="mt-3 flex flex-wrap gap-2">
								{issueComponents.map((component) => (
									<Badge
										key={component.name}
										variant="outline"
										className="max-w-full bg-background/60 text-current"
										title={component.message || undefined}
									>
										<span className="truncate">
											{t("admin.overview.systemHealth.issueComponent", {
												component: formatHealthComponentName(t, component.name),
												status: formatHealthStatus(t, component.status),
											})}
										</span>
									</Badge>
								))}
							</div>
						) : null}
					</div>
				</div>
				{error ? (
					<RefreshButton
						className="shrink-0 bg-background/60 hover:bg-background/80"
						onClick={onRetry}
					>
						{t("admin.overview.retry")}
					</RefreshButton>
				) : null}
			</div>
		</AdminSurface>
	);
}

function systemHealthPresentation(
	status: AdminOverviewSystemHealthSummary["status"],
) {
	switch (status) {
		case "healthy":
			return {
				className: "bg-success/10 text-success",
				icon: "Check" as const,
				iconClassName: "bg-success/15 text-success",
				titleKey: "admin.overview.systemHealth.healthy",
			};
		case "degraded":
			return {
				className: "bg-warning/10 text-warning",
				icon: "Warning" as const,
				iconClassName: "bg-warning/15 text-warning",
				titleKey: "admin.overview.systemHealth.degraded",
			};
		case "unhealthy":
			return {
				className: "bg-destructive/10 text-destructive",
				icon: "CircleAlert" as const,
				iconClassName: "bg-destructive/15 text-destructive",
				titleKey: "admin.overview.systemHealth.unhealthy",
			};
		case "unknown":
			return {
				className: "bg-secondary text-foreground",
				icon: "Info" as const,
				iconClassName: "bg-card text-muted-foreground",
				titleKey: "admin.overview.systemHealth.unknown",
			};
	}
}

function formatHealthComponentName(
	t: ReturnType<typeof useTranslation>["t"],
	name: string,
) {
	return t(`admin.tasks.runtimeHealth.component.${name}`, {
		defaultValue: humanizeCode(name),
	});
}

function formatHealthStatus(
	t: ReturnType<typeof useTranslation>["t"],
	status: AdminOverviewSystemHealthSummary["status"],
) {
	return t(`admin.tasks.runtimeHealth.status.${status}`, {
		defaultValue: humanizeCode(status),
	});
}

function SummaryGrid({
	loading,
	summary,
}: {
	loading: boolean;
	summary?: AdminOverviewSummary;
}) {
	const { t } = useTranslation();
	const stats = useMemo(
		() => [
			{
				key: "users",
				label: t("admin.overview.stats.users"),
				value: summary?.total_users,
				icon: "User",
			},
			{
				key: "profiles",
				label: t("admin.overview.stats.profiles"),
				value: summary?.minecraft_profile_count,
				icon: "Grid",
			},
			{
				key: "textures",
				label: t("admin.overview.stats.textures"),
				value: summary?.texture_count,
				icon: "FileImage",
			},
			{
				key: "tokens",
				label: t("admin.overview.stats.tokens"),
				value: summary?.active_yggdrasil_token_count,
				icon: "Key",
			},
		],
		[summary, t],
	);

	return (
		<div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
			{stats.map((stat) => (
				<AdminSurface key={stat.key} className="p-4">
					<div className="flex items-center gap-3">
						<div className="grid size-10 shrink-0 place-items-center rounded-lg bg-primary-soft text-primary">
							<Icon name={stat.icon as IconName} className="size-5" />
						</div>
						<div className="min-w-0">
							<div className="truncate text-xs font-medium text-muted-foreground">
								{stat.label}
							</div>
							<div className="mt-1 text-2xl font-semibold tabular-nums">
								{loading && stat.value == null
									? "..."
									: formatCount(stat.value)}
							</div>
						</div>
					</div>
				</AdminSurface>
			))}
		</div>
	);
}

function RecentActivityPanel({
	items,
	loading,
}: {
	items: AuditLogEntry[];
	loading: boolean;
}) {
	const { t } = useTranslation();

	return (
		<AdminSurface className="min-w-0 overflow-hidden p-5">
			<div className="flex items-start justify-between gap-3">
				<div className="min-w-0">
					<h2 className="truncate text-base font-semibold">
						{t("admin.overview.activityTitle")}
					</h2>
					<p className="mt-1 line-clamp-2 text-sm text-muted-foreground">
						{t("admin.overview.activityDescription")}
					</p>
				</div>
				<Link
					to={adminPaths.audit}
					className="mt-0.5 shrink-0 text-sm font-medium text-primary hover:underline"
				>
					{t("admin.overview.viewAll")}
				</Link>
			</div>
			{items.length > 0 ? (
				<div className="mt-4 min-w-0 divide-y divide-border/60">
					{items.map((item) => {
						const detail = formatAuditDetail(t, item);
						return (
							<div
								key={item.id}
								className="min-w-0 overflow-hidden py-3 first:pt-0 last:pb-0"
							>
								<div className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-3">
									<StatusIndicator className="mt-1.5" />
									<div className="min-w-0 flex-1">
										<div className="min-w-0 truncate text-sm font-semibold">
											{formatAuditSummary(t, item)}
										</div>
										<div className="mt-1 min-w-0 truncate text-xs text-muted-foreground">
											{formatAuditTarget(t, item)}
										</div>
										{detail ? (
											<div className="mt-1 min-w-0 truncate text-xs text-muted-foreground">
												{detail}
											</div>
										) : null}
										<DateTimeText
											value={item.created_at}
											className="mt-1 block min-w-0 truncate text-xs text-muted-foreground"
										/>
									</div>
								</div>
							</div>
						);
					})}
				</div>
			) : (
				<div className="mt-4 rounded-xl bg-secondary/40 p-4 text-sm text-muted-foreground">
					{loading
						? t("admin.overview.loadingActivity")
						: t("admin.overview.emptyActivity")}
				</div>
			)}
		</AdminSurface>
	);
}

function ServiceStatusPanel({
	loading,
	services,
	summary,
}: {
	loading: boolean;
	services: AdminOverviewServiceStatus[];
	summary?: AdminOverviewSummary;
}) {
	const { t } = useTranslation();

	return (
		<AdminSurface className="p-5">
			<h2 className="text-base font-semibold">
				{t("admin.overview.serviceTitle")}
			</h2>
			<p className="mt-1 text-sm text-muted-foreground">
				{t("admin.overview.serviceDescription")}
			</p>
			<div className="mt-4 divide-y divide-border/60">
				{services.length > 0 ? (
					services.map((service) => (
						<div
							key={service.key}
							className="grid grid-cols-[auto_minmax(0,1fr)] gap-3 py-3 first:pt-0 last:pb-0"
						>
							<StatusIndicator
								className="mt-1"
								glow
								size="md"
								tone={service.status === "warning" ? "warning" : "success"}
							/>
							<div className="min-w-0">
								<div className="flex items-start justify-between gap-3">
									<div className="truncate text-sm font-semibold">
										{t(`admin.overview.service.${service.key}`)}
									</div>
									<div className="shrink-0 text-xs text-muted-foreground">
										{t(`admin.overview.serviceStatus.${service.status}`)}
									</div>
								</div>
								{serviceMetricText(t, service, summary) ? (
									<div className="mt-1 truncate text-xs text-muted-foreground">
										{serviceMetricText(t, service, summary)}
									</div>
								) : null}
							</div>
						</div>
					))
				) : (
					<div className="py-3 text-sm text-muted-foreground">
						{loading
							? t("admin.overview.loadingServices")
							: t("admin.overview.emptyServices")}
					</div>
				)}
			</div>
		</AdminSurface>
	);
}

type OverviewTranslate = ReturnType<typeof useTranslation>["t"];

/**
 * The overview API ships English metric phrases; localize the fixed service
 * keys from the structured summary counters and fall back to the payload text
 * for any key the panel does not know.
 */
function serviceMetricText(
	t: OverviewTranslate,
	service: AdminOverviewServiceStatus,
	summary: AdminOverviewSummary | undefined,
): string {
	let parts: string[];
	if (!summary) {
		parts = [service.metric ?? "", service.detail ?? ""];
	} else {
		switch (service.key) {
			case "database":
				parts = [
					t("admin.overview.serviceMetric.users", {
						count: summary.total_users,
					}),
				];
				break;
			case "yggdrasil":
				parts = [
					t("admin.overview.serviceMetric.activeTokens", {
						count: summary.active_yggdrasil_token_count,
					}),
				];
				break;
			case "session":
				parts = [
					t("admin.overview.serviceMetric.activeSessions", {
						count: summary.active_session_count,
					}),
				];
				break;
			case "object_storage":
				parts = [
					storageBackendLabel(t, service.metric ?? null),
					t("admin.overview.serviceMetric.textureRecords", {
						count: summary.texture_count,
					}),
				];
				break;
			case "background_tasks":
				parts = [
					t("admin.overview.serviceMetric.tasks", {
						processing: summary.processing_task_count,
						queued: summary.pending_task_count,
					}),
				];
				break;
			default:
				parts = [service.metric ?? "", service.detail ?? ""];
		}
	}
	return parts.filter(Boolean).join(" · ");
}

function storageBackendLabel(
	t: OverviewTranslate,
	backend: string | null,
): string {
	if (backend === "local") {
		return t("admin.overview.serviceMetric.storageLocal");
	}
	if (backend === "s3") {
		return t("admin.overview.serviceMetric.storageS3");
	}
	return backend ?? "";
}

/**
 * Keeps a server-reported uptime ticking client-side. The server value is the
 * anchor; elapsed wall-clock time is added on every tick so a throttled or
 * resumed tab still catches up instead of drifting by the missed seconds.
 */
function useLiveUptimeSeconds(uptimeSeconds: number | null | undefined) {
	const [liveSeconds, setLiveSeconds] = useState<number | null>(null);

	useEffect(() => {
		if (
			uptimeSeconds == null ||
			!Number.isFinite(uptimeSeconds) ||
			uptimeSeconds < 0
		) {
			setLiveSeconds(null);
			return;
		}
		const baseSeconds = Math.floor(uptimeSeconds);
		const baseAt = Date.now();
		setLiveSeconds(baseSeconds);
		const timer = window.setInterval(() => {
			setLiveSeconds(baseSeconds + Math.floor((Date.now() - baseAt) / 1000));
		}, 1000);
		return () => window.clearInterval(timer);
	}, [uptimeSeconds]);

	return liveSeconds;
}

function SystemInfoPanel({
	loading,
	overview,
}: {
	loading: boolean;
	overview: AdminOverview | null;
}) {
	const { i18n, t } = useTranslation();
	const uptimeSeconds = useLiveUptimeSeconds(
		overview?.system_info.uptime_seconds,
	);
	const rows = [
		{
			label: t("admin.overview.system.version"),
			value: formatVersion(overview?.system_info.version),
		},
		{
			label: t("admin.overview.system.uptime"),
			value: formatDurationSeconds(
				t,
				uptimeSeconds,
				loading ? "..." : t("admin.overview.system.unknown"),
				i18n.language,
				4,
			),
		},
		{
			label: t("admin.overview.system.tasks"),
			value: overview
				? `${overview.summary.processing_task_count} / ${overview.summary.pending_task_count}`
				: loading
					? "..."
					: "0 / 0",
		},
	];

	return (
		<AdminSurface className="p-5">
			<h2 className="text-base font-semibold">
				{t("admin.overview.systemTitle")}
			</h2>
			<div className="mt-4 space-y-3">
				{rows.map((row) => (
					<div
						key={row.label}
						className="flex items-center justify-between gap-4 text-sm"
					>
						<div className="text-muted-foreground">{row.label}</div>
						<div className="min-w-0 break-words text-right font-medium tabular-nums">
							{row.value}
						</div>
					</div>
				))}
			</div>
		</AdminSurface>
	);
}

function formatCount(value: number | null | undefined) {
	if (value == null) return "0";
	return new Intl.NumberFormat().format(value);
}

function formatVersion(version: string | null | undefined) {
	if (!version || version === "unknown") return "unknown";
	return version.startsWith("v") ? version : `v${version}`;
}

function humanizeCode(value: string) {
	const text = value.replaceAll("-", "_").split("_").filter(Boolean).join(" ");
	return text ? text.charAt(0).toUpperCase() + text.slice(1) : value;
}
