import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { BrandMark } from "@/components/layout/BrandMark";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon, type IconName } from "@/components/ui/icon";
import { MinecraftSkinAvatar } from "@/components/yggdrasil/MinecraftSkinAvatar";
import { PublicHeaderActions } from "@/components/yggdrasil/PublicHeaderActions";
import { usePageTitle } from "@/hooks/usePageTitle";
import { usePublicSession } from "@/hooks/usePublicSession";
import type { AppliedBranding } from "@/lib/branding";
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

// Built-in default skins served by the backend image route; used only when
// the public library is empty so the showcase still reads as a showcase.
const FALLBACK_SKIN_URL =
	"/api/v1/texture-images/394b483392052fb28d6271c736ba0df0394223c93b6348f1f1d135fdb7412daa";

const VALUE_CARDS: ReadonlyArray<{
	id: string;
	icon: IconName;
	title: string;
	description: string;
}> = [
	{
		id: "identity",
		icon: "User",
		title: "home.valueIdentityTitle",
		description: "home.valueIdentityDescription",
	},
	{
		id: "appearance",
		icon: "TShirt",
		title: "home.valueAppearanceTitle",
		description: "home.valueAppearanceDescription",
	},
	{
		id: "community",
		icon: "Images",
		title: "home.valueCommunityTitle",
		description: "home.valueCommunityDescription",
	},
];

type ShowcaseItem = {
	id: string;
	capeUrl: string | null;
	name: string;
	previewUrl: string;
	skinUrl: string;
};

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
	const [textures, setTextures] = useState<
		PublicTextureLibraryTextureMetadata[]
	>([]);
	const [showcaseLoading, setShowcaseLoading] = useState(textureLibraryEnabled);
	const serverName = branding.title || t("home.titleFallback");
	const heroCopy = branding.description || t("home.heroCopy");

	usePageTitle(serverName);

	useEffect(() => {
		if (!textureLibraryEnabled) {
			setTextures([]);
			setShowcaseLoading(false);
			return;
		}
		let cancelled = false;
		setShowcaseLoading(true);
		yggdrasilService
			.listPublicTextureLibraryTextures({ limit: 9 })
			.then((page) => {
				if (cancelled) return;
				setTextures(page.items);
			})
			.catch(() => {
				if (!cancelled) setTextures([]);
			})
			.finally(() => {
				if (!cancelled) setShowcaseLoading(false);
			});
		return () => {
			cancelled = true;
		};
	}, [textureLibraryEnabled]);

	const showcaseItems = useMemo<ShowcaseItem[]>(() => {
		const skins = textures.filter((texture) => texture.texture_type === "skin");
		const capes = textures.filter((texture) => texture.texture_type === "cape");
		if (skins.length > 0) {
			return skins.slice(0, 6).map((skin, index) => ({
				id: String(skin.id),
				name: skin.name,
				previewUrl: imageUrlFor(skin),
				skinUrl: imageUrlFor(skin),
				capeUrl: capes[index]
					? imageUrlFor(capes[index])
					: capes[0]
						? imageUrlFor(capes[0])
						: null,
			}));
		}
		return [
			{
				id: "default",
				name: t("home.panelDefaultName"),
				previewUrl: FALLBACK_SKIN_URL,
				skinUrl: FALLBACK_SKIN_URL,
				capeUrl: null,
			},
		];
	}, [t, textures]);

	const communityTextures = textures.slice(0, 6);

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
						href={PLAYER_DOCS_URL}
						target="_blank"
						rel="noreferrer"
						className="transition-colors hover:text-foreground"
					>
						{t("home.navDocs")}
					</a>
					<a
						href="#community"
						className="transition-colors hover:text-foreground"
					>
						{t("home.navCommunity")}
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
			footer={
				<HomeFooter branding={branding} isAuthenticated={isAuthenticated} />
			}
		>
			<main className="min-w-0 flex-1">
				<HomeHero
					heroCopy={heroCopy}
					isAuthenticated={isAuthenticated}
					showcaseItem={showcaseItems[0]}
				/>

				<section
					id="about"
					aria-labelledby="home-value-title"
					className="mx-auto w-full max-w-[92rem] px-4 py-16 sm:px-8 lg:px-12"
				>
					<div className="grid items-center gap-10 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,1.6fr)]">
						<div className="min-w-0">
							<div className="text-xs font-semibold tracking-[0.16em] text-primary uppercase">
								{t("home.valueEyebrow")}
							</div>
							<h2
								id="home-value-title"
								className="mt-3 max-w-sm text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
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
									className="min-w-0 rounded-2xl bg-card p-5"
								>
									<div className="mb-5 flex h-24 items-center justify-center rounded-xl bg-secondary/45">
										{card.id === "identity" ? (
											<div className="flex items-center gap-2">
												<MinecraftSkinAvatar
													name="Alex"
													skinUrl={FALLBACK_SKIN_URL}
													className="size-12 rounded-xl bg-card"
												/>
												<MinecraftSkinAvatar
													name="Steve"
													skinUrl={FALLBACK_SKIN_URL}
													className="size-12 rounded-xl bg-card"
												/>
											</div>
										) : (
											<span className="grid size-12 place-items-center rounded-xl bg-card text-primary">
												<Icon name={card.icon} className="size-6" />
											</span>
										)}
									</div>
									<h3 className="text-base font-semibold text-foreground">
										{t(card.title)}
									</h3>
									<p className="mt-1.5 text-sm leading-6 text-muted-foreground">
										{t(card.description)}
									</p>
								</article>
							))}
						</div>
					</div>
				</section>

				<HomeShowcase
					items={showcaseItems}
					loading={showcaseLoading}
					textures={textures}
				/>

				<HomeAuthSection fallbackSkinUrl={FALLBACK_SKIN_URL} />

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
	showcaseItem,
}: {
	heroCopy: string;
	isAuthenticated: boolean;
	showcaseItem?: ShowcaseItem;
}) {
	const { t } = useTranslation();
	const primaryHref = isAuthenticated ? accountPaths.home : publicPaths.login;
	const primaryLabel = isAuthenticated
		? t("home.consoleAction")
		: t("home.primaryAction");

	return (
		<section className="relative overflow-hidden">
			<div
				aria-hidden="true"
				className="pointer-events-none absolute inset-x-0 top-0 -z-0 h-[34rem] bg-gradient-to-b from-primary-soft/80 via-primary-soft/20 to-transparent"
			/>
			<div className="relative mx-auto grid w-full max-w-[92rem] items-center gap-10 px-4 pt-6 pb-14 sm:px-8 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)] lg:px-12 lg:pt-10 lg:pb-20">
				<div className="public-home-enter min-w-0">
					<span className="inline-flex items-center gap-2 rounded-full bg-card/80 px-3 py-1.5 text-xs font-semibold tracking-[0.12em] text-primary uppercase backdrop-blur">
						<Icon name="Grid" className="size-3.5" />
						{t("home.heroBadge")}
					</span>
					<h1 className="mt-5 max-w-2xl text-balance text-4xl font-semibold leading-[1.08] tracking-normal text-foreground sm:text-6xl">
						{t("home.heroTitlePrefix")}
						<br />
						<span className="text-primary">{t("home.heroTitleAccent")}</span>
					</h1>
					<p className="mt-5 max-w-xl text-sm leading-6 text-foreground/75 sm:text-base sm:leading-7">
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

				<HomeHeroScene showcaseItem={showcaseItem} />
			</div>
		</section>
	);
}

function HomeHeroScene({ showcaseItem }: { showcaseItem?: ShowcaseItem }) {
	const { t } = useTranslation();
	const previewUrl = showcaseItem?.previewUrl ?? FALLBACK_SKIN_URL;
	const skinName = showcaseItem?.name ?? t("home.panelDefaultName");
	const capeName = showcaseItem?.capeUrl
		? t("home.panelCapeSet")
		: t("home.panelCapeNone");

	return (
		<div className="public-home-enter relative min-h-[24rem] overflow-hidden rounded-[2rem] bg-gradient-to-b from-primary-soft via-card to-secondary/70 sm:min-h-[28rem] lg:min-h-[32rem]">
			<div
				aria-hidden="true"
				className="pointer-events-none absolute -top-12 -right-12 size-56 rounded-full bg-primary/20 blur-3xl"
			/>
			<div
				aria-hidden="true"
				className="pointer-events-none absolute top-16 left-8 h-8 w-28 rounded-full bg-card/80 blur-[1px]"
			/>
			<div
				aria-hidden="true"
				className="pointer-events-none absolute top-28 left-24 h-6 w-20 rounded-full bg-card/70 blur-[1px]"
			/>
			<div
				aria-hidden="true"
				className="pointer-events-none absolute top-20 right-28 h-6 w-24 rounded-full bg-card/70 blur-[1px]"
			/>

			<div className="relative grid size-full min-h-[24rem] items-end sm:min-h-[28rem] lg:min-h-[32rem] lg:grid-cols-[minmax(0,1fr)_minmax(0,13rem)]">
				<div className="relative flex min-h-[20rem] items-end justify-center pb-8 sm:min-h-[24rem]">
					{/* 方块浮岛占位：不引入新插画，先用几何色块承接角色展示 */}
					<div
						aria-hidden="true"
						className="absolute bottom-4 left-1/2 h-8 w-64 -translate-x-1/2 rounded-[999px] bg-primary/10 blur-xl"
					/>
					<div className="relative">
						<div className="mx-auto grid size-44 place-items-center rounded-3xl bg-card/80 p-3 backdrop-blur sm:size-52">
							<img
								src={previewUrl}
								alt={skinName}
								crossOrigin="anonymous"
								draggable={false}
								className="max-h-full max-w-full object-contain [image-rendering:pixelated]"
							/>
						</div>
						<div
							aria-hidden="true"
							className="mx-auto -mt-3 grid w-52 grid-cols-6 gap-0.5 sm:w-60"
						>
							<span className="col-span-6 h-3 rounded-sm bg-success/45" />
							<span className="col-span-6 h-4 bg-warm-accent/55" />
							<span className="col-span-5 col-start-2 h-3 bg-warm-accent/40" />
							<span className="col-span-4 col-start-3 h-2 bg-warm-accent/30" />
						</div>
					</div>
				</div>

				<aside className="m-3 rounded-2xl bg-card/95 p-4 backdrop-blur sm:m-5 lg:m-4 lg:self-center">
					<div className="text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
						{t("home.identityPanelTitle")}
					</div>
					<dl className="mt-3 grid gap-2.5 text-xs">
						<div className="flex items-center justify-between gap-2">
							<dt className="text-muted-foreground">{t("home.panelPlayer")}</dt>
							<dd className="max-w-[9rem] truncate font-semibold text-foreground">
								{skinName}
							</dd>
						</div>
						<div className="flex items-center justify-between gap-2">
							<dt className="text-muted-foreground">{t("home.panelUuid")}</dt>
							<dd className="font-mono font-medium text-foreground">
								df1ea4a2…3dda
							</dd>
						</div>
						<div className="flex items-center justify-between gap-2">
							<dt className="text-muted-foreground">{t("home.panelSkin")}</dt>
							<dd className="max-w-[9rem] truncate font-semibold text-foreground">
								{skinName}
							</dd>
						</div>
						<div className="flex items-center justify-between gap-2">
							<dt className="text-muted-foreground">{t("home.panelCape")}</dt>
							<dd className="font-semibold text-foreground">{capeName}</dd>
						</div>
					</dl>
				</aside>
			</div>
		</div>
	);
}

function HomeShowcase({
	items,
	loading,
	textures,
}: {
	items: ShowcaseItem[];
	loading: boolean;
	textures: PublicTextureLibraryTextureMetadata[];
}) {
	const { t } = useTranslation();
	const [index, setIndex] = useState(0);
	const [mode, setMode] = useState<"skin" | "cape">("skin");
	const activeItem = items[index] ?? items[0];
	const capeUrl =
		textures.find((texture) => texture.texture_type === "cape")?.url ??
		activeItem?.capeUrl ??
		null;
	const previewUrl =
		mode === "cape" && capeUrl
			? capeUrl
			: (activeItem?.previewUrl ?? FALLBACK_SKIN_URL);

	const step = useCallback(
		(direction: 1 | -1) => {
			setIndex((current) => {
				const next = current + direction;
				if (next < 0) return items.length - 1;
				if (next >= items.length) return 0;
				return next;
			});
		},
		[items.length],
	);

	return (
		<section
			aria-labelledby="home-showcase-title"
			className="mx-auto w-full max-w-[92rem] px-4 py-8 sm:px-8 lg:px-12"
		>
			<div className="grid items-center gap-8 rounded-[2rem] bg-card/70 p-5 sm:p-8 lg:grid-cols-[minmax(0,0.75fr)_minmax(0,1.2fr)_minmax(0,0.85fr)]">
				<div className="min-w-0">
					<div className="text-xs font-semibold tracking-[0.16em] text-primary uppercase">
						{t("home.showcaseEyebrow")}
					</div>
					<h2
						id="home-showcase-title"
						className="mt-3 text-3xl font-semibold leading-tight tracking-normal text-foreground"
					>
						{t("home.showcaseTitle")}
					</h2>
					<p className="mt-3 text-sm leading-6 text-muted-foreground">
						{t("home.showcaseDescription")}
					</p>
					<Link
						to={accountPaths.wardrobe}
						className={cn(
							buttonVariants({ variant: "outline", size: "sm" }),
							"mt-5 rounded-full",
						)}
					>
						{t("home.showcaseWardrobeAction")}
						<Icon name="ArrowRight" className="size-3.5" />
					</Link>
				</div>

				<div className="flex min-w-0 items-center justify-center gap-3">
					<div className="grid shrink-0 gap-2">
						<button
							type="button"
							aria-pressed={mode === "skin"}
							onClick={() => setMode("skin")}
							className={cn(
								"grid w-14 gap-1 rounded-xl px-2 py-3 text-[11px] font-medium transition-colors",
								mode === "skin"
									? "bg-primary text-primary-foreground"
									: "bg-secondary/60 text-muted-foreground hover:text-foreground",
							)}
						>
							<Icon name="TShirt" className="mx-auto size-4" />
							{t("home.showcaseSkin")}
						</button>
						<button
							type="button"
							aria-pressed={mode === "cape"}
							onClick={() => setMode("cape")}
							className={cn(
								"grid w-14 gap-1 rounded-xl px-2 py-3 text-[11px] font-medium transition-colors",
								mode === "cape"
									? "bg-primary text-primary-foreground"
									: "bg-secondary/60 text-muted-foreground hover:text-foreground",
							)}
						>
							<Icon name="FileImage" className="mx-auto size-4" />
							{t("home.showcaseCape")}
						</button>
					</div>
					<div className="grid aspect-[4/5] w-full max-w-[18rem] place-items-center overflow-hidden rounded-[1.5rem] bg-secondary/45 p-5">
						{loading ? (
							<div className="size-full animate-pulse rounded-xl bg-card/70 motion-reduce:animate-none" />
						) : mode === "cape" && !capeUrl ? (
							<span className="text-center text-xs text-muted-foreground">
								{t("home.showcaseEmpty")}
							</span>
						) : (
							<img
								src={previewUrl}
								alt={activeItem?.name ?? t("home.panelDefaultName")}
								crossOrigin="anonymous"
								draggable={false}
								className="max-h-full max-w-full object-contain [image-rendering:pixelated]"
							/>
						)}
					</div>
				</div>

				<div className="min-w-0">
					<div className="relative grid grid-cols-4 gap-2">
						{items.slice(0, 4).map((item, itemIndex) => (
							<button
								key={item.id}
								type="button"
								onClick={() => setIndex(itemIndex)}
								aria-pressed={itemIndex === index}
								className={cn(
									"grid aspect-square place-items-center overflow-hidden rounded-xl bg-secondary/45 p-2 transition-colors",
									itemIndex === index
										? "ring-2 ring-primary/60"
										: "hover:bg-secondary/70",
								)}
							>
								<img
									src={item.previewUrl}
									alt={item.name}
									crossOrigin="anonymous"
									draggable={false}
									className="max-h-full max-w-full object-contain [image-rendering:pixelated]"
								/>
							</button>
						))}
					</div>
					{items.length > 1 ? (
						<div className="mt-4 flex items-center justify-between">
							<button
								type="button"
								aria-label={t("home.showcasePrevious")}
								onClick={() => step(-1)}
								className="grid size-9 place-items-center rounded-full bg-secondary/60 text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
							>
								<Icon name="CaretLeft" className="size-4" />
							</button>
							<span className="text-xs text-muted-foreground">
								{activeItem?.name}
							</span>
							<button
								type="button"
								aria-label={t("home.showcaseNext")}
								onClick={() => step(1)}
								className="grid size-9 place-items-center rounded-full bg-secondary/60 text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
							>
								<Icon name="CaretRight" className="size-4" />
							</button>
						</div>
					) : null}
				</div>
			</div>
		</section>
	);
}

function HomeAuthSection({ fallbackSkinUrl }: { fallbackSkinUrl: string }) {
	const { t } = useTranslation();

	return (
		<section
			aria-labelledby="home-auth-title"
			className="mx-auto w-full max-w-[92rem] px-4 py-14 sm:px-8 lg:px-12 lg:py-20"
		>
			<div className="grid items-center gap-10 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
				<div
					aria-hidden="true"
					className="rounded-[1.75rem] bg-primary-soft/80 p-4 sm:p-6"
				>
					<div className="rounded-2xl bg-card p-3">
						<div className="flex items-center gap-1.5 px-1">
							<span className="size-2.5 rounded-full bg-destructive/70" />
							<span className="size-2.5 rounded-full bg-warning/80" />
							<span className="size-2.5 rounded-full bg-success/80" />
						</div>
						<div className="mt-3 grid place-items-center rounded-xl bg-gradient-to-b from-primary-soft to-secondary px-4 py-8">
							<MinecraftSkinAvatar
								name="Player"
								skinUrl={fallbackSkinUrl}
								className="size-16 rounded-2xl bg-card"
							/>
							<div className="mt-3 text-sm font-semibold text-foreground">
								{t("home.panelDefaultName")}
							</div>
							<div className="mt-3 h-8 w-32 rounded-full bg-primary" />
						</div>
					</div>
				</div>

				<div className="min-w-0">
					<div className="text-xs font-semibold tracking-[0.16em] text-primary uppercase">
						{t("home.authEyebrow")}
					</div>
					<h2
						id="home-auth-title"
						className="mt-3 max-w-lg text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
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
					<div className="text-xs font-semibold tracking-[0.16em] text-primary uppercase">
						{t("home.communityEyebrow")}
					</div>
					<h2
						id="home-community-title"
						className="mt-3 text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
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
								buttonVariants({ size: "sm" }),
								"mt-5 rounded-full px-4",
							)}
						>
							{t("home.communityExploreAction")}
							<Icon name="ArrowRight" className="size-3.5" />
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
					) : communityTexturesList(textures).length === 0 ? (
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
										"group min-w-0 overflow-hidden rounded-2xl bg-card p-1.5 transition-transform duration-200 ease-out hover:-translate-y-1 motion-reduce:transition-none motion-reduce:hover:translate-y-0",
										index % 3 === 0 && "sm:translate-y-3",
										index % 3 === 2 && "sm:-translate-y-1",
									)}
								>
									<div className="grid aspect-[4/5] place-items-center overflow-hidden rounded-xl bg-secondary/50 p-3">
										<img
											src={imageUrlFor(texture)}
											alt={texture.name}
											crossOrigin="anonymous"
											draggable={false}
											className="max-h-full max-w-full object-contain transition-transform duration-200 [image-rendering:pixelated] group-hover:scale-[1.03] motion-reduce:transition-none"
										/>
									</div>
									<div className="flex items-center justify-between gap-2 px-2 pt-2 pb-1.5">
										<span className="min-w-0 truncate text-xs font-semibold text-foreground">
											{texture.name}
										</span>
										<span className="shrink-0 text-[10px] text-muted-foreground">
											{texture.uploader?.name ?? t("library.unknownUploader")}
										</span>
									</div>
								</Link>
							))}
						</div>
					)}
				</div>
			</div>
		</section>
	);
}

function communityTexturesList(
	textures: PublicTextureLibraryTextureMetadata[],
) {
	return textures;
}

function HomeFooter({
	branding,
	isAuthenticated,
}: {
	branding: AppliedBranding;
	isAuthenticated: boolean;
}) {
	const { t } = useTranslation();
	const year = new Date().getFullYear();
	const textureLibraryEnabled = useFrontendConfigStore(
		(state) => state.textureLibrary.enabled,
	);
	const title = branding.title || t("brand.name");
	const description = branding.description || t("footer.description");
	const footerLinks = [
		{ id: "account", to: accountPaths.home, label: "nav.account" },
		{
			id: "texture-library",
			to: publicPaths.textureLibrary,
			label: "nav.textureLibrary",
			reloadDocument: true,
		},
		{ id: "tos", to: publicPaths.tos, label: "nav.tos" },
		{ id: "privacy", to: publicPaths.privacy, label: "nav.privacy" },
	].filter((link) => link.id !== "texture-library" || textureLibraryEnabled);

	return (
		<footer className="mx-auto w-full max-w-[92rem] px-4 pb-8 sm:px-8 lg:px-12">
			<div className="grid items-center gap-6 rounded-[2rem] bg-primary-soft/80 px-6 py-8 sm:px-10 lg:grid-cols-[minmax(0,1fr)_auto]">
				<div className="flex min-w-0 items-center gap-4">
					<BrandMark branding={branding} className="size-10 shrink-0" />
					<div className="min-w-0">
						<h2 className="text-xl font-semibold tracking-normal text-foreground sm:text-2xl">
							{t("home.footerTitle")}
						</h2>
						<p className="mt-1 text-sm text-muted-foreground">
							{t("home.footerDescription")}
						</p>
					</div>
				</div>
				<Link
					to={isAuthenticated ? accountPaths.home : publicPaths.login}
					className={cn(
						buttonVariants({ size: "lg" }),
						"h-11 justify-center rounded-full px-5",
					)}
				>
					{t("home.footerAction")}
					<Icon name="ArrowRight" className="size-4" />
				</Link>
			</div>

			<div className="mt-8 grid gap-6 border-b border-border/70 pb-6 md:grid-cols-[minmax(0,1fr)_auto] md:items-center">
				<div className="flex min-w-0 items-center gap-3">
					<BrandMark branding={branding} className="size-9 shrink-0" />
					<div className="min-w-0">
						<div className="truncate text-sm font-semibold text-foreground">
							{title}
						</div>
						<p className="mt-1 max-w-md text-xs leading-5 text-muted-foreground">
							{description}
						</p>
					</div>
				</div>
				<nav
					aria-label={t("footer.navigation")}
					className="flex flex-wrap items-center gap-x-6 gap-y-2 text-sm text-muted-foreground"
				>
					{footerLinks.map((link) => (
						<Link
							key={link.id}
							to={link.to}
							reloadDocument={"reloadDocument" in link}
							className="transition-colors hover:text-foreground"
						>
							{t(link.label)}
						</Link>
					))}
				</nav>
			</div>

			<div className="mt-5 text-xs text-muted-foreground">
				{t("footer.copyright", { year, name: title })}
			</div>
		</footer>
	);
}
