import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { SettingsPageIntro } from "@/components/common/SettingsScaffold";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { LoginDevicesSection } from "@/components/settings/LoginDevicesSection";
import { SecurityPasskeysSection } from "@/components/settings/SecurityPasskeysSection";
import { Icon, type IconName } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { usePageTitle } from "@/hooks/usePageTitle";
import { cn } from "@/lib/utils";
import { EmailChangeSection } from "@/pages/account/account-settings-page/EmailChangeSection";
import { ExternalAuthLinksSection } from "@/pages/account/account-settings-page/ExternalAuthLinksSection";
import { PasswordChangeSection } from "@/pages/account/account-settings-page/PasswordChangeSection";
import { ProfileSection } from "@/pages/account/account-settings-page/ProfileSection";
import { SecuritySummaryCard } from "@/pages/account/account-settings-page/SecuritySummaryCard";
import {
	type AccountSettingsTab,
	useAccountSettingsPageController,
} from "@/pages/account/account-settings-page/useAccountSettingsPageController";

const SETTINGS_TABS: ReadonlyArray<{
	icon: IconName;
	labelKey: string;
	value: AccountSettingsTab;
}> = [
	{ icon: "User", labelKey: "personalSettings.tabs.profile", value: "profile" },
	{
		icon: "Shield",
		labelKey: "personalSettings.tabs.security",
		value: "security",
	},
	{
		icon: "Monitor",
		labelKey: "personalSettings.tabs.sessions",
		value: "sessions",
	},
	{
		icon: "Key",
		labelKey: "personalSettings.tabs.passkeys",
		value: "passkeys",
	},
	{
		icon: "LinkSimple",
		labelKey: "personalSettings.tabs.externalAuth",
		value: "external-auth",
	},
];

type TabIndicatorRect = {
	height: number;
	left: number;
	top: number;
	width: number;
};

function useTabIndicator(
	activeTab: AccountSettingsTab,
	translationKey: string,
) {
	const listRef = useRef<HTMLDivElement | null>(null);
	const [rect, setRect] = useState<TabIndicatorRect | null>(null);
	const [transitionEnabled, setTransitionEnabled] = useState(false);

	useEffect(() => {
		if (!rect) {
			setTransitionEnabled(false);
			return;
		}
		if (transitionEnabled) return;
		const frame = requestAnimationFrame(() => setTransitionEnabled(true));
		return () => cancelAnimationFrame(frame);
	}, [rect, transitionEnabled]);

	// biome-ignore lint/correctness/useExhaustiveDependencies: re-measure when the active tab, labels or layout change
	useLayoutEffect(() => {
		const list = listRef.current;
		if (!list) return;
		const measure = () => {
			const active = list.querySelector<HTMLElement>(
				'[role="tab"][aria-selected="true"]',
			);
			if (!active) {
				setRect(null);
				return;
			}
			const listRect = list.getBoundingClientRect();
			const activeRect = active.getBoundingClientRect();
			setRect({
				height: activeRect.height,
				left: activeRect.left - listRect.left,
				top: activeRect.top - listRect.top,
				width: activeRect.width,
			});
		};
		measure();
		window.addEventListener("resize", measure);
		const observer =
			typeof ResizeObserver === "undefined"
				? null
				: new ResizeObserver(measure);
		observer?.observe(list);
		return () => {
			window.removeEventListener("resize", measure);
			observer?.disconnect();
		};
	}, [activeTab, translationKey]);

	return { listRef, rect, transitionEnabled };
}

/**
 * Personal account & security settings, laid out like Drive: a completion
 * summary above a single pill tab bar, with each tab rendering one D9
 * borderless content card.
 */
export default function AccountSettingsPage() {
	const { t } = useTranslation();
	const { activeTab, setActiveTab, user } = useAccountSettingsPageController();
	const tabIndicator = useTabIndicator(activeTab, t("personalSettings.title"));

	usePageTitle(t("personalSettings.title"));

	if (!user) {
		return (
			<AppPageShell>
				<div className="space-y-4" role="status">
					<span className="sr-only">{t("common.loading")}</span>
					<div className="flex items-center gap-3">
						<Skeleton className="size-10 rounded-xl" />
						<Skeleton className="h-7 w-36" />
					</div>
					<Skeleton className="h-32 w-full rounded-2xl" />
					<Skeleton className="h-10 w-96 max-w-full rounded-xl" />
					<Skeleton className="h-64 w-full rounded-2xl" />
				</div>
			</AppPageShell>
		);
	}

	const userProfileKey = `${user.id}:${user.profile?.display_name ?? ""}`;

	return (
		<AppPageShell className="gap-4">
			<header className="flex items-center gap-3">
				<span className="grid size-10 shrink-0 place-items-center rounded-xl bg-warm-accent/40 text-foreground">
					<Icon name="Shield" className="size-5" />
				</span>
				<SettingsPageIntro
					title={t("personalSettings.title")}
					description={t("personalSettings.description")}
				/>
			</header>

			<SecuritySummaryCard
				user={user}
				onNavigate={(tab) => setActiveTab(tab)}
			/>

			<Tabs
				value={activeTab}
				onValueChange={(value) => {
					if (value && SETTINGS_TABS.some((tab) => tab.value === value)) {
						setActiveTab(value as AccountSettingsTab);
					}
				}}
				className="flex flex-col gap-4"
			>
				<div className="w-full overflow-x-auto py-0.5">
					<TabsList
						ref={tabIndicator.listRef}
						style={{ height: "auto" }}
						className="relative h-auto w-fit min-w-full flex-none flex-nowrap justify-start gap-1 rounded-xl bg-secondary/60 p-1 sm:min-w-0"
					>
						<span
							aria-hidden="true"
							data-slot="settings-tab-indicator"
							className={cn(
								"pointer-events-none absolute top-0 left-0 rounded-lg bg-background shadow-xs duration-200 ease-out motion-reduce:transition-none",
								tabIndicator.rect && tabIndicator.transitionEnabled
									? "transition-[transform,width,height]"
									: "transition-none",
								tabIndicator.rect ? "opacity-100" : "opacity-0",
							)}
							style={{
								height: tabIndicator.rect?.height ?? 0,
								transform: `translate3d(${tabIndicator.rect?.left ?? 0}px, ${tabIndicator.rect?.top ?? 0}px, 0px)`,
								width: tabIndicator.rect?.width ?? 0,
							}}
						/>
						{SETTINGS_TABS.map((tab) => (
							<TabsTrigger
								key={tab.value}
								value={tab.value}
								className="relative z-10 h-9 flex-none rounded-lg px-3 text-sm data-active:bg-transparent data-active:font-semibold data-active:text-foreground data-active:shadow-none dark:data-active:bg-transparent"
							>
								<Icon name={tab.icon} className="size-4" />
								<span className="truncate">{t(tab.labelKey)}</span>
							</TabsTrigger>
						))}
					</TabsList>
				</div>

				<div className="min-w-0 rounded-2xl bg-card p-5 sm:p-6">
					<TabsContent
						value="profile"
						className="animate-in fade-in duration-150 motion-reduce:animate-none"
					>
						<ProfileSection key={userProfileKey} user={user} />
					</TabsContent>
					<TabsContent
						value="security"
						className="grid gap-6 animate-in fade-in duration-150 motion-reduce:animate-none"
					>
						<PasswordChangeSection />
						<div className="h-px bg-border/70" />
						<EmailChangeSection user={user} />
					</TabsContent>
					<TabsContent
						value="sessions"
						className="animate-in fade-in duration-150 motion-reduce:animate-none"
					>
						<LoginDevicesSection />
					</TabsContent>
					<TabsContent
						value="passkeys"
						className="animate-in fade-in duration-150 motion-reduce:animate-none"
					>
						<SecurityPasskeysSection />
					</TabsContent>
					<TabsContent
						value="external-auth"
						className="animate-in fade-in duration-150 motion-reduce:animate-none"
					>
						<ExternalAuthLinksSection />
					</TabsContent>
				</div>
			</Tabs>
		</AppPageShell>
	);
}
