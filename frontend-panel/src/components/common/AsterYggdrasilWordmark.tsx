import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";
import { useThemeStore } from "@/stores/themeStore";

type SurfaceTheme = "light" | "dark";

const DEFAULT_WORDMARK_DARK_URL =
	"/static/asteryggdrasil/asteryggdrasil-dark.svg";
const DEFAULT_WORDMARK_LIGHT_URL =
	"/static/asteryggdrasil/asteryggdrasil-light.svg";

type AsterYggdrasilWordmarkProps = Omit<ComponentProps<"img">, "src"> & {
	surfaceTheme?: SurfaceTheme;
};

/**
 * Theme-aware brand wordmark, mirroring AsterDrive's AsterDriveWordmark.
 * `wordmarkDarkUrl` is the dark-ink mark for light surfaces and
 * `wordmarkLightUrl` is the light-ink mark for dark surfaces.
 */
export function AsterYggdrasilWordmark({
	alt,
	className,
	draggable = false,
	surfaceTheme,
	...props
}: AsterYggdrasilWordmarkProps) {
	const wordmarkDarkUrl = useFrontendConfigStore(
		(state) => state.branding.wordmarkDarkUrl,
	);
	const wordmarkLightUrl = useFrontendConfigStore(
		(state) => state.branding.wordmarkLightUrl,
	);
	const resolvedTheme = useThemeStore((state) => state.resolvedTheme);
	const effectiveTheme = surfaceTheme ?? resolvedTheme;
	const darkInkUrl = wordmarkDarkUrl || DEFAULT_WORDMARK_DARK_URL;
	const lightInkUrl = wordmarkLightUrl || DEFAULT_WORDMARK_LIGHT_URL;

	return (
		<img
			src={effectiveTheme === "dark" ? lightInkUrl : darkInkUrl}
			alt={alt}
			draggable={draggable}
			className={cn("block h-auto w-auto", className)}
			{...props}
		/>
	);
}
