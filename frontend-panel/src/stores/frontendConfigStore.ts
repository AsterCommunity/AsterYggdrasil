import { create } from "zustand";
import {
	type AppliedBranding,
	applyBranding,
	DEFAULT_BRANDING,
	resolveBranding,
} from "@/lib/branding";
import { logger } from "@/lib/logger";
import { ResourceCache } from "@/lib/resourceCache";
import {
	readStorageItem,
	removeStorageItem,
	STORAGE_KEYS,
	writeJsonStorageItem,
} from "@/lib/storage";
import { setCsrfCookieName } from "@/services/csrf";
import { frontendConfigService } from "@/services/frontendConfigService";
import type {
	PublicBranding,
	PublicCaptchaConfig,
	PublicFrontendConfig,
	PublicTextureLibraryConfig,
	PublicYggdrasilConfig,
} from "@/types/api";

const FRONTEND_CONFIG_REVALIDATE_INTERVAL_MS = 30_000;
const DEFAULT_CAPTCHA_CONFIG: PublicCaptchaConfig = {
	enabled: false,
	invitation_accept_required: false,
	login_required: false,
	register_activation_resend_required: false,
	register_required: false,
};
const DEFAULT_TEXTURE_LIBRARY_CONFIG: PublicTextureLibraryConfig = {
	enabled: true,
	review_required: true,
};

interface CachedFrontendConfigPayload {
	config: PublicFrontendConfig;
	cachedAt?: number;
}

interface FrontendConfigState {
	allowUserRegistration: boolean;
	/** Whether mail delivery (SMTP host and from address) is configured. */
	mailConfigured: boolean;
	/** Whether mail-only entry points (reset by mail, email change) are offered. */
	mailLinksAvailable: boolean;
	passkeyLoginEnabled: boolean;
	branding: AppliedBranding;
	captcha: PublicCaptchaConfig;
	config: PublicFrontendConfig | null;
	isLoaded: boolean;
	textureLibrary: PublicTextureLibraryConfig;
	yggdrasil: PublicYggdrasilConfig | null;
	invalidate: () => void;
	load: (options?: { force?: boolean }) => Promise<void>;
}

const frontendConfigCache = new ResourceCache<PublicFrontendConfig>({
	maxEntries: 1,
	ttlMs: FRONTEND_CONFIG_REVALIDATE_INTERVAL_MS,
});
let lastRevalidationAttemptAt = 0;

function isRecord(value: unknown): value is Record<string, unknown> {
	return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isStringArray(value: unknown): value is string[] {
	return (
		Array.isArray(value) && value.every((item) => typeof item === "string")
	);
}

function publicPasskeyLoginEnabled(branding: PublicBranding | null): boolean {
	if (!branding || !isRecord(branding)) return true;
	return branding.passkey_login_enabled !== false;
}

/** Unknown (an older cached payload) offers the mail entry points, as before. */
function publicMailLinksAvailable(branding: PublicBranding | null): boolean {
	if (!branding || !isRecord(branding)) return true;
	return branding.mail_links_available !== false;
}

/** Unknown (an older cached payload) treats mail delivery as configured, as before. */
function publicMailConfigured(branding: PublicBranding | null): boolean {
	if (!branding || !isRecord(branding)) return true;
	return branding.mail_configured !== false;
}

function isPublicBranding(value: unknown): value is PublicBranding {
	return (
		isRecord(value) &&
		typeof value.allow_user_registration === "boolean" &&
		(value.passkey_login_enabled === undefined ||
			typeof value.passkey_login_enabled === "boolean") &&
		(value.mail_links_available === undefined ||
			typeof value.mail_links_available === "boolean") &&
		(value.mail_configured === undefined ||
			typeof value.mail_configured === "boolean") &&
		typeof value.description === "string" &&
		typeof value.favicon_url === "string" &&
		isStringArray(value.site_urls) &&
		typeof value.title === "string" &&
		typeof value.wordmark_dark_url === "string" &&
		typeof value.wordmark_light_url === "string"
	);
}

function isPublicYggdrasilConfig(
	value: unknown,
): value is PublicYggdrasilConfig {
	return (
		isRecord(value) &&
		typeof value.allow_cape_upload === "boolean" &&
		typeof value.allow_profile_name_login === "boolean" &&
		typeof value.allow_skin_upload === "boolean" &&
		typeof value.max_texture_pixels === "number" &&
		Number.isFinite(value.max_texture_pixels) &&
		value.max_texture_pixels > 0 &&
		typeof value.max_texture_upload_bytes === "number" &&
		Number.isFinite(value.max_texture_upload_bytes) &&
		value.max_texture_upload_bytes > 0 &&
		isStringArray(value.public_base_urls) &&
		typeof value.server_name === "string" &&
		isStringArray(value.skin_domains)
	);
}

function isPublicCaptchaConfig(value: unknown): value is PublicCaptchaConfig {
	return (
		isRecord(value) &&
		typeof value.enabled === "boolean" &&
		typeof value.login_required === "boolean" &&
		typeof value.register_required === "boolean" &&
		typeof value.invitation_accept_required === "boolean" &&
		typeof value.register_activation_resend_required === "boolean"
	);
}

function isPublicTextureLibraryConfig(
	value: unknown,
): value is PublicTextureLibraryConfig {
	return (
		isRecord(value) &&
		typeof value.enabled === "boolean" &&
		typeof value.review_required === "boolean"
	);
}

function isFrontendConfig(value: unknown): value is PublicFrontendConfig {
	return (
		isRecord(value) &&
		typeof value.version === "number" &&
		Number.isFinite(value.version) &&
		typeof value.csrf_cookie_name === "string" &&
		isPublicBranding(value.branding) &&
		(value.captcha === undefined || isPublicCaptchaConfig(value.captcha)) &&
		(value.texture_library === undefined ||
			isPublicTextureLibraryConfig(value.texture_library)) &&
		isPublicYggdrasilConfig(value.yggdrasil)
	);
}

function normalizeFrontendConfig(
	config: PublicFrontendConfig,
): PublicFrontendConfig {
	return {
		...config,
		captcha: isPublicCaptchaConfig(config.captcha)
			? config.captcha
			: DEFAULT_CAPTCHA_CONFIG,
		texture_library: isPublicTextureLibraryConfig(config.texture_library)
			? config.texture_library
			: DEFAULT_TEXTURE_LIBRARY_CONFIG,
	};
}

function readCachedFrontendConfig(): CachedFrontendConfigPayload | null {
	try {
		const raw = readStorageItem("local", STORAGE_KEYS.cachedFrontendConfig);
		if (!raw) return null;

		const parsed = JSON.parse(raw) as CachedFrontendConfigPayload | null;
		if (!isRecord(parsed) || !isFrontendConfig(parsed.config)) {
			removeStorageItem("local", STORAGE_KEYS.cachedFrontendConfig);
			return null;
		}

		return {
			config: normalizeFrontendConfig(parsed.config),
			cachedAt:
				typeof parsed.cachedAt === "number" && Number.isFinite(parsed.cachedAt)
					? parsed.cachedAt
					: 0,
		};
	} catch {
		removeStorageItem("local", STORAGE_KEYS.cachedFrontendConfig);
		return null;
	}
}

function writeCachedFrontendConfig(config: PublicFrontendConfig) {
	writeJsonStorageItem("local", STORAGE_KEYS.cachedFrontendConfig, {
		config,
		cachedAt: Date.now(),
	} satisfies CachedFrontendConfigPayload);
}

function clearCachedFrontendConfig() {
	removeStorageItem("local", STORAGE_KEYS.cachedFrontendConfig);
}

function applyFrontendConfig(config: PublicFrontendConfig) {
	const normalizedConfig = normalizeFrontendConfig(config);
	setCsrfCookieName(normalizedConfig.csrf_cookie_name);
	const branding = resolveBranding(normalizedConfig.branding);
	applyBranding(branding);
	return {
		allowUserRegistration: normalizedConfig.branding.allow_user_registration,
		mailConfigured: publicMailConfigured(normalizedConfig.branding),
		mailLinksAvailable: publicMailLinksAvailable(normalizedConfig.branding),
		passkeyLoginEnabled: publicPasskeyLoginEnabled(normalizedConfig.branding),
		branding,
		captcha: normalizedConfig.captcha,
		config: normalizedConfig,
		isLoaded: true,
		textureLibrary: normalizedConfig.texture_library,
		yggdrasil: normalizedConfig.yggdrasil,
	};
}

function fallbackState() {
	applyBranding(DEFAULT_BRANDING);
	return {
		allowUserRegistration: true,
		mailConfigured: true,
		mailLinksAvailable: true,
		passkeyLoginEnabled: true,
		branding: DEFAULT_BRANDING,
		captcha: DEFAULT_CAPTCHA_CONFIG,
		config: null,
		isLoaded: true,
		textureLibrary: DEFAULT_TEXTURE_LIBRARY_CONFIG,
		yggdrasil: null,
	};
}

function shouldSkipRevalidation(force: boolean, isLoaded: boolean) {
	if (force || !isLoaded) return false;
	return (
		Date.now() - lastRevalidationAttemptAt <
		FRONTEND_CONFIG_REVALIDATE_INTERVAL_MS
	);
}

const initialCachedPayload = readCachedFrontendConfig();
const initialCachedConfig = initialCachedPayload?.config ?? null;
setCsrfCookieName(initialCachedConfig?.csrf_cookie_name ?? null);
const initialBranding = resolveBranding(initialCachedConfig?.branding ?? null);

export const useFrontendConfigStore = create<FrontendConfigState>(
	(set, get) => ({
		allowUserRegistration:
			initialCachedConfig?.branding.allow_user_registration ?? true,
		mailConfigured: publicMailConfigured(initialCachedConfig?.branding ?? null),
		mailLinksAvailable: publicMailLinksAvailable(
			initialCachedConfig?.branding ?? null,
		),
		passkeyLoginEnabled: publicPasskeyLoginEnabled(
			initialCachedConfig?.branding ?? null,
		),
		branding: initialBranding,
		captcha: initialCachedConfig?.captcha ?? DEFAULT_CAPTCHA_CONFIG,
		config: initialCachedConfig,
		isLoaded: initialCachedConfig !== null,
		textureLibrary:
			initialCachedConfig?.texture_library ?? DEFAULT_TEXTURE_LIBRARY_CONFIG,
		yggdrasil: initialCachedConfig?.yggdrasil ?? null,

		invalidate: () => {
			frontendConfigCache.invalidate("current");
			clearCachedFrontendConfig();
			lastRevalidationAttemptAt = 0;
			set({
				allowUserRegistration: true,
				mailConfigured: true,
				mailLinksAvailable: true,
				passkeyLoginEnabled: true,
				branding: DEFAULT_BRANDING,
				captcha: DEFAULT_CAPTCHA_CONFIG,
				config: null,
				isLoaded: false,
				textureLibrary: DEFAULT_TEXTURE_LIBRARY_CONFIG,
				yggdrasil: null,
			});
		},

		load: async ({ force = false } = {}) => {
			if (shouldSkipRevalidation(force, get().isLoaded)) return;
			lastRevalidationAttemptAt = Date.now();
			try {
				const config = await frontendConfigCache.load(
					"current",
					(signal) => frontendConfigService.get(signal),
					{ force },
				);
				if (!isFrontendConfig(config)) {
					throw new Error("invalid frontend config response");
				}
				writeCachedFrontendConfig(config);
				set(applyFrontendConfig(config));
			} catch (error) {
				frontendConfigCache.invalidate("current");
				logger.warn(
					"frontend config bootstrap failed, using cached/defaults",
					error,
				);
				if (get().isLoaded) return;
				set(fallbackState());
			}
		},
	}),
);

export function initFrontendConfigRuntime() {
	if (typeof window === "undefined") return;
	applyBranding(initialBranding);
}
