import type { AppliedBranding } from "@/lib/branding";
import { useThemeStore } from "@/stores/themeStore";

type BrandMarkProps = {
	branding: AppliedBranding;
	className?: string;
	wordmarkClassName?: string;
};

export function BrandMark({
	branding,
	className,
	wordmarkClassName,
}: BrandMarkProps) {
	const resolvedTheme = useThemeStore((state) => state.resolvedTheme);
	const wordmarkUrl =
		resolvedTheme === "dark"
			? branding.wordmarkLightUrl || branding.wordmarkDarkUrl
			: branding.wordmarkDarkUrl || branding.wordmarkLightUrl;

	if (wordmarkUrl) {
		return (
			<img
				src={wordmarkUrl}
				alt={branding.title}
				className={wordmarkClassName ?? "h-9 max-w-44 object-contain"}
			/>
		);
	}

	return (
		<img
			src={`${import.meta.env.BASE_URL}favicon.svg`}
			alt={branding.title}
			className={className ?? "size-10 shrink-0 object-contain"}
		/>
	);
}
