import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Icon } from "@/components/ui/icon";
import { accountPaths } from "@/router/routePaths";

export function HelpPromptCard() {
	const { t } = useTranslation();

	return (
		<section className="relative flex min-w-0 flex-col justify-center overflow-hidden rounded-2xl bg-card p-6">
			<div
				aria-hidden="true"
				className="absolute -top-14 -right-10 size-44 rounded-full bg-warm-accent/35 blur-2xl"
			/>
			<div className="relative">
				<div className="grid size-11 place-items-center rounded-xl bg-warm-accent/45 text-foreground">
					<Icon name="BookOpenText" className="size-5" />
				</div>
				<h2 className="mt-4 text-xl font-semibold tracking-normal text-foreground">
					{t("account.overview.helpTitle")}
				</h2>
				<p className="mt-2 max-w-md text-sm leading-6 text-muted-foreground">
					{t("account.overview.helpDescription")}
				</p>
				<Link
					to={accountPaths.help}
					className="mt-4 inline-flex items-center gap-1.5 rounded-sm text-sm font-semibold text-primary hover:underline focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
				>
					{t("account.overview.helpAction")}
					<Icon name="ArrowRight" className="size-4" />
				</Link>
			</div>
		</section>
	);
}
