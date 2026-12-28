import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { buttonVariants } from "@/components/ui/buttonVariants";
import type { IconName } from "@/components/ui/icon";
import { Icon } from "@/components/ui/icon";
import { LauncherSetupCard } from "@/components/yggdrasil/LauncherSetupCard";
import { usePageTitle } from "@/hooks/usePageTitle";
import { cn } from "@/lib/utils";
import { accountPaths, publicPaths } from "@/router/routePaths";

const PLAYER_DOCS_URL = "https://yggdrasil.docs.astercosm.com/players/";

const FAQ_ENTRIES: readonly {
	id: string;
	icon: IconName;
	to: string;
	reloadDocument?: boolean;
}[] = [
	{ id: "identities", icon: "User", to: accountPaths.profiles },
	{ id: "binding", icon: "TShirt", to: accountPaths.wardrobe },
	{ id: "upload", icon: "Upload", to: accountPaths.wardrobe },
	{
		id: "library",
		icon: "Images",
		to: publicPaths.textureLibrary,
		reloadDocument: true,
	},
	{ id: "security", icon: "Shield", to: `${accountPaths.settings}#security` },
];

export default function HelpPage() {
	const { t } = useTranslation();
	usePageTitle(t("help.title"));

	return (
		<AppPageShell>
			<header className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
				<div className="max-w-2xl">
					<h1 className="text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl">
						{t("help.title")}
					</h1>
					<p className="mt-3 text-sm leading-6 text-muted-foreground sm:text-base">
						{t("help.description")}
					</p>
				</div>
				<a
					href={PLAYER_DOCS_URL}
					target="_blank"
					rel="noreferrer"
					className={cn(
						buttonVariants({ variant: "outline" }),
						"h-10 shrink-0 rounded-full border-border/70 bg-card px-4",
					)}
				>
					<Icon name="BookOpenText" className="size-4" />
					{t("help.playerDocs")}
					<Icon
						name="ArrowSquareOut"
						className="size-3.5 text-muted-foreground"
					/>
				</a>
			</header>

			<div className="grid items-start gap-6 xl:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]">
				<LauncherSetupCard showServerOwner />

				<section
					aria-labelledby="help-faq-title"
					className="rounded-2xl bg-card p-6"
				>
					<h2 id="help-faq-title" className="text-xl font-semibold">
						{t("help.faqTitle")}
					</h2>
					<p className="mt-1.5 text-sm leading-6 text-muted-foreground">
						{t("help.faqDescription")}
					</p>

					<div className="mt-5 grid gap-3">
						{FAQ_ENTRIES.map((entry) => (
							<article
								key={entry.id}
								className="grid grid-cols-[auto_minmax(0,1fr)] gap-3 rounded-xl bg-secondary/45 p-4"
							>
								<div className="grid size-10 place-items-center rounded-xl bg-primary-soft text-primary">
									<Icon name={entry.icon} className="size-5" />
								</div>
								<div className="min-w-0">
									<h3 className="text-sm font-semibold text-foreground">
										{t(`help.faq.${entry.id}.title`)}
									</h3>
									<p className="mt-1 text-xs leading-5 text-muted-foreground">
										{t(`help.faq.${entry.id}.description`)}
									</p>
									<Link
										to={entry.to}
										reloadDocument={entry.reloadDocument}
										className="mt-2 inline-flex items-center gap-1 rounded-sm text-xs font-semibold text-primary hover:underline focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
									>
										{t(`help.faq.${entry.id}.action`)}
										<Icon name="ArrowRight" className="size-3.5" />
									</Link>
								</div>
							</article>
						))}
					</div>
				</section>
			</div>
		</AppPageShell>
	);
}
