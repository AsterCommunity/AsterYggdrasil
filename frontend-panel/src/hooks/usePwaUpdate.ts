import { useRegisterSW } from "virtual:pwa-register/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { logger } from "@/lib/logger";

const PWA_UPDATE_TOAST_ID = "pwa-update-available";

function logPwaUpdate(message: string, extra?: unknown) {
	if (extra === undefined) {
		logger.debug(`[pwa-update] ${message}`);
		return;
	}
	logger.debug(`[pwa-update] ${message}`, extra);
}

function requestServiceWorkerUpdate(
	registration: ServiceWorkerRegistration,
	reason: string,
) {
	logPwaUpdate("update check", reason);
	void registration.update().catch((error: unknown) => {
		logPwaUpdate("update check failed", error);
	});
}

/**
 * Reloads once the waiting worker has finished activating. Workbox only
 * reloads on its `controlling` event for pages it controlled when it
 * registered; a page loaded before the worker took over (a first visit, or
 * an app route opened client-side from the landing page) would otherwise
 * dismiss the prompt without ever applying the update.
 */
export function reloadAfterUpdateActivation(
	waiting: ServiceWorker | null,
	reload: () => void,
) {
	if (!waiting) {
		reload();
		return;
	}
	const reloadWhenSettled = () => {
		if (waiting.state !== "activated" && waiting.state !== "redundant") {
			return;
		}
		waiting.removeEventListener("statechange", reloadWhenSettled);
		reload();
	};
	waiting.addEventListener("statechange", reloadWhenSettled);
	reloadWhenSettled();
}

/**
 * Applies the waiting worker update and reloads the page once that worker has
 * activated, regardless of whether the page was controlled when the service
 * worker registered. Workbox's own `controlling` reload is skipped in several
 * real cases (registration before takeover, a stale Workbox waiting handle),
 * which left the refresh action looking like a no-op.
 */
export async function applyPwaUpdate(
	waiting: ServiceWorker | null,
	updateServiceWorker: (reloadPage?: boolean) => Promise<void>,
	reload: () => void,
	reloadImmediately = false,
) {
	if (!waiting) {
		try {
			await updateServiceWorker(true);
		} catch (error) {
			logPwaUpdate("apply update failed", error);
		}
		reload();
		return;
	}
	if (waiting.state === "activated" || waiting.state === "redundant") {
		reload();
		return;
	}

	let reloaded = false;
	let fallbackTimer: ReturnType<typeof setTimeout> | null = null;
	const finish = () => {
		if (reloaded) return;
		reloaded = true;
		waiting.removeEventListener("statechange", onStateChange);
		if (fallbackTimer !== null) clearTimeout(fallbackTimer);
		reload();
	};
	const onStateChange = () => {
		if (waiting.state === "activated" || waiting.state === "redundant") {
			finish();
		}
	};
	// Attach the activation listener before skipWaiting runs so an immediate
	// activation cannot race past the reload.
	waiting.addEventListener("statechange", onStateChange);
	if (reloadImmediately) {
		// Pages outside the worker scope (`/`, `/textures`) are never controlled
		// by it. Wait for the uploaded worker to settle, but never leave the
		// click as a silent no-op if the browser delays the state event.
		fallbackTimer = setTimeout(finish, 2500);
	}
	try {
		await updateServiceWorker(true);
	} catch (error) {
		logPwaUpdate("apply update failed", error);
	}
	// Workbox only messages the waiting worker it remembers registering. If its
	// handle is missing or stale the captured waiting worker never activates, so
	// message it directly as the single source of truth for this update.
	if (
		waiting.state === "installed" &&
		typeof waiting.postMessage === "function"
	) {
		waiting.postMessage({ type: "SKIP_WAITING" });
	}
	onStateChange();
}

async function resolveWaitingWorker(
	registration: ServiceWorkerRegistration | null,
) {
	const waiting = registration?.waiting;
	if (waiting) return waiting;
	if (!("serviceWorker" in navigator)) return null;
	try {
		const current = await navigator.serviceWorker.getRegistration(
			registration?.scope ?? "/app/",
		);
		return current?.waiting ?? null;
	} catch {
		return null;
	}
}

export function usePwaUpdate() {
	const { t } = useTranslation();
	const [registration, setRegistration] =
		useState<ServiceWorkerRegistration | null>(null);
	const reloadRequested = useRef(false);
	const reloadOnce = useCallback(() => {
		if (reloadRequested.current) return;
		reloadRequested.current = true;
		logPwaUpdate("reloading page");
		window.location.reload();
	}, []);
	const {
		needRefresh: [needRefresh],
		offlineReady: [offlineReady],
		updateServiceWorker,
	} = useRegisterSW({
		onNeedReload: reloadOnce,
		onRegistered(registration) {
			logPwaUpdate("registered", {
				active: registration?.active?.scriptURL,
				installing: registration?.installing?.scriptURL,
				scope: registration?.scope,
				waiting: registration?.waiting?.scriptURL,
			});

			if (!registration) return;
			setRegistration(registration);
		},
		onRegisterError(error) {
			logPwaUpdate("register error", error);
		},
	});

	useEffect(() => {
		if (!registration) return;

		requestServiceWorkerUpdate(registration, "registered");

		const interval = window.setInterval(
			() => {
				requestServiceWorkerUpdate(registration, "interval");
			},
			60 * 60 * 1000,
		);

		const handleVisibilityChange = () => {
			if (document.visibilityState !== "visible") return;
			requestServiceWorkerUpdate(registration, "visibility");
		};

		document.addEventListener("visibilitychange", handleVisibilityChange);

		return () => {
			window.clearInterval(interval);
			document.removeEventListener("visibilitychange", handleVisibilityChange);
		};
	}, [registration]);

	useEffect(() => {
		logPwaUpdate("needRefresh changed", needRefresh);
	}, [needRefresh]);

	useEffect(() => {
		logPwaUpdate("offlineReady changed", offlineReady);
	}, [offlineReady]);

	const applyUpdate = useCallback(() => {
		logPwaUpdate("apply update clicked");
		// Capture the waiting worker before skipWaiting runs: it is the one
		// whose activation the reload waits for.
		const reloadImmediately =
			"serviceWorker" in navigator && !navigator.serviceWorker.controller;
		void resolveWaitingWorker(registration).then((waiting) =>
			applyPwaUpdate(
				waiting,
				updateServiceWorker,
				reloadOnce,
				reloadImmediately,
			),
		);
	}, [registration, updateServiceWorker, reloadOnce]);

	useEffect(() => {
		if (!needRefresh) return;

		// A stable id updates the same toast: translation lookups change
		// identity whenever a locale chunk is merged, which must not stack
		// duplicate prompts.
		toast.info(t("pwa.updateAvailable"), {
			id: PWA_UPDATE_TOAST_ID,
			action: {
				label: t("pwa.refresh"),
				onClick: applyUpdate,
			},
			duration: Number.POSITIVE_INFINITY,
		});
	}, [applyUpdate, needRefresh, t]);

	useEffect(
		() => () => {
			toast.dismiss(PWA_UPDATE_TOAST_ID);
		},
		[],
	);
}
