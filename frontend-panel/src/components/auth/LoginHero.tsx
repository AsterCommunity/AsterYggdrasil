export type AuthHeroHeadline = {
	greeting: string;
	titleMain: string;
	titleAccent: string;
};

export function LoginHero({
	description,
	headline,
}: {
	description: string;
	headline: AuthHeroHeadline;
}) {
	return (
		<section className="hidden w-full max-w-2xl justify-self-start xl:block">
			<h2 className="text-[2.75rem] font-semibold leading-[1.12] tracking-normal text-foreground xl:text-[3.4rem]">
				{headline.greeting}
				<br />
				{headline.titleMain}
				<br />
				<span className="text-primary">{headline.titleAccent}</span>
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
