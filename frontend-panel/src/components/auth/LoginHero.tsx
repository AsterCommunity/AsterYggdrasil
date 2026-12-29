import { useTranslation } from "react-i18next";
import { AccentHeadline } from "./AccentHeadline";
import { type AuthFeature, AuthFeatureList } from "./AuthFeatureList";

export function LoginHero({
	isRegister,
	headline,
	description,
}: {
	isRegister: boolean;
	headline: string;
	description: string;
}) {
	const { t } = useTranslation();
	const features: AuthFeature[] = isRegister
		? [
				{
					icon: "Shield",
					title: t("login.registerFeatureSecureTitle"),
					description: t("login.registerFeatureSecureDescription"),
				},
				{
					icon: "User",
					title: t("login.registerFeatureProfileTitle"),
					description: t("login.registerFeatureProfileDescription"),
				},
				{
					icon: "ChartBar",
					title: t("login.registerFeatureAuditTitle"),
					description: t("login.registerFeatureAuditDescription"),
				},
			]
		: [];

	if (!isRegister) {
		return (
			<section className="hidden w-full max-w-2xl justify-self-start xl:block">
				<h2 className="text-[2.75rem] font-semibold leading-[1.12] tracking-normal text-foreground xl:text-[3.4rem]">
					{t("login.heroGreeting")}
					<br />
					{t("login.heroTitleMain")}
					<br />
					<span className="text-primary">{t("login.heroTitleAccent")}</span>
				</h2>
				<p className="mt-6 max-w-md text-base leading-7 text-foreground/75">
					{description}
				</p>
				<div
					aria-hidden="true"
					className="mt-7 flex items-center gap-2 text-primary"
				>
					<span className="h-px w-16 bg-primary/35" />
					<span className="size-1.5 rounded-full bg-primary" />
				</div>
			</section>
		);
	}

	return (
		<section className="hidden w-full max-w-xl justify-self-start xl:block">
			<h2 className="max-w-[13ch] text-5xl font-semibold leading-tight tracking-normal text-foreground">
				<AccentHeadline text={headline} />
			</h2>
			<p className="mt-5 max-w-lg text-base leading-7 text-foreground/75">
				{description}
			</p>
			<AuthFeatureList features={features} />
		</section>
	);
}
