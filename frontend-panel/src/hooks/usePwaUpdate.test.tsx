import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
	applyPwaUpdate,
	reloadAfterUpdateActivation,
	usePwaUpdate,
} from "@/hooks/usePwaUpdate";

type RegisterOptions = {
	onRegistered?: (registration: unknown) => void;
	onRegisterError?: (error: unknown) => void;
};

const mockState = vi.hoisted(() => ({
	needRefresh: false,
	offlineReady: false,
	updateServiceWorker: vi.fn(),
	toastInfo: vi.fn(),
	toastDismiss: vi.fn(),
	translate: vi.fn((key: string) => `translated:${key}`),
	registerOptions: null as RegisterOptions | null,
	registration: {
		scope: "/",
		active: { scriptURL: "/sw.js" },
		waiting: { scriptURL: "/sw-waiting.js" },
		installing: null,
		update: vi.fn(),
	},
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: mockState.translate,
	}),
}));

vi.mock("sonner", () => ({
	toast: {
		info: mockState.toastInfo,
		dismiss: mockState.toastDismiss,
	},
}));

vi.mock("virtual:pwa-register/react", () => ({
	useRegisterSW: (options: RegisterOptions) => {
		mockState.registerOptions = options;
		return {
			needRefresh: [mockState.needRefresh, vi.fn()],
			offlineReady: [mockState.offlineReady, vi.fn()],
			updateServiceWorker: mockState.updateServiceWorker,
		};
	},
}));

describe("usePwaUpdate", () => {
	beforeEach(() => {
		mockState.needRefresh = false;
		mockState.offlineReady = false;
		mockState.updateServiceWorker.mockReset();
		mockState.toastInfo.mockReset();
		mockState.toastDismiss.mockReset();
		mockState.translate = vi.fn((key: string) => `translated:${key}`);
		mockState.registerOptions = null;
		mockState.registration.update.mockReset();
		mockState.registration.update.mockResolvedValue(mockState.registration);
	});

	it("does not show an update toast when no refresh is pending", () => {
		renderHook(() => usePwaUpdate());

		expect(mockState.toastInfo).not.toHaveBeenCalled();
	});

	it("does not apply an update without user confirmation", async () => {
		mockState.needRefresh = true;

		renderHook(() => usePwaUpdate());

		await waitFor(() => {
			expect(mockState.toastInfo).toHaveBeenCalled();
		});

		// Prompt semantics: the toast is the only path that applies the
		// update. Reaching the toast must never auto-trigger the takeover;
		// only the toast action below calls updateServiceWorker(true).
		expect(mockState.updateServiceWorker).not.toHaveBeenCalled();
	});

	it("shows an update toast and refreshes the service worker from the action", async () => {
		mockState.needRefresh = true;

		renderHook(() => usePwaUpdate());

		await waitFor(() => {
			expect(mockState.toastInfo).toHaveBeenCalledWith(
				"translated:pwa.updateAvailable",
				expect.objectContaining({
					action: expect.objectContaining({
						label: "translated:pwa.refresh",
					}),
					duration: Number.POSITIVE_INFINITY,
					id: "pwa-update-available",
				}),
			);
		});

		const toastOptions = mockState.toastInfo.mock.calls[0]?.[1] as {
			action: { onClick: () => void };
		};
		toastOptions.action.onClick();

		await waitFor(() => {
			expect(mockState.updateServiceWorker).toHaveBeenCalledWith(true);
		});
	});

	it("keeps one toast id when the translator identity is replaced", async () => {
		mockState.needRefresh = true;

		const { rerender } = renderHook(() => usePwaUpdate());
		await waitFor(() => {
			expect(mockState.toastInfo).toHaveBeenCalledTimes(1);
		});

		// react-i18next hands out a new `t` whenever a locale bundle is
		// merged; the prompt must update the same toast instead of stacking.
		mockState.translate = vi.fn((key: string) => `zh:${key}`);
		rerender();

		await waitFor(() => {
			expect(mockState.toastInfo).toHaveBeenCalledTimes(2);
		});
		for (const call of mockState.toastInfo.mock.calls) {
			expect(call[1]).toEqual(
				expect.objectContaining({ id: "pwa-update-available" }),
			);
		}
	});

	it("dismisses the update toast when the prompt unmounts", async () => {
		mockState.needRefresh = true;

		const { unmount } = renderHook(() => usePwaUpdate());
		await waitFor(() => {
			expect(mockState.toastInfo).toHaveBeenCalled();
		});

		unmount();

		expect(mockState.toastDismiss).toHaveBeenCalledWith("pwa-update-available");
	});

	it("reloads once a waiting worker activates when the page was uncontrolled", () => {
		const reload = vi.fn();
		reloadAfterUpdateActivation(null, reload);
		expect(reload).toHaveBeenCalledTimes(1);

		const listeners = new Set<() => void>();
		const worker = {
			state: "installed",
			addEventListener: (_type: string, listener: () => void) => {
				listeners.add(listener);
			},
			removeEventListener: (_type: string, listener: () => void) => {
				listeners.delete(listener);
			},
		};
		const controlledReload = vi.fn();
		reloadAfterUpdateActivation(
			worker as unknown as ServiceWorker,
			controlledReload,
		);
		expect(controlledReload).not.toHaveBeenCalled();

		worker.state = "activating";
		for (const listener of listeners) listener();
		expect(controlledReload).not.toHaveBeenCalled();

		worker.state = "activated";
		for (const listener of listeners) listener();
		for (const listener of listeners) listener();
		expect(controlledReload).toHaveBeenCalledTimes(1);
		expect(listeners.size).toBe(0);
	});

	it("activates the waiting worker directly and reloads once it is active", async () => {
		const listeners = new Set<() => void>();
		const worker = {
			state: "installed",
			postMessage: vi.fn(),
			addEventListener: (_type: string, listener: () => void) => {
				listeners.add(listener);
			},
			removeEventListener: (_type: string, listener: () => void) => {
				listeners.delete(listener);
			},
		};
		const updateServiceWorker = vi.fn(async () => {});
		const reload = vi.fn();

		await applyPwaUpdate(
			worker as unknown as ServiceWorker,
			updateServiceWorker,
			reload,
		);

		expect(updateServiceWorker).toHaveBeenCalledWith(true);
		// Workbox's own waiting-worker handle can be stale; the captured worker
		// must still receive SKIP_WAITING directly.
		expect(worker.postMessage).toHaveBeenCalledWith({ type: "SKIP_WAITING" });
		expect(reload).not.toHaveBeenCalled();

		worker.state = "activating";
		for (const listener of listeners) listener();
		expect(reload).not.toHaveBeenCalled();

		worker.state = "activated";
		for (const listener of listeners) listener();
		for (const listener of listeners) listener();
		expect(reload).toHaveBeenCalledTimes(1);
		expect(listeners.size).toBe(0);
	});

	it("reloads uncontrolled pages once the waiting worker activates or after the fallback delay", async () => {
		const listeners = new Set<() => void>();
		const waiting = {
			state: "installed",
			postMessage: vi.fn(),
			addEventListener: (_type: string, listener: () => void) => {
				listeners.add(listener);
			},
			removeEventListener: (_type: string, listener: () => void) => {
				listeners.delete(listener);
			},
		};
		const updateServiceWorker = vi.fn(async () => {});
		const reload = vi.fn();

		await applyPwaUpdate(
			waiting as unknown as ServiceWorker,
			updateServiceWorker,
			reload,
			true,
		);

		expect(updateServiceWorker).toHaveBeenCalledWith(true);
		expect(waiting.postMessage).toHaveBeenCalledWith({ type: "SKIP_WAITING" });
		expect(reload).not.toHaveBeenCalled();
		waiting.state = "activated";
		for (const listener of listeners) listener();
		expect(reload).toHaveBeenCalledTimes(1);
	});

	it("reloads the page even when no waiting worker is available", async () => {
		const updateServiceWorker = vi.fn(async () => {});
		const reload = vi.fn();

		await applyPwaUpdate(null, updateServiceWorker, reload);

		expect(updateServiceWorker).toHaveBeenCalledWith(true);
		expect(reload).toHaveBeenCalledTimes(1);
	});

	it("reloads immediately when the waiting worker already activated", async () => {
		const updateServiceWorker = vi.fn(async () => {});
		const reload = vi.fn();
		const worker = { state: "activated" };

		await applyPwaUpdate(
			worker as unknown as ServiceWorker,
			updateServiceWorker,
			reload,
		);

		expect(reload).toHaveBeenCalledTimes(1);
		expect(updateServiceWorker).not.toHaveBeenCalled();
	});

	it("checks for updates after registration and starts an hourly update poll", async () => {
		const setIntervalSpy = vi.spyOn(globalThis, "setInterval");

		renderHook(() => usePwaUpdate());

		act(() => {
			mockState.registerOptions?.onRegistered?.(mockState.registration);
		});

		await waitFor(() => {
			expect(mockState.registration.update).toHaveBeenCalledTimes(1);
		});

		expect(setIntervalSpy).toHaveBeenCalledWith(
			expect.any(Function),
			3_600_000,
		);

		const intervalCallback = setIntervalSpy.mock.calls[0]?.[0] as () => void;
		intervalCallback();

		expect(mockState.registration.update).toHaveBeenCalledTimes(2);
		setIntervalSpy.mockRestore();
	});

	it("checks for updates when the page becomes visible again", async () => {
		const visibilitySpy = vi
			.spyOn(document, "visibilityState", "get")
			.mockReturnValue("visible");

		renderHook(() => usePwaUpdate());

		act(() => {
			mockState.registerOptions?.onRegistered?.(mockState.registration);
		});

		await waitFor(() => {
			expect(mockState.registration.update).toHaveBeenCalledTimes(1);
		});

		act(() => {
			document.dispatchEvent(new Event("visibilitychange"));
		});

		expect(mockState.registration.update).toHaveBeenCalledTimes(2);
		visibilitySpy.mockRestore();
	});
});
