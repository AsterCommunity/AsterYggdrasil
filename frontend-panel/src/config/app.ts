export const config = {
	apiBaseUrl: import.meta.env.VITE_API_BASE_URL ?? "/api/v1",
	rootBaseUrl: import.meta.env.VITE_ROOT_BASE_URL ?? "",
	appName: "AsterYggdrasil",
} as const;
