import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { PublicFooter } from "@/components/layout/PublicFooter";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon } from "@/components/ui/icon";
import { MinecraftCapeFace } from "@/components/yggdrasil/MinecraftCapeFace";
import { PublicHeaderActions } from "@/components/yggdrasil/PublicHeaderActions";
import { usePageTitle } from "@/hooks/usePageTitle";
import { usePublicSession } from "@/hooks/usePublicSession";
import { useResourceQuery } from "@/hooks/useResourceQuery";
import { cn } from "@/lib/utils";
import {
	accountPaths,
	publicPaths,
	publicTexturePath,
} from "@/router/routePaths";
import { yggdrasilService } from "@/services/yggdrasilService";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import type { PublicTextureLibraryTextureMetadata } from "@/types/api";

const PLAYER_DOCS_URL = "https://yggdrasil.docs.astercosm.com/players/";

type ValueCard = {
	id: string;
	image: string;
	title: string;
	description: string;
};

const VALUE_CARDS: ReadonlyArray<ValueCard> = [
	{
		id: "identity",
		image: "home-value-identity.webp",
		title: "home.valueIdentityTitle",
		description: "home.valueIdentityDescription",
	},
	{
		id: "appearance",
		image: "home-value-appearance.webp",
		title: "home.valueAppearanceTitle",
		description: "home.valueAppearanceDescription",
	},
	{
		id: "community",
		image: "home-value-community.webp",
		title: "home.valueCommunityTitle",
		description: "home.valueCommunityDescription",
	},
];

function imageUrlFor(texture: PublicTextureLibraryTextureMetadata) {
	if (texture.texture_type === "skin") {
		return texture.preview_url ?? texture.url;
	}
	return texture.url;
}

export default function PublicConnectPage() {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);
	const textureLibraryEnabled = useFrontendConfigStore(
		(state) => state.textureLibrary.enabled,
	);
	const { isAuthenticated, logout, user } = usePublicSession();
	const serverName = branding.title || t("home.titleFallback");
	const heroCopy = branding.description || t("home.heroCopy");

	usePageTitle(serverName);

	const { data: texturesData, loading: showcaseLoading } = useResourceQuery<
		PublicTextureLibraryTextureMetadata[]
	>({
		clearOnError: true,
		deps: [textureLibraryEnabled],
		enabled: textureLibraryEnabled,
		load: async ({ signal }) =>
			(
				await yggdrasilService.listPublicTextureLibraryTextures(
					{ limit: 6 },
					signal,
				)
			).items,
	});
	const communityTextures = (texturesData ?? []).slice(0, 6);

	return (
		<PublicEntryShell
			branding={branding}
			title={serverName}
			variant="home"
			hideLanguageOnMobile
			hidePreferenceControls={isAuthenticated && Boolean(user)}
			headerNav={
				<>
					<a href="#about" className="transition-colors hover:text-foreground">
						{t("home.navFeatures")}
					</a>
					<a
						href="#community"
						className="transition-colors hover:text-foreground"
					>
						{t("home.navCommunity")}
					</a>
					{textureLibraryEnabled ? (
						<Link
							to={publicPaths.textureLibrary}
							className="transition-colors hover:text-foreground"
						>
							{t("nav.textureLibrary")}
						</Link>
					) : null}
					<a
						href={PLAYER_DOCS_URL}
						target="_blank"
						rel="noreferrer"
						className="transition-colors hover:text-foreground"
					>
						{t("home.navDocs")}
					</a>
				</>
			}
			headerActions={
				<PublicHeaderActions
					isAuthenticated={isAuthenticated}
					user={user}
					onLogout={() => void logout()}
				/>
			}
			footer={<PublicFooter />}
		>
			<main className="min-w-0 flex-1">
				<HomeHero heroCopy={heroCopy} isAuthenticated={isAuthenticated} />

				<section
					id="about"
					aria-labelledby="home-value-title"
					className="mx-auto w-full max-w-[92rem] px-4 py-16 sm:px-8 lg:px-12"
				>
					<div className="grid items-center gap-10 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,1.6fr)]">
						<div className="min-w-0">
							<h2
								id="home-value-title"
								className="max-w-sm text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
							>
								{t("home.valueTitle")}
							</h2>
							<p className="mt-4 max-w-md text-sm leading-6 text-muted-foreground sm:text-base sm:leading-7">
								{t("home.valueDescription")}
							</p>
						</div>
						<div className="grid gap-3 sm:grid-cols-3">
							{VALUE_CARDS.map((card) => (
								<article
									key={card.id}
									className="relative flex min-h-70 min-w-0 flex-col overflow-hidden rounded-2xl bg-background"
								>
									<img
										src={`${import.meta.env.BASE_URL}static/images/${card.image}`}
										alt=""
										aria-hidden="true"
										draggable={false}
										onContextMenu={(event) => event.preventDefault()}
										className="absolute inset-0 size-full object-cover object-center select-none dark:brightness-[.72] dark:saturate-[.9]"
										style={{
											WebkitMaskImage:
												"linear-gradient(to top, transparent 0%, transparent 8%, rgba(0, 0, 0, 0.3) 32%, black 58%)",
											maskImage:
												"linear-gradient(to top, transparent 0%, transparent 8%, rgba(0, 0, 0, 0.3) 32%, black 58%)",
										}}
									/>
									<div className="relative mt-auto min-w-0 p-6">
										<h3 className="text-base font-semibold text-foreground">
											{t(card.title)}
										</h3>
										<p className="mt-1.5 text-sm leading-6 text-foreground/80">
											{t(card.description)}
										</p>
									</div>
								</article>
							))}
						</div>
					</div>
				</section>

				<HomeAuthSection />

				<HomeCommunityWall
					enabled={textureLibraryEnabled}
					loading={showcaseLoading}
					textures={communityTextures}
				/>
			</main>
		</PublicEntryShell>
	);
}

function HomeHero({
	heroCopy,
	isAuthenticated,
}: {
	heroCopy: string;
	isAuthenticated: boolean;
}) {
	const { t } = useTranslation();
	const primaryHref = isAuthenticated ? accountPaths.home : publicPaths.login;
	const primaryLabel = isAuthenticated
		? t("home.consoleAction")
		: t("home.primaryAction");

	return (
		<section className="relative -mt-20 overflow-hidden">
			<div aria-hidden="true" className="absolute inset-0">
				<img
					src={`${import.meta.env.BASE_URL}static/images/home-hero.webp`}
					alt=""
					className="size-full object-cover object-[68%_30%] dark:brightness-[.82] dark:saturate-[.95]"
					style={{
						WebkitMaskImage:
							"linear-gradient(to bottom, rgba(0, 0, 0, 1) 58%, rgba(0, 0, 0, 0) 100%)",
						maskImage:
							"linear-gradient(to bottom, rgba(0, 0, 0, 1) 58%, rgba(0, 0, 0, 0) 100%)",
					}}
				/>
				<div className="absolute inset-0 bg-gradient-to-r from-background from-10% via-background/65 via-42% to-transparent to-68% dark:via-background/55 dark:to-transparent" />
				{/* 移动端文字区叠在图上：加一层很淡的纵向遮罩托住标题和副标题 */}
				<div className="absolute inset-0 bg-gradient-to-b from-background/85 from-8% via-background/55 via-42% to-transparent to-72% xl:hidden" />
			</div>

			<div className="relative mx-auto grid min-h-[34rem] w-full max-w-[92rem] items-center gap-10 px-4 pt-28 pb-12 sm:px-8 lg:min-h-[46rem] lg:grid-cols-[minmax(0,1fr)] lg:px-12 lg:pt-36 lg:pb-16">
				<div className="public-home-enter min-w-0">
					<h1 className="max-w-2xl text-balance text-4xl font-semibold leading-[1.08] tracking-normal text-foreground sm:text-6xl">
						{t("home.heroTitlePrefix")}
						<br />
						<span className="text-primary">{t("home.heroTitleAccent")}</span>
					</h1>
					<p className="mt-5 max-w-xl text-sm leading-6 text-foreground/80 sm:text-base sm:leading-7">
						{heroCopy}
					</p>
					<div className="mt-8 flex flex-wrap items-center gap-3">
						<Link
							to={primaryHref}
							className={cn(
								buttonVariants({ size: "lg" }),
								"h-11 rounded-full px-5",
							)}
						>
							{primaryLabel}
							<Icon name="ArrowRight" className="size-4" />
						</Link>
						<a
							href="#about"
							className={cn(
								buttonVariants({ variant: "outline", size: "lg" }),
								"h-11 rounded-full border-border/70 bg-card/70 px-5",
							)}
						>
							{t("home.learnMore")}
						</a>
					</div>
				</div>
			</div>
		</section>
	);
}

function HomeAuthSection() {
	const { t } = useTranslation();

	return (
		<section
			aria-labelledby="home-auth-title"
			className="mx-auto w-full max-w-[92rem] px-4 py-12 sm:px-8 lg:px-12 lg:py-16"
		>
			<div className="relative overflow-hidden rounded-[2rem]">
				<img
					src={`${import.meta.env.BASE_URL}static/images/home-auth-bg.webp`}
					alt=""
					aria-hidden="true"
					className="absolute inset-0 size-full object-cover object-center dark:brightness-[.68] dark:saturate-[.9]"
				/>
				<div className="absolute inset-0 bg-gradient-to-r from-background/20 via-background/45 to-background/85 dark:from-background/35 dark:via-background/65 dark:to-background/90" />
				<div className="relative grid items-center gap-8 px-5 py-10 sm:px-8 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] lg:px-12 lg:py-14">
					<div aria-hidden="true" className="hidden lg:block" />
					<div className="min-w-0 rounded-[1.75rem] bg-card/90 p-6 backdrop-blur-md sm:p-8">
						<h2
							id="home-auth-title"
							className="max-w-lg text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
						>
							{t("home.authTitle")}
						</h2>
						<p className="mt-4 max-w-lg text-sm leading-6 text-muted-foreground sm:text-base sm:leading-7">
							{t("home.authDescription")}
						</p>
						<div className="mt-6 grid gap-4 sm:grid-cols-2">
							<div className="flex gap-3">
								<span className="grid size-9 shrink-0 place-items-center rounded-xl bg-primary-soft text-primary">
									<Icon name="Shield" className="size-4" />
								</span>
								<div className="min-w-0">
									<h3 className="text-sm font-semibold text-foreground">
										{t("home.authServiceTitle")}
									</h3>
									<p className="mt-1 text-xs leading-5 text-muted-foreground">
										{t("home.authServiceDescription")}
									</p>
								</div>
							</div>
							<div className="flex gap-3">
								<span className="grid size-9 shrink-0 place-items-center rounded-xl bg-primary-soft text-primary">
									<Icon name="User" className="size-4" />
								</span>
								<div className="min-w-0">
									<h3 className="text-sm font-semibold text-foreground">
										{t("home.authProfilesTitle")}
									</h3>
									<p className="mt-1 text-xs leading-5 text-muted-foreground">
										{t("home.authProfilesDescription")}
									</p>
								</div>
							</div>
						</div>
						<a
							href={PLAYER_DOCS_URL}
							target="_blank"
							rel="noreferrer"
							className="mt-6 inline-flex items-center gap-1.5 rounded-sm text-sm font-semibold text-primary hover:underline focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
						>
							{t("home.authDocsAction")}
							<Icon name="ArrowRight" className="size-4" />
						</a>
					</div>
				</div>
			</div>
		</section>
	);
}

function HomeCommunityWall({
	enabled,
	loading,
	textures,
}: {
	enabled: boolean;
	loading: boolean;
	textures: PublicTextureLibraryTextureMetadata[];
}) {
	const { t } = useTranslation();

	return (
		<section
			id="community"
			aria-labelledby="home-community-title"
			className="mx-auto w-full max-w-[92rem] px-4 py-12 sm:px-8 lg:px-12 lg:py-16"
		>
			<div className="grid gap-8 lg:grid-cols-[minmax(0,0.75fr)_minmax(0,1.5fr)] lg:items-center">
				<div className="min-w-0">
					<h2
						id="home-community-title"
						className="text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
					>
						{t("home.communityTitle")}
					</h2>
					<p className="mt-4 max-w-md text-sm leading-6 text-muted-foreground sm:text-base sm:leading-7">
						{t("home.communityDescription")}
					</p>
					{enabled ? (
						<Link
							to={publicPaths.textureLibrary}
							className={cn(
								buttonVariants({ size: "lg" }),
								"mt-5 h-11 rounded-full px-5",
							)}
						>
							{t("home.communityExploreAction")}
							<Icon name="ArrowRight" className="size-4" />
						</Link>
					) : null}
				</div>

				<div className="min-w-0">
					{loading ? (
						<div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
							{[
								"community-skeleton-1",
								"community-skeleton-2",
								"community-skeleton-3",
							].map((key) => (
								<div
									key={key}
									className="aspect-[4/5] animate-pulse rounded-2xl bg-secondary/45 motion-reduce:animate-none"
								/>
							))}
						</div>
					) : textures.length === 0 ? (
						<div className="grid min-h-56 place-items-center rounded-2xl bg-secondary/40 px-4 text-center text-sm text-muted-foreground">
							{t("home.communityEmpty")}
						</div>
					) : (
						<div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
							{textures.map((texture, index) => (
								<Link
									key={texture.id}
									to={publicTexturePath(texture.id)}
									className={cn(
										"group block min-w-0",
										index % 3 === 0 && "sm:translate-y-3",
										index % 3 === 2 && "sm:-translate-y-1",
									)}
								>
									{/* 抬升动画放在内层，链接命中区保持不动，鼠标贴在卡片下沿时不会反复失焦回弹 */}
									<span className="block overflow-hidden rounded-2xl bg-card p-1.5 transition-transform duration-200 ease-out group-hover:-translate-y-1 motion-reduce:transition-none motion-reduce:group-hover:translate-y-0">
										<div className="grid aspect-[4/5] place-items-center overflow-hidden rounded-xl bg-secondary/50 p-3">
											{texture.texture_type === "cape" ? (
												<MinecraftCapeFace
													src={imageUrlFor(texture)}
													alt={texture.name}
													draggable={false}
													className="h-full max-h-full max-w-full transition-transform duration-200 group-hover:scale-[1.03] motion-reduce:transition-none"
												/>
											) : (
												<img
													src={imageUrlFor(texture)}
													alt={texture.name}
													crossOrigin="anonymous"
													draggable={false}
													className="max-h-full max-w-full object-contain transition-transform duration-200 [image-rendering:pixelated] group-hover:scale-[1.03] motion-reduce:transition-none"
												/>
											)}
										</div>
										<div className="flex items-center justify-between gap-2 px-2 pt-2 pb-1.5">
											<span className="min-w-0 truncate text-xs font-semibold text-foreground">
												{texture.name}
											</span>
											<span className="shrink-0 text-[10px] text-muted-foreground">
												{texture.uploader?.name ?? t("library.unknownUploader")}
											</span>
										</div>
									</span>
								</Link>
							))}
						</div>
					)}
				</div>
			</div>
		</section>
	);
}
