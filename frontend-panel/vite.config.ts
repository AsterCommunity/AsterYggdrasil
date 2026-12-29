import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { VitePWA } from "vite-plugin-pwa";

function getNodeModuleInfo(id: string) {
	const normalizedId = id.replaceAll("\\", "/");
	const nodeModulesSegment = "/node_modules/";
	const nodeModulesIndex = normalizedId.lastIndexOf(nodeModulesSegment);

	if (nodeModulesIndex === -1) return null;

	const modulePath = normalizedId.slice(
		nodeModulesIndex + nodeModulesSegment.length,
	);
	const [scopeOrName, maybeName, ...rest] = modulePath.split("/");

	if (!scopeOrName) return null;
	if (scopeOrName.startsWith("@")) {
		if (!maybeName) return null;
		return {
			packageName: `${scopeOrName}/${maybeName}`,
			subPath: rest.join("/"),
		};
	}

	return {
		packageName: scopeOrName,
		subPath: [maybeName, ...rest].filter(Boolean).join("/"),
	};
}

const BASE_UI_FORM_MODULES = new Set([
	"button",
	"checkbox",
	"checkbox-group",
	"field",
	"fieldset",
	"form",
	"input",
	"number-field",
	"radio",
	"radio-group",
	"toggle",
	"toggle-group",
]);

const BASE_UI_OVERLAY_MODULES = new Set([
	"alert-dialog",
	"autocomplete",
	"combobox",
	"context-menu",
	"dialog",
	"drawer",
	"floating-ui-react",
	"menu",
	"menubar",
	"popover",
	"preview-card",
	"select",
	"toast",
	"tooltip",
]);

const BASE_UI_CONTROL_MODULES = new Set([
	"accordion",
	"avatar",
	"collapsible",
	"composite",
	"meter",
	"navigation-menu",
	"progress",
	"scroll-area",
	"separator",
	"slider",
	"switch",
	"tabs",
	"toolbar",
]);

const STARTUP_FORBIDDEN_PRECACHE_GLOBS = [
	"assets/**/*Admin*",
	"assets/**/*admin*",
	"assets/**/*MinecraftPreview*",
	"assets/**/*RechartsTrendPlot*",
	"assets/**/*TextureWardrobe*",
	"assets/**/*preview-data*",
	"assets/**/*pwaWarmup*",
];

/**
 * The production server serves the built-in landing pages (`/` and
 * `/textures/...`) from the same index.html as the app. The dev server only
 * mounts that document under the `/app/` base, so rewrite those landing
 * navigations to the app HTML while leaving the browser URL untouched for the
 * router. Only active for `vite serve`.
 */
function devLandingRoutes(): Plugin {
	return {
		name: "dev-landing-routes",
		apply: "serve",
		configureServer(server) {
			server.middlewares.use((req, _res, next) => {
				if (!req.url || (req.method !== "GET" && req.method !== "HEAD")) {
					next();
					return;
				}
				const url = new URL(req.url, "http://127.0.0.1");
				if (/^\/(?:textures?(?:\/.*)?|tos|privacy)?$/.test(url.pathname)) {
					req.url = `/app/index.html${url.search}`;
				} else if (url.pathname.startsWith("/static/")) {
					req.url = `/app${url.pathname}${url.search}`;
				}
				next();
			});
		},
	};
}

export default defineConfig(({ command }) => {
	const isDevServer = command === "serve";
	const rootReactPath = path.resolve(
		import.meta.dirname,
		"./node_modules/react",
	);
	const rootReactDomPath = path.resolve(
		import.meta.dirname,
		"./node_modules/react-dom",
	);

	return {
		plugins: [
			react(),
			tailwindcss(),
			devLandingRoutes(),
			VitePWA({
				// Prompt mode keeps a new service worker in `waiting` until the user
				// confirms the refresh in the update toast (usePwaUpdate), mirroring
				// AsterDrive: open tabs never get their precache swapped underneath
				// them, so lazy chunks referencing old hashed assets keep working.
				registerType: "prompt",
				includeAssets: ["favicon.svg"],
				// The app owns only `/app/`; the landing page and the backend live
				// outside this scope, so the worker never intercepts them.
				scope: "/app/",
				devOptions: {
					enabled: true,
					navigateFallbackAllowlist: [/^\/app\/?$/],
				},
				manifest: {
					name: "AsterYggdrasil",
					short_name: "AsterYggdrasil",
					description:
						"Self-hosted Minecraft skin site and Yggdrasil authentication server.",
					theme_color: "#0F172A",
					background_color: "#ffffff",
					display: "standalone",
					scope: "/app/",
					start_url: "/app/",
					icons: [
						{
							src: "/favicon.svg",
							sizes: "any",
							type: "image/svg+xml",
							purpose: "any",
						},
						{
							src: "/favicon.svg",
							sizes: "any",
							type: "image/svg+xml",
							purpose: "maskable",
						},
					],
				},
				workbox: {
					globPatterns: isDevServer
						? []
						: ["index.html", "assets/**/*.{js,css,mjs,woff2}"],
					globIgnores: isDevServer ? [] : STARTUP_FORBIDDEN_PRECACHE_GLOBS,
					navigateFallback: "/app/index.html",
					navigateFallbackAllowlist: [/^\/app(\/|$)/],
					// Missing hashed assets and PWA files must keep the server's 404
					// instead of turning into the app shell.
					navigateFallbackDenylist: [
						/^\/api\//,
						/^\/health\//,
						/^\/app\/assets\//,
						// Workbox matches pathname + search, so allow a query string.
						/^\/app\/(?:sw\.js|registerSW\.js|manifest\.webmanifest|workbox-[^/?]*)(?:\?|$)/,
					],
					runtimeCaching: [
						{
							urlPattern: ({ request, url }) =>
								url.pathname.startsWith("/app/assets/") &&
								(request.destination === "script" ||
									request.destination === "style" ||
									request.destination === "font" ||
									request.destination === "worker"),
							handler: "CacheFirst",
							options: {
								// Distinct from the legacy root worker's "asset-chunks",
								// which the retiring `/sw.js` deletes.
								cacheName: "app-asset-chunks",
								expiration: {
									maxEntries: 128,
									maxAgeSeconds: 60 * 60 * 24 * 30,
								},
							},
						},
					],
				},
			}),
		],
		base: "/app/",
		resolve: {
			alias: [
				{ find: "@", replacement: path.resolve(import.meta.dirname, "./src") },
				{
					find: "react/jsx-dev-runtime",
					replacement: path.resolve(rootReactPath, "./jsx-dev-runtime.js"),
				},
				{
					find: "react/jsx-runtime",
					replacement: path.resolve(rootReactPath, "./jsx-runtime.js"),
				},
				{ find: "react-dom", replacement: rootReactDomPath },
				{ find: "react", replacement: rootReactPath },
			],
			dedupe: ["react", "react-dom"],
		},
		server: {
			proxy: {
				"/api": {
					target: "http://127.0.0.1:3300",
					changeOrigin: false,
				},
				"/health": {
					target: "http://127.0.0.1:3300",
					changeOrigin: false,
				},
			},
		},
		build: {
			target: "esnext",
			outDir: "dist",
			emptyOutDir: true,
			// Startup pays for the entry + initial locale chunks only; injecting
			// modulepreload links for every static entry dependency races the
			// service worker's precache install on first visit (mirrors AsterDrive).
			modulePreload: false,
			chunkSizeWarningLimit: 560,
			rollupOptions: {
				output: {
					manualChunks(id) {
						const moduleInfo = getNodeModuleInfo(id);
						if (!moduleInfo) return;

						const { packageName, subPath } = moduleInfo;
						const baseUiModule = subPath.split("/")[0];

						if (
							packageName === "react" ||
							packageName === "react-dom" ||
							packageName === "scheduler"
						) {
							return "vendor-react";
						}

						if (
							packageName === "react-router" ||
							packageName === "react-router-dom"
						) {
							return "vendor-router";
						}

						if (packageName === "@base-ui/react") {
							if (BASE_UI_FORM_MODULES.has(baseUiModule)) {
								return "vendor-ui-forms";
							}
							if (BASE_UI_OVERLAY_MODULES.has(baseUiModule)) {
								return "vendor-ui-overlays";
							}
							if (BASE_UI_CONTROL_MODULES.has(baseUiModule)) {
								return "vendor-ui-controls";
							}
							return "vendor-ui-base";
						}

						if (packageName === "@floating-ui/react-dom") {
							return "vendor-ui-overlays";
						}

						if (packageName === "i18next" || packageName === "react-i18next") {
							return "vendor-i18n";
						}

						if (packageName === "react-icons") {
							return "vendor-react-icons";
						}
					},
				},
			},
		},
		test: {
			include: ["src/**/*.test.ts", "src/**/*.test.tsx"],
			exclude: ["e2e/**", "node_modules/**", "dist/**"],
			environment: "jsdom",
			setupFiles: "./src/test/setup.ts",
			restoreMocks: true,
			coverage: {
				provider: "v8",
				include: ["src/**/*.{ts,tsx}"],
				exclude: [
					"src/**/*.test.{ts,tsx}",
					"src/test/**",
					"src/services/api.generated.ts",
					"src/types/**/*.d.ts",
				],
				// Floor slightly below the current numbers (lines 76.6%,
				// statements 75.3% at the time of writing): deleting tests
				// must turn the coverage run red, not silently pass.
				thresholds: {
					lines: 74,
					statements: 73,
				},
				reporter: ["text", "json-summary", "lcov", "html"],
				reportsDirectory: "./coverage",
				reportOnFailure: true,
			},
		},
	};
});
