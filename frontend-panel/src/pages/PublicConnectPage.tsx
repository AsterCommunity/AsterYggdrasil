import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { AppFooter } from "@/components/layout/AppFooter";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon, type IconName } from "@/components/ui/icon";
import { CopyField } from "@/components/yggdrasil/CopyField";
import { PublicHeaderActions } from "@/components/yggdrasil/PublicHeaderActions";
import { usePageTitle } from "@/hooks/usePageTitle";
import { usePublicSession } from "@/hooks/usePublicSession";
import { cn } from "@/lib/utils";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { yggdrasilApiRoot } from "@/services/yggdrasilService";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

const featureKeys: ReadonlyArray<{
	id: string;
	icon: IconName;
	title: string;
	description: string;
}> = [
	{
		id: "secure",
		icon: "Shield",
		title: "home.featureSecureTitle",
		description: "home.featureSecureDescription",
	},
	{
		id: "profiles",
		icon: "User",
		title: "home.featureProfilesTitle",
		description: "home.featureProfilesDescription",
	},
	{
		id: "textures",
		icon: "FileImage",
		title: "home.featureTexturesTitle",
		description: "home.featureTexturesDescription",
	},
	{
		id: "stable",
		icon: "WifiHigh",
		title: "home.featureStableTitle",
		description: "home.featureStableDescription",
	},
];

const audienceKeys: ReadonlyArray<{
	id: string;
	icon: IconName;
	title: string;
	description: string;
}> = [
	{
		id: "server",
		icon: "Queue",
		title: "home.audienceServerTitle",
		description: "home.audienceServerDescription",
	},
	{
		id: "developer",
		icon: "BracketsCurly",
		title: "home.audienceDeveloperTitle",
		description: "home.audienceDeveloperDescription",
	},
	{
		id: "skin",
		icon: "TShirt",
		title: "home.audienceSkinTitle",
		description: "home.audienceSkinDescription",
	},
	{
		id: "community",
		icon: "User",
		title: "home.audienceCommunityTitle",
		description: "home.audienceCommunityDescription",
	},
];

export default function PublicConnectPage() {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);
	const yggdrasilConfig = useFrontendConfigStore((state) => state.yggdrasil);
	const textureLibraryEnabled = useFrontendConfigStore(
		(state) => state.textureLibrary.enabled,
	);
	const { isAuthenticated, logout, user } = usePublicSession();
	const serverName = branding.title || t("home.titleFallback");
	const heroCopy = branding.description || t("home.heroCopy");
	const apiRoot = yggdrasilApiRoot(yggdrasilConfig);
	usePageTitle(serverName);

	return (
		<PublicEntryShell
			branding={branding}
			title={serverName}
			variant="home"
			hideLanguageOnMobile
			hidePreferenceControls={isAuthenticated && Boolean(user)}
			headerActions={
				<PublicHeaderActions
					isAuthenticated={isAuthenticated}
					user={user}
					onLogout={() => void logout()}
				/>
			}
			footer={<AppFooter />}
		>
			<main className="mx-auto w-full max-w-[92rem] flex-1 px-4 pb-16 sm:px-8 lg:px-12">
				<section className="public-home-enter grid items-center gap-10 py-10 lg:grid-cols-[minmax(0,1.05fr)_minmax(0,0.85fr)] lg:py-20">
					<div className="min-w-0">
						<h1 className="max-w-3xl text-balance text-4xl font-semibold leading-[1.08] tracking-normal text-foreground sm:text-6xl">
							{t("home.heroTitlePrefix")}{" "}
							<span className="text-primary">{t("home.heroTitleAccent")}</span>
						</h1>
						<p className="mt-5 max-w-xl text-base leading-7 text-muted-foreground sm:text-lg">
							{heroCopy}
						</p>
						<div className="mt-8 flex flex-wrap gap-3">
							{isAuthenticated ? (
								<Link
									to={accountPaths.home}
									className={cn(
										buttonVariants({ size: "lg" }),
										"h-11 rounded-full px-5",
									)}
								>
									<Icon name="Gauge" className="size-5" />
									{t("home.consoleAction")}
								</Link>
							) : (
								<Link
									to={publicPaths.login}
									className={cn(
										buttonVariants({ size: "lg" }),
										"h-11 rounded-full px-5",
									)}
								>
									<Icon name="SignIn" className="size-5" />
									{t("home.primaryAction")}
								</Link>
							)}
							{textureLibraryEnabled ? (
								<Link
									to={publicPaths.textureLibrary}
									className={cn(
										buttonVariants({ variant: "outline", size: "lg" }),
										"h-11 rounded-full px-5",
									)}
								>
									<Icon name="Images" className="size-5" />
									{t("home.textureLibraryAction")}
								</Link>
							) : null}
						</div>
					</div>

					<aside className="min-w-0 rounded-2xl bg-card p-5 sm:p-6">
						<div className="flex items-start gap-3">
							<span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary-soft text-primary">
								<Icon name="Monitor" className="size-5" />
							</span>
							<div className="min-w-0">
								<h2 className="text-base font-semibold text-foreground">
									{t("home.quickConnectTitle")}
								</h2>
								<p className="mt-1 text-sm leading-6 text-muted-foreground">
									{t("home.quickConnectDescription")}
								</p>
							</div>
						</div>
						<div className="mt-5">
							<CopyField label={t("home.apiRoot")} value={apiRoot} compact />
						</div>
					</aside>
				</section>

				<section
					aria-labelledby="home-features-title"
					className="public-home-enter"
					style={{ animationDelay: "120ms" }}
				>
					<h2
						id="home-features-title"
						className="text-xl font-semibold tracking-normal text-foreground sm:text-2xl"
					>
						{t("home.featuresTitle")}
					</h2>
					<div className="mt-5 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
						{featureKeys.map((feature) => (
							<div
								key={feature.id}
								className="flex min-w-0 gap-3 rounded-2xl bg-card p-4 sm:p-5"
							>
								<span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary-soft text-primary">
									<Icon name={feature.icon} className="size-5" />
								</span>
								<div className="min-w-0">
									<h3 className="text-sm font-semibold text-foreground">
										{t(feature.title)}
									</h3>
									<p className="mt-1 text-xs leading-5 text-muted-foreground sm:text-sm sm:leading-6">
										{t(feature.description)}
									</p>
								</div>
							</div>
						))}
					</div>
				</section>

				<section
					aria-labelledby="home-audience-title"
					className="public-home-enter mt-14 sm:mt-16"
					style={{ animationDelay: "220ms" }}
				>
					<div className="max-w-2xl">
						<h2
							id="home-audience-title"
							className="text-xl font-semibold tracking-normal text-foreground sm:text-2xl"
						>
							{t("home.audienceHeadlinePrefix")}{" "}
							<span className="text-primary">
								{t("home.audienceHeadlineAccent")}
							</span>
						</h2>
						<p className="mt-2 text-sm leading-6 text-muted-foreground sm:text-base">
							{t("home.audienceDescription")}
						</p>
					</div>
					<div className="mt-5 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
						{audienceKeys.map((audience) => (
							<div
								key={audience.id}
								className="min-w-0 rounded-2xl bg-secondary/45 p-4 sm:p-5"
							>
								<span className="grid size-9 place-items-center rounded-lg bg-card text-primary">
									<Icon name={audience.icon} className="size-4" />
								</span>
								<h3 className="mt-3 text-sm font-semibold text-foreground">
									{t(audience.title)}
								</h3>
								<p className="mt-1 text-xs leading-5 text-muted-foreground sm:text-sm sm:leading-6">
									{t(audience.description)}
								</p>
							</div>
						))}
					</div>
				</section>
			</main>
		</PublicEntryShell>
	);
}
