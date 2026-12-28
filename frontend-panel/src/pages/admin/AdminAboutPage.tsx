import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { DateTimeText } from "@/components/common/DateTimeText";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AdminPageShell } from "@/components/layout/AdminPageShell";
import { BrandMark } from "@/components/layout/BrandMark";
import { Badge } from "@/components/ui/badge";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon, type IconName } from "@/components/ui/icon";
import { config } from "@/config/app";
import { usePageTitle } from "@/hooks/usePageTitle";
import { cn } from "@/lib/utils";
import { adminSystemService } from "@/services/adminService";
import { formatUnknownError } from "@/services/http";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { SystemInfoResponse } from "@/types/api";

const REPOSITORY_URL = "https://github.com/AsterCommunity/AsterYggdrasil";
const DOCS_URL = "https://yggdrasil.docs.astercosm.com/";
const MIT_LICENSE_URL = `${REPOSITORY_URL}/blob/master/LICENSE-MIT`;
const APACHE_LICENSE_URL = `${REPOSITORY_URL}/blob/master/LICENSE-APACHE`;

function formatVersion(version: string) {
	if (!version || version === "unknown") return "unknown";
	if (version === "dev") return "dev";
	return version.startsWith("v") ? version : `v${version}`;
}

function releaseChannel(version: string) {
	const normalized = version.toLowerCase();
	if (!version || normalized === "unknown") return "unknown";
	if (normalized === "dev" || normalized.includes("dev")) return "development";
	if (normalized.includes("alpha")) return "alpha";
	if (normalized.includes("beta")) return "beta";
	if (normalized.includes("rc")) return "rc";
	return "release";
}

// D9 色即状态：通道用语义色浅底，不描边。
function channelClassName(channel: string) {
	switch (channel) {
		case "release":
			return "border-transparent bg-success/15 text-success";
		case "development":
			return "border-transparent bg-primary-soft text-primary";
		case "alpha":
		case "beta":
		case "rc":
			return "border-transparent bg-warning/15 text-warning";
		default:
			return "border-transparent bg-secondary text-muted-foreground";
	}
}

/**
 * About page following the AsterDrive D9 pattern: the brand lockup sits
 * directly on the page background, build facts are quiet tiles, and project
 * resources are plain rows with external-link affordances.
 */
export default function AdminAboutPage() {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);

	usePageTitle(t("admin.aboutPage.title"));

	const [systemInfo, setSystemInfo] = useState<SystemInfoResponse | null>(null);
	const [loading, setLoading] = useState(true);
	const [error, setError] = useState<string | null>(null);

	const load = useCallback(async () => {
		setLoading(true);
		setError(null);
		try {
			const nextInfo = await adminSystemService.getInfo();
			setSystemInfo(nextInfo);
		} catch (nextError) {
			setSystemInfo(null);
			setError(formatUnknownError(nextError));
		} finally {
			setLoading(false);
		}
	}, []);

	useEffect(() => {
		void load();
	}, [load]);

	const backendVersion = systemInfo?.version ?? "unknown";
	const channel = releaseChannel(backendVersion);
	const displayVersion = systemInfo
		? formatVersion(backendVersion)
		: t("admin.aboutPage.notLoaded");

	const buildDetails: readonly {
		icon: IconName;
		label: string;
		value: React.ReactNode;
	}[] = [
		{
			icon: "BracketsCurly",
			label: t("admin.aboutPage.backendVersion"),
			value: displayVersion,
		},
		{
			icon: "Monitor",
			label: t("admin.aboutPage.frontendVersion"),
			value: formatVersion(config.appVersion),
		},
		{
			icon: "Shuffle",
			label: t("admin.aboutPage.channelLabel"),
			value: t(`admin.aboutPage.channel.${channel}`),
		},
		{
			icon: "Clock",
			label: t("admin.aboutPage.buildTime"),
			value: systemInfo ? (
				<DateTimeText
					value={systemInfo.build_time}
					fallback={t("admin.aboutPage.buildTimeUnknown")}
				/>
			) : loading ? (
				t("admin.aboutPage.notLoaded")
			) : (
				t("admin.aboutPage.buildTimeUnknown")
			),
		},
		{
			icon: "Scroll",
			label: t("admin.aboutPage.license"),
			value: "MIT OR Apache-2.0",
		},
	];

	const resourceLinks: readonly {
		description: string;
		href: string;
		icon: IconName;
		label: string;
	}[] = [
		{
			description: t("admin.aboutPage.docsDesc"),
			href: DOCS_URL,
			icon: "BookOpenText",
			label: t("admin.aboutPage.docs"),
		},
		{
			description: t("admin.aboutPage.repositoryDesc"),
			href: REPOSITORY_URL,
			icon: "Github",
			label: t("admin.aboutPage.repository"),
		},
		{
			description: t("admin.aboutPage.licenseMitLinkDesc"),
			href: MIT_LICENSE_URL,
			icon: "Scale",
			label: t("admin.aboutPage.licenseMitLink"),
		},
		{
			description: t("admin.aboutPage.licenseApacheLinkDesc"),
			href: APACHE_LICENSE_URL,
			icon: "Scale",
			label: t("admin.aboutPage.licenseApacheLink"),
		},
	];

	return (
		<AdminPageShell>
			<AdminPageHeader
				className="px-0 md:px-0"
				title={t("admin.aboutPage.title")}
				description={t("admin.aboutPage.description")}
			/>

			{error ? (
				<div
					role="alert"
					className="flex items-start gap-3 rounded-xl bg-destructive/10 px-4 py-3 text-destructive"
				>
					<Icon name="Warning" className="mt-0.5 size-5 shrink-0" />
					<div className="min-w-0">
						<div className="text-sm font-semibold">
							{t("admin.aboutPage.loadErrorTitle")}
						</div>
						<p className="mt-1 text-sm [overflow-wrap:anywhere]">{error}</p>
					</div>
				</div>
			) : null}

			<section className="space-y-6">
				<div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
					<div className="flex min-w-0 items-center gap-3">
						<BrandMark
							branding={branding}
							className="size-12 shrink-0"
							wordmarkClassName="h-auto w-full max-w-[300px] md:max-w-[340px]"
						/>
						{!branding.wordmarkDarkUrl ? (
							<span className="truncate text-2xl font-semibold tracking-normal text-foreground md:text-3xl">
								{branding.title || t("brand.name")}
							</span>
						) : null}
					</div>
					<div className="flex shrink-0 flex-wrap items-center gap-2">
						<Badge
							variant="outline"
							className="border-transparent bg-secondary px-2.5 text-muted-foreground"
						>
							{t("admin.aboutPage.productBadge")}
						</Badge>
						<Badge
							variant="outline"
							className="border-transparent bg-secondary px-2.5 font-mono text-foreground"
						>
							{displayVersion}
						</Badge>
						<Badge
							variant="outline"
							className={cn("px-2.5", channelClassName(channel))}
						>
							{t(`admin.aboutPage.channel.${channel}`)}
						</Badge>
					</div>
				</div>

				<div className="max-w-3xl space-y-2">
					<p className="text-lg font-medium tracking-normal text-foreground md:text-xl">
						{t("admin.aboutPage.tagline")}
					</p>
					<p className="text-sm leading-6 text-muted-foreground">
						{t("admin.aboutPage.summary")}
					</p>
				</div>

				<div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
					{buildDetails.map((detail) => (
						<div key={detail.label} className="rounded-xl bg-secondary/60 p-3">
							<div className="flex items-center gap-2 text-xs font-medium text-muted-foreground">
								<Icon name={detail.icon} className="size-4" />
								{detail.label}
							</div>
							<div className="mt-2 min-w-0 truncate text-sm font-semibold text-foreground">
								{detail.value}
							</div>
						</div>
					))}
				</div>
			</section>

			<section className="border-t border-border/60 pt-6 md:pt-8">
				<div className="mb-4 space-y-1">
					<h2 className="text-sm font-semibold text-foreground">
						{t("admin.aboutPage.resourcesTitle")}
					</h2>
					<p className="text-sm leading-5 text-muted-foreground">
						{t("admin.aboutPage.resourcesDescription")}
					</p>
				</div>

				<div className="grid gap-2 sm:grid-cols-2">
					{resourceLinks.map((link) => (
						<a
							key={link.href}
							href={link.href}
							target="_blank"
							rel="noreferrer"
							className={cn(
								buttonVariants({ variant: "ghost" }),
								"h-auto w-full justify-between rounded-xl px-3 py-3 text-left hover:bg-secondary/70",
							)}
						>
							<span className="flex min-w-0 items-center gap-3">
								<span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-secondary text-muted-foreground">
									<Icon name={link.icon} className="size-4" />
								</span>
								<span className="min-w-0">
									<span className="block truncate text-sm font-medium text-foreground">
										{link.label}
									</span>
									<span className="block truncate text-xs font-normal text-muted-foreground">
										{link.description}
									</span>
								</span>
							</span>
							<Icon
								name="ArrowSquareOut"
								className="size-3.5 shrink-0 text-muted-foreground"
							/>
						</a>
					))}
				</div>
			</section>
		</AdminPageShell>
	);
}
