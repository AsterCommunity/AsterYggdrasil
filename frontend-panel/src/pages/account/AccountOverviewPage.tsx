import { useTranslation } from "react-i18next";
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
		<div className="mx-auto w-full max-w-[85rem] px-4 py-6 sm:px-6 lg:px-8 xl:py-8">
			<div className="grid gap-6">
				<CapabilityRestrictionAlert bans={data.activeBans} />
				<OverviewHero displayName={accountName} />
				<div className="grid items-stretch gap-6 xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
					<IdentityCard data={data} />
					<QuickActionsCard />
				</div>
				<div className="grid items-stretch gap-6 xl:grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)]">
					<RecentLooksCard
						loading={data.recentLoading}
						textures={data.recentTextures}
					/>
					<HelpPromptCard />
				</div>
			</div>
		</div>
	);
}
