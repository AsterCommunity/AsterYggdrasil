import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
	CheckResp,
	ExternalAuthPublicProviderPage,
	HealthResponse,
} from "@/types/api";

const apiMock = vi.hoisted(() => ({
	get: vi.fn(),
	rootClientGet: vi.fn(),
	rootGet: vi.fn(),
}));

vi.mock("./http", async () => {
	const actual = await vi.importActual<typeof import("./http")>("./http");
	return {
		...actual,
		api: {
			get: apiMock.get,
			root: {
				get: apiMock.rootGet,
			},
			rootClient: {
				get: apiMock.rootClientGet,
			},
		},
	};
});

async function loadService() {
	return await import("./systemService");
}

beforeEach(() => {
	apiMock.get.mockReset();
	apiMock.rootGet.mockReset();
	apiMock.rootClientGet.mockReset();
	vi.resetModules();
});

const health: HealthResponse = { status: "ok" };
const providers: ExternalAuthPublicProviderPage = {
	items: [],
	limit: 20,
	total: 0,
};

describe("systemService", () => {
	it("loads public health as raw root JSON and passes the abort signal", async () => {
		const signal = new AbortController().signal;
		apiMock.rootClientGet.mockResolvedValue({ data: health });
		const { systemService } = await loadService();

		await expect(systemService.health(signal)).resolves.toEqual(health);
		expect(apiMock.rootClientGet).toHaveBeenCalledTimes(1);
		expect(apiMock.rootClientGet).toHaveBeenCalledWith("/health", { signal });
	});

	it("loads readiness through the root API client without a signal", async () => {
		apiMock.rootGet.mockResolvedValue(health);
		const { systemService } = await loadService();

		await expect(systemService.ready()).resolves.toEqual(health);
		expect(apiMock.rootGet).toHaveBeenCalledTimes(1);
		expect(apiMock.rootGet).toHaveBeenCalledWith("/health/ready", {
			signal: undefined,
		});
	});

	it("checks initialization through the versioned auth endpoint", async () => {
		const signal = new AbortController().signal;
		apiMock.get.mockResolvedValue({ initialized: true } satisfies CheckResp);
		const { systemService } = await loadService();

		await expect(systemService.checkAuth(signal)).resolves.toEqual({
			initialized: true,
		});
		expect(apiMock.get).toHaveBeenCalledWith("/auth/check", { signal });
	});

	it.each([
		"publicExternalAuthProviders",
		"authExternalAuthProviders",
	] as const)(
		"lists the first 20 external auth providers for %s",
		async (method) => {
			const signal = new AbortController().signal;
			apiMock.get.mockResolvedValue(providers);
			const { systemService } = await loadService();

			await expect(systemService[method](signal)).resolves.toEqual(providers);
			expect(apiMock.get).toHaveBeenCalledWith(
				"/auth/external-auth/providers?limit=20",
				{ signal },
			);
		},
	);

	it("propagates health, readiness and check failures unchanged", async () => {
		const failure = new Error("backend offline");
		apiMock.rootClientGet.mockRejectedValue(failure);
		apiMock.rootGet.mockRejectedValue(failure);
		apiMock.get.mockRejectedValue(failure);
		const { systemService } = await loadService();

		await expect(systemService.health()).rejects.toBe(failure);
		await expect(systemService.ready()).rejects.toBe(failure);
		await expect(systemService.checkAuth()).rejects.toBe(failure);
		await expect(systemService.publicExternalAuthProviders()).rejects.toBe(
			failure,
		);
	});

	it("propagates an aborted probe as an AbortError", async () => {
		const controller = new AbortController();
		controller.abort();
		const abort = new DOMException("Aborted", "AbortError");
		apiMock.rootClientGet.mockRejectedValue(abort);
		apiMock.get.mockRejectedValue(abort);
		const { systemService } = await loadService();

		await expect(systemService.health(controller.signal)).rejects.toBe(abort);
		await expect(systemService.checkAuth(controller.signal)).rejects.toBe(
			abort,
		);
		await expect(
			systemService.authExternalAuthProviders(controller.signal),
		).rejects.toMatchObject({ name: "AbortError" });
	});
});
