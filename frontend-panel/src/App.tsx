import type { CSSProperties } from "react";
import { useEffect } from "react";
import { RouterProvider } from "react-router-dom";
import { Toaster } from "sonner";
import { usePwaUpdate } from "@/hooks/usePwaUpdate";
import { i18next, scheduleLocaleWarmup } from "@/i18n";
import { shouldSkipInitialAuthCheck } from "@/lib/startupRoutes";
import { router } from "@/router";
import { useAuthStore } from "@/stores/authStore";

function loadPublicConfig() {
	void import("@/stores/frontendConfigStore").then(
		({ initFrontendConfigRuntime, useFrontendConfigStore }) => {
			initFrontendConfigRuntime();
			void useFrontendConfigStore.getState().load();
		},
	);
}

function initTheme() {
	void import("@/stores/themeStore").then(({ initThemeRuntime }) => {
		initThemeRuntime();
	});
}

function checkInitStatus() {
	void import("@/stores/initStatusStore").then(({ useInitStatusStore }) => {
		void useInitStatusStore.getState().check();
	});
}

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

/**
 * The service worker owns `/app/` only, but it is registered from every page
 * rendered by this bundle (including the built-in landing pages at `/` and
 * `/textures`) just like Drive registers from its root App. Otherwise visitors
 * who land on `/` never install the worker until they enter an `/app` route.
 */
function PwaUpdatePrompt() {
	usePwaUpdate();
	return null;
}

function App() {
	const checking = useAuthStore((state) => state.checking);
	const isAuthenticated = useAuthStore((state) => state.isAuthenticated);
	const role = useAuthStore((state) => state.user?.role);

	useEffect(() => {
		const skipAuthCheck = shouldSkipInitialAuthCheck(window.location.pathname);
		loadPublicConfig();
		initTheme();
		checkInitStatus();
		scheduleLocaleWarmup();
		if (!skipAuthCheck) {
			void useAuthStore.getState().bootstrap();
		}
	}, []);

	useEffect(() => {
		if (checking || !isAuthenticated) return;

		void import("@/lib/pwaWarmup").then(({ warmupRouteChunks }) => {
			warmupRouteChunks(role === "admin" ? "admin" : "user");
		});
	}, [checking, isAuthenticated, role]);

	return (
		<>
			<RouterProvider router={router} />
			<PwaUpdatePrompt />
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
