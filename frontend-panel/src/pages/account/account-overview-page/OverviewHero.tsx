import { useTranslation } from "react-i18next";

export function OverviewHero({ displayName }: { displayName: string }) {
	const { t } = useTranslation();

	return (
		<section
			aria-labelledby="overview-hero-title"
			className="relative overflow-hidden rounded-[1.75rem]"
		>
			<img
				aria-hidden="true"
				src={`${import.meta.env.BASE_URL}static/images/home-hero.webp`}
				alt=""
				className="absolute inset-y-0 right-0 hidden h-full w-[66%] object-cover object-center opacity-80 sm:block dark:opacity-35"
				style={{
					WebkitMaskImage:
						"linear-gradient(to right, transparent 0%, black 40%)",
					maskImage: "linear-gradient(to right, transparent 0%, black 40%)",
				}}
			/>
			<div
				aria-hidden="true"
				className="absolute inset-0 bg-gradient-to-r from-background via-background/85 to-transparent"
			/>
			<div className="relative max-w-3xl px-6 py-8 sm:px-9 sm:py-10 lg:py-12">
				<h1
					id="overview-hero-title"
					className="text-3xl font-semibold leading-tight tracking-normal text-foreground sm:text-4xl"
				>
					{t("account.welcome", { username: displayName })}
				</h1>
				<p className="mt-3 max-w-xl text-sm leading-6 text-muted-foreground sm:text-base">
					{t("account.overview.subtitle")}
				</p>
			</div>
		</section>
	);
}
