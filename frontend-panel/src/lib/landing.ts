/**
 * Leaves the app for the landing-side page `path` (`/`, a texture library
 * page) with a full document navigation that replaces the current entry. The
 * landing side may be a deployment's own site (`frontend.landing_mode`), so
 * what it serves there must be fetched from the server rather than rendered
 * by this router.
 */
export function goToLandingPage(path: string) {
	window.location.replace(path);
}
