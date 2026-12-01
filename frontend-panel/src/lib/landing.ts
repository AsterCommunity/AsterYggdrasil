import { publicPaths } from "@/router/routePaths";

/**
 * Leaves the app for the landing page with a full document navigation. The
 * landing side may be a deployment's own site (`frontend.landing_mode`), so
 * `/` must be fetched from the server rather than rendered by this router.
 */
export function goToLanding() {
	window.location.assign(publicPaths.home);
}
