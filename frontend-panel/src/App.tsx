import type { CSSProperties } from "react";
import { useEffect, useSyncExternalStore } from "react";
import { RouterProvider } from "react-router-dom";
import { Toaster } from "sonner";
import { usePwaUpdate } from "@/hooks/usePwaUpdate";
import { i18next, scheduleLocaleWarmup } from "@/i18n";
import { router } from "@/router";
import { isAppPath } from "@/router/routePaths";
import { useAuthStore } from "@/stores/authStore";
import {
	initFrontendConfigRuntime,
	useFrontendConfigStore,
} from "@/stores/frontendConfigStore";
import { useInitStatusStore } from "@/stores/initStatusStore";
import { initThemeRuntime } from "@/stores/themeStore";

initThemeRuntime();
initFrontendConfigRuntime();
void useFrontendConfigStore.getState().load();
scheduleLocaleWarmup();
// Boot the two independent session probes in parallel with the first route
// render instead of letting the gate cascade serialize them.
void useInitStatusStore.getState().check();
void useAuthStore.getState().bootstrap();

const toasterStyle = {
	zIndex: "var(--z-toast)",
	"--normal-bg": "color-mix(in oklch, var(--card) 96%, var(--background))",
	"--normal-border":
		"color-mix(in oklch, var(--border) 86%, var(--foreground))",
	"--normal-text": "var(--foreground)",
	"--toast-success": "oklch(0.7 0.16 158)",
	"--toast-info": "var(--primary)",
	"--toast-warning": "var(--chart-3)",
	"--toast-error": "var(--destructive)",
} satisfies CSSProperties & Record<`--${string}`, string>;

function subscribeToRouterPathname(onStoreChange: () => void) {
	return router.subscribe(onStoreChange);
}

function getRouterPathname() {
	return router.state.location.pathname;
}

/**
 * The service worker owns `/app/` only. The built-in landing pages render
 * from the same bundle outside that scope, where a waiting worker can never
 * take control this page or reload it, so the prompt must not mount there.
 */
function PwaUpdatePrompt() {
	usePwaUpdate();
	return null;
}

function App() {
	const pathname = useSyncExternalStore(
		subscribeToRouterPathname,
		getRouterPathname,
		getRouterPathname,
	);
	const inAppScope = isAppPath(pathname);
	const checking = useAuthStore((state) => state.checking);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const role = useAuthStore((state) => state.user?.role);

	useEffect(() => {
		if (checking || !isAuthenticated) return;

		void import("@/lib/pwaWarmup").then(({ warmupRouteChunks }) => {
			warmupRouteChunks(role === "admin" ? "admin" : "user");
		});
	}, [checking, isAuthenticated, role]);

	return (
		<>
			<RouterProvider router={router} />
			{inAppScope ? <PwaUpdatePrompt /> : null}
			<Toaster
				position="bottom-right"
				closeButton
				dir={i18next.dir()}
				offset={18}
				mobileOffset={12}
				swipeDirections={["right"]}
				style={toasterStyle}
				toastOptions={{
					duration: 4200,
				}}
			/>
		</>
	);
}

export default App;
