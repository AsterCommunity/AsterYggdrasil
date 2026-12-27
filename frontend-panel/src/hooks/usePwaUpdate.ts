import { useRegisterSW } from "virtual:pwa-register/react";
import { useCallback, useEffect, useState } from "react";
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
 * Applies the waiting worker update. On a controlled page workbox reloads
 * itself from the `controlling` event; on an uncontrolled page the fallback
 * finishes the reload once the waiting worker activates.
 */
export async function applyPwaUpdate(
	waiting: ServiceWorker | null,
	updateServiceWorker: (reloadPage?: boolean) => Promise<void>,
	reloadUncontrolled: (() => void) | null,
) {
	await updateServiceWorker(true);
	if (!reloadUncontrolled) return;
	reloadAfterUpdateActivation(waiting, reloadUncontrolled);
}

export function usePwaUpdate() {
	const { t } = useTranslation();
	const [registration, setRegistration] =
		useState<ServiceWorkerRegistration | null>(null);
	const {
		needRefresh: [needRefresh],
		offlineReady: [offlineReady],
		updateServiceWorker,
	} = useRegisterSW({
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
		// whose activation the uncontrolled-page fallback waits for.
		const waiting = registration?.waiting ?? null;
		const reloadUncontrolled =
			"serviceWorker" in navigator && !navigator.serviceWorker.controller
				? () => window.location.reload()
				: null;
		void applyPwaUpdate(waiting, updateServiceWorker, reloadUncontrolled);
	}, [registration, updateServiceWorker]);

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
