import { Icon, type IconName } from "@/components/ui/icon";

export type AuthFeature = {
	icon: IconName;
	title: string;
	description: string;
};

export function AuthFeatureList({ features }: { features: AuthFeature[] }) {
	return (
		<div className="mt-9 grid max-w-xl gap-2.5">
			{features.map((feature) => (
				<div
					key={feature.title}
					className="flex max-w-xl gap-4 rounded-xl bg-card/65 p-3 backdrop-blur-md"
				>
					<div className="flex size-12 shrink-0 items-center justify-center rounded-xl bg-primary-soft text-primary">
						<Icon name={feature.icon} className="size-6" />
					</div>
					<div className="min-w-0 pt-0.5">
						<div className="font-semibold text-foreground">{feature.title}</div>
						<p className="mt-1 text-sm leading-5 text-muted-foreground">
							{feature.description}
						</p>
					</div>
				</div>
			))}
		</div>
	);
}
