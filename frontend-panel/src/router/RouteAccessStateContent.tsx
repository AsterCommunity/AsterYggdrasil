import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { buttonVariants } from "@/components/ui/buttonVariants";
import { Icon, type IconName } from "@/components/ui/icon";
import { usePageTitle } from "@/hooks/usePageTitle";
import { cn } from "@/lib/utils";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

export type RouteAccessStateProps = {
	actionHref?: string;
	actionLabelKey: string;
	actionOnClick?: () => void;
	descriptionKey: string;
	icon: IconName;
	secondaryActionHref?: string;
	secondaryActionLabelKey?: string;
	titleKey: string;
};

export function RouteAccessStateContent({
	actionHref,
	actionLabelKey,
	actionOnClick,
	descriptionKey,
	icon,
	secondaryActionHref,
	secondaryActionLabelKey,
	titleKey,
}: RouteAccessStateProps) {
	const { t } = useTranslation();
	const branding = useFrontendConfigStore((state) => state.branding);
	const brandTitle = branding.title || "AsterYggdrasil";
	const title = t(titleKey);

	usePageTitle(title);

	return (
		<PublicEntryShell branding={branding} title={brandTitle} variant="auth">
			<main className="mx-auto flex w-full max-w-2xl flex-1 items-center px-4 py-12 sm:px-6">
				<section className="grid w-full gap-5 rounded-[1.75rem] bg-card/90 p-6 text-card-foreground backdrop-blur-xl sm:p-8">
					<div className="flex size-12 items-center justify-center rounded-xl bg-primary-soft text-primary">
						<Icon name={icon} className="size-6" />
					</div>
					<div className="grid gap-2">
						<h1 className="text-2xl font-semibold tracking-normal">{title}</h1>
						<p className="text-sm leading-6 text-muted-foreground">
							{t(descriptionKey)}
						</p>
					</div>
					<div className="flex flex-wrap items-center gap-3">
						{actionHref ? (
							<Link
								to={actionHref}
								className={cn(
									buttonVariants({ size: "lg" }),
									"h-11 rounded-full px-5",
								)}
							>
								{t(actionLabelKey)}
								<Icon name="ArrowRight" className="size-4" />
							</Link>
						) : (
							<button
								type="button"
								onClick={actionOnClick}
								className={cn(
									buttonVariants({ size: "lg" }),
									"h-11 rounded-full px-5",
								)}
							>
								{t(actionLabelKey)}
							</button>
						)}
						{secondaryActionHref && secondaryActionLabelKey ? (
							<Link
								to={secondaryActionHref}
								className={cn(
									buttonVariants({ size: "lg", variant: "outline" }),
									"h-11 rounded-full border-border/70 bg-card/70 px-5",
								)}
							>
								{t(secondaryActionLabelKey)}
							</Link>
						) : null}
					</div>
				</section>
			</main>
		</PublicEntryShell>
	);
}
