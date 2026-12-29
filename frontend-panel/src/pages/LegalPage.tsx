import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { PublicFooter } from "@/components/layout/PublicFooter";
import { Icon, type IconName } from "@/components/ui/icon";
import { usePageTitle } from "@/hooks/usePageTitle";
import { publicPaths } from "@/router/routePaths";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

type LegalPageKind = "tos" | "privacy";

type LegalSection = {
	id: string;
	icon: IconName;
	titleKey: string;
	bodyKeys: readonly string[];
};

type LegalPageConfig = {
	icon: IconName;
	pageTitleKey: string;
	badgeKey: string;
	headingKey: string;
	leadKey: string;
	sections: readonly LegalSection[];
};

const legalPages = {
	tos: {
		icon: "Scroll",
		pageTitleKey: "legal.tos.pageTitle",
		badgeKey: "legal.tos.badge",
		headingKey: "legal.tos.heading",
		leadKey: "legal.tos.lead",
		sections: [
			{
				id: "scope",
				icon: "Globe",
				titleKey: "legal.tos.sections.scope.title",
				bodyKeys: [
					"legal.tos.sections.scope.body.0",
					"legal.tos.sections.scope.body.1",
				],
			},
			{
				id: "account",
				icon: "User",
				titleKey: "legal.tos.sections.account.title",
				bodyKeys: [
					"legal.tos.sections.account.body.0",
					"legal.tos.sections.account.body.1",
					"legal.tos.sections.account.body.2",
				],
			},
			{
				id: "profiles",
				icon: "Key",
				titleKey: "legal.tos.sections.profiles.title",
				bodyKeys: [
					"legal.tos.sections.profiles.body.0",
					"legal.tos.sections.profiles.body.1",
				],
			},
			{
				id: "textures",
				icon: "FileImage",
				titleKey: "legal.tos.sections.textures.title",
				bodyKeys: [
					"legal.tos.sections.textures.body.0",
					"legal.tos.sections.textures.body.1",
					"legal.tos.sections.textures.body.2",
				],
			},
			{
				id: "library",
				icon: "Images",
				titleKey: "legal.tos.sections.library.title",
				bodyKeys: [
					"legal.tos.sections.library.body.0",
					"legal.tos.sections.library.body.1",
					"legal.tos.sections.library.body.2",
				],
			},
			{
				id: "launcher",
				icon: "WifiHigh",
				titleKey: "legal.tos.sections.launcher.title",
				bodyKeys: [
					"legal.tos.sections.launcher.body.0",
					"legal.tos.sections.launcher.body.1",
					"legal.tos.sections.launcher.body.2",
				],
			},
			{
				id: "security",
				icon: "Lock",
				titleKey: "legal.tos.sections.security.title",
				bodyKeys: [
					"legal.tos.sections.security.body.0",
					"legal.tos.sections.security.body.1",
				],
			},
			{
				id: "operations",
				icon: "Wrench",
				titleKey: "legal.tos.sections.operations.title",
				bodyKeys: [
					"legal.tos.sections.operations.body.0",
					"legal.tos.sections.operations.body.1",
					"legal.tos.sections.operations.body.2",
				],
			},
			{
				id: "changes",
				icon: "ClipboardText",
				titleKey: "legal.tos.sections.changes.title",
				bodyKeys: [
					"legal.tos.sections.changes.body.0",
					"legal.tos.sections.changes.body.1",
				],
			},
			{
				id: "contact",
				icon: "EnvelopeSimple",
				titleKey: "legal.tos.sections.contact.title",
				bodyKeys: [
					"legal.tos.sections.contact.body.0",
					"legal.tos.sections.contact.body.1",
				],
			},
		],
	},
	privacy: {
		icon: "Shield",
		pageTitleKey: "legal.privacy.pageTitle",
		badgeKey: "legal.privacy.badge",
		headingKey: "legal.privacy.heading",
		leadKey: "legal.privacy.lead",
		sections: [
			{
				id: "collected",
				icon: "ListChecks",
				titleKey: "legal.privacy.sections.collected.title",
				bodyKeys: [
					"legal.privacy.sections.collected.body.0",
					"legal.privacy.sections.collected.body.1",
					"legal.privacy.sections.collected.body.2",
				],
			},
			{
				id: "auth",
				icon: "Key",
				titleKey: "legal.privacy.sections.auth.title",
				bodyKeys: [
					"legal.privacy.sections.auth.body.0",
					"legal.privacy.sections.auth.body.1",
				],
			},
			{
				id: "profiles-textures",
				icon: "Images",
				titleKey: "legal.privacy.sections.profilesTextures.title",
				bodyKeys: [
					"legal.privacy.sections.profilesTextures.body.0",
					"legal.privacy.sections.profilesTextures.body.1",
				],
			},
			{
				id: "use",
				icon: "Gear",
				titleKey: "legal.privacy.sections.use.title",
				bodyKeys: [
					"legal.privacy.sections.use.body.0",
					"legal.privacy.sections.use.body.1",
				],
			},
			{
				id: "public",
				icon: "FileImage",
				titleKey: "legal.privacy.sections.public.title",
				bodyKeys: [
					"legal.privacy.sections.public.body.0",
					"legal.privacy.sections.public.body.1",
					"legal.privacy.sections.public.body.2",
				],
			},
			{
				id: "logs",
				icon: "ClipboardText",
				titleKey: "legal.privacy.sections.logs.title",
				bodyKeys: [
					"legal.privacy.sections.logs.body.0",
					"legal.privacy.sections.logs.body.1",
				],
			},
			{
				id: "security",
				icon: "Lock",
				titleKey: "legal.privacy.sections.security.title",
				bodyKeys: [
					"legal.privacy.sections.security.body.0",
					"legal.privacy.sections.security.body.1",
				],
			},
			{
				id: "sharing",
				icon: "LinkSimple",
				titleKey: "legal.privacy.sections.sharing.title",
				bodyKeys: [
					"legal.privacy.sections.sharing.body.0",
					"legal.privacy.sections.sharing.body.1",
					"legal.privacy.sections.sharing.body.2",
				],
			},
			{
				id: "retention",
				icon: "Clock",
				titleKey: "legal.privacy.sections.retention.title",
				bodyKeys: [
					"legal.privacy.sections.retention.body.0",
					"legal.privacy.sections.retention.body.1",
				],
			},
			{
				id: "rights",
				icon: "Scale",
				titleKey: "legal.privacy.sections.rights.title",
				bodyKeys: [
					"legal.privacy.sections.rights.body.0",
					"legal.privacy.sections.rights.body.1",
				],
			},
			{
				id: "contact",
				icon: "EnvelopeSimple",
				titleKey: "legal.privacy.sections.contact.title",
				bodyKeys: [
					"legal.privacy.sections.contact.body.0",
					"legal.privacy.sections.contact.body.1",
				],
			},
		],
	},
} satisfies Record<LegalPageKind, LegalPageConfig>;

export function LegalPage({ kind }: { kind: LegalPageKind }) {
	const { t } = useTranslation();
	const config = legalPages[kind];
	const branding = useFrontendConfigStore((state) => state.branding);
	const serverName = branding.title || t("home.titleFallback");
	const pageTitle = t(config.pageTitleKey);
	usePageTitle(pageTitle);

	// biome-ignore lint/correctness/useExhaustiveDependencies: reset scroll when switching legal pages
	useEffect(() => {
		window.scrollTo({ top: 0, left: 0, behavior: "auto" });
	}, [kind]);

	return (
		<PublicEntryShell
			branding={branding}
			title={serverName}
			variant="home"
			hideLanguageOnMobile
			footer={<PublicFooter showBanner={false} />}
		>
			<main className="mx-auto grid w-full max-w-[92rem] gap-6 px-4 py-8 sm:px-8 lg:grid-cols-[19rem_minmax(0,1fr)] lg:px-12 lg:py-12">
				<aside className="min-w-0 lg:sticky lg:top-8 lg:self-start">
					<div className="rounded-2xl bg-card p-5">
						<div className="grid size-10 place-items-center rounded-xl bg-primary-soft text-primary">
							<Icon name={config.icon} className="size-5" />
						</div>
						<h1 className="mt-4 text-balance text-3xl font-semibold leading-tight tracking-normal text-foreground">
							{t(config.headingKey)}
						</h1>
						<p className="mt-3 text-sm leading-6 text-muted-foreground">
							{t(config.leadKey)}
						</p>
						<div className="mt-4 flex items-center gap-2 text-xs text-muted-foreground">
							<Icon name="Clock" className="size-4" />
							<span>
								{t("legal.common.lastUpdatedLabel")}{" "}
								{t("legal.common.lastUpdatedValue")}
							</span>
						</div>
					</div>

					<nav
						aria-label={t("legal.common.contents")}
						className="mt-3 rounded-2xl bg-card p-2"
					>
						{config.sections.map((section) => (
							<a
								key={section.id}
								href={`#${section.id}`}
								className="flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm text-muted-foreground transition-colors hover:bg-secondary/55 hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
							>
								<Icon
									name={section.icon}
									className="size-4 shrink-0 text-primary"
								/>
								<span className="min-w-0 truncate">{t(section.titleKey)}</span>
							</a>
						))}
					</nav>
				</aside>

				<section className="min-w-0 rounded-2xl bg-card p-5 sm:p-8 lg:p-10">
					<div className="flex flex-wrap items-center gap-2 pb-6 text-sm text-muted-foreground">
						<Link
							reloadDocument
							to={publicPaths.home}
							className="inline-flex items-center gap-2 rounded-md transition-colors hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
						>
							<Icon name="House" className="size-4" />
							{t("nav.home")}
						</Link>
						<span aria-hidden="true">/</span>
						<span className="font-medium text-foreground">{pageTitle}</span>
					</div>

					<div className="grid gap-8">
						{config.sections.map((section) => (
							<article key={section.id} id={section.id} className="scroll-mt-8">
								<div className="flex items-start gap-4">
									<div className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-primary-soft text-primary">
										<Icon name={section.icon} className="size-5" />
									</div>
									<div className="min-w-0">
										<h2 className="text-pretty text-xl font-semibold tracking-normal text-foreground">
											{t(section.titleKey)}
										</h2>
										<div className="mt-3 grid gap-3 text-sm leading-7 text-muted-foreground sm:text-base">
											{section.bodyKeys.map((bodyKey) => (
												<p key={bodyKey}>{t(bodyKey)}</p>
											))}
										</div>
									</div>
								</div>
							</article>
						))}
					</div>
				</section>
			</main>
		</PublicEntryShell>
	);
}
