import type { NavigateFunction } from "react-router-dom";
import { goToLandingPage } from "@/lib/landing";
import { isTextureLibraryPath, safeReturnTo } from "@/router/routePaths";

/**
 * The one way out of a sign-in to its return target `value`, checked by
 * `safeReturnTo`. An app path goes through the app's router; a texture
 * library path is a landing-side page, so it gets a full document load and
 * the server decides it by the landing mode (only the built-in landing
 * renders the library). Both replace the sign-in page in the history.
 */
export function leaveForReturnTarget(
	navigate: NavigateFunction,
	value: string | null | undefined,
) {
	const target = safeReturnTo(value);
	if (isTextureLibraryPath(target)) {
		goToLandingPage(target);
		return;
	}
	navigate(target, { replace: true });
}
