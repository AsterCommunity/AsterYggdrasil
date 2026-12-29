import { cn } from "@/lib/utils";

export function PasswordStrengthMeter({
	label,
	value,
	score,
}: {
	label: string;
	value: string;
	score: number;
}) {
	const toneClass =
		score >= 4 ? "bg-success" : score >= 2 ? "bg-warning" : "bg-destructive";
	const valueClass =
		score >= 4
			? "text-success"
			: score >= 2
				? "text-warning"
				: "text-destructive";

	return (
		<div className="grid gap-2">
			<div className="flex items-center justify-between text-xs font-medium text-muted-foreground">
				<span>{label}</span>
				<span className={cn(valueClass)}>{value}</span>
			</div>
			<div className="grid h-2 grid-cols-4 gap-1 overflow-hidden rounded-full bg-secondary">
				{[1, 2, 3, 4].map((segment) => (
					<span
						key={segment}
						className={cn(
							"rounded-full transition-colors duration-200",
							segment <= score ? toneClass : "bg-muted-foreground/20",
						)}
					/>
				))}
			</div>
		</div>
	);
}
