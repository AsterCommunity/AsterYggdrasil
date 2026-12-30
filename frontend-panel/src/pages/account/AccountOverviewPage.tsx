import { useTranslation } from "react-i18next";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { usePageTitle } from "@/hooks/usePageTitle";
import { useAuthStore } from "@/stores/authStore";
import { CapabilityRestrictionAlert } from "./account-overview-page/CapabilityRestrictionAlert";
import { HelpPromptCard } from "./account-overview-page/HelpPromptCard";
import { IdentityCard } from "./account-overview-page/IdentityCard";
import { OverviewHero } from "./account-overview-page/OverviewHero";
import { QuickActionsCard } from "./account-overview-page/QuickActionsCard";
import { RecentLooksCard } from "./account-overview-page/RecentLooksCard";
import { useAccountOverviewData } from "./account-overview-page/useAccountOverviewData";

/**
 * Personal Space home: greeting, the primary Minecraft identity, quick
 * starts, recent wardrobe looks and the help entry.
 */
export default function AccountOverviewPage() {
	const { t } = useTranslation();
	const user = useAuthStore((state) => state.user);
	const data = useAccountOverviewData();
	const accountName =
		user?.profile?.display_name?.trim() || user?.username?.trim() || "Player";

	usePageTitle(t("account.title", { username: accountName }));

	return (
		<AppPageShell>
			<CapabilityRestrictionAlert bans={data.activeBans} />
			<OverviewHero displayName={accountName} />
			<div className="flex flex-col gap-6">
				<div className="contents xl:grid xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)] xl:gap-6">
					<div className="order-1 grid min-w-0 xl:order-none">
						<IdentityCard data={data} />
					</div>
					<div className="order-3 grid min-w-0 xl:order-none">
						<QuickActionsCard />
					</div>
				</div>
				<div className="contents xl:grid xl:grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)] xl:gap-6">
					<div className="order-2 grid min-w-0 xl:order-none">
						<RecentLooksCard
							loading={data.recentLoading}
							textures={data.recentTextures}
						/>
					</div>
					<div className="order-4 grid min-w-0 xl:order-none">
						<HelpPromptCard />
					</div>
				</div>
			</div>
		</AppPageShell>
	);
}
