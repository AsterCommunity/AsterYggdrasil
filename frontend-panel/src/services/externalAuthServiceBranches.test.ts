import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
	ExternalAuthLinkInfo,
	ExternalAuthPublicProvider,
} from "@/types/api";

const apiMock = vi.hoisted(() => ({
	deleteRequest: vi.fn(),
	get: vi.fn(),
	post: vi.fn(),
}));

vi.mock("./http", async () => {
	const actual = await vi.importActual<typeof import("./http")>("./http");
	return {
		...actual,
		api: {
			delete: apiMock.deleteRequest,
			get: apiMock.get,
			post: apiMock.post,
		},
	};
});

beforeEach(() => {
	apiMock.deleteRequest.mockReset();
	apiMock.get.mockReset();
	apiMock.post.mockReset();
	vi.resetModules();
});

async function loadService() {
	return await import("./externalAuthService");
}

const provider: ExternalAuthPublicProvider = {
	display_name: "GitHub",
	icon_url: "/static/external-auth/github.svg",
	key: "github",
	kind: "github",
};

const link: ExternalAuthLinkInfo = {
	created_at: "2026-06-15T00:00:00Z",
	display_name_snapshot: "Steve",
	email_snapshot: "steve@example.com",
	id: 11,
	issuer: "https://github.com",
	last_login_at: null,
	provider_display_name: "GitHub",
	provider_icon_url: "/static/external-auth/github.svg",
	provider_id: 3,
	provider_kind: "github",
	provider_key: "github",
	subject: "subject-1",
	updated_at: "2026-06-15T00:00:00Z",
};

function providerPage(items = [provider]) {
	return { items, limit: 20, total: items.length };
}

function linkPage(items = [link]) {
	return { items, limit: 20, total: items.length };
}

describe("externalAuthService paginated listings", () => {
	it("passes provider page filters and abort signals through", async () => {
		apiMock.get.mockResolvedValue(providerPage());
		const { externalAuthService } = await loadService();
		const controller = new AbortController();

		await externalAuthService.listPublicPage();
		await externalAuthService.listPublicPage(
			{
				after_display_name: "A B",
				after_id: 7,
				limit: 5,
			},
			controller.signal,
		);
		await externalAuthService.listPublicPage(
			{ limit: 3 },
			{ signal: controller.signal },
		);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/auth/external-auth/providers",
			{ signal: undefined },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/auth/external-auth/providers?after_display_name=A+B&after_id=7&limit=5",
			{ signal: controller.signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/auth/external-auth/providers?limit=3",
			{ signal: controller.signal },
		);
	});

	it("passes by-kind provider filters and signals through", async () => {
		apiMock.get.mockResolvedValue(providerPage());
		const { externalAuthService } = await loadService();
		const controller = new AbortController();

		await externalAuthService.listAuthAliasesByKindPage("oidc", {
			after_display_name: "Example",
			after_id: 2,
			limit: 10,
		});
		await externalAuthService.listAuthAliasesByKindPage(
			"github",
			{ limit: 4 },
			controller.signal,
		);
		await externalAuthService.listAuthAliasesByKind("oidc", controller.signal);

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/auth/external-auth/oidc/providers?after_display_name=Example&after_id=2&limit=10",
			{ signal: undefined },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/auth/external-auth/github/providers?limit=4",
			{ signal: controller.signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/auth/external-auth/oidc/providers?limit=20",
			{ signal: controller.signal },
		);
	});

	it("passes link page filters and signals through", async () => {
		apiMock.get.mockResolvedValue(linkPage());
		const { externalAuthService } = await loadService();
		const controller = new AbortController();

		await externalAuthService.listLinksPage();
		await externalAuthService.listLinksPage(
			{
				after_created_at: "2026-06-14T00:00:00Z",
				after_id: 9,
				limit: 10,
			},
			controller.signal,
		);
		await externalAuthService.listLinksPage({}, { signal: controller.signal });

		expect(apiMock.get).toHaveBeenNthCalledWith(
			1,
			"/auth/external-auth/links",
			{ signal: undefined },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			2,
			"/auth/external-auth/links?limit=10&after_created_at=2026-06-14T00%3A00%3A00Z&after_id=9",
			{ signal: controller.signal },
		);
		expect(apiMock.get).toHaveBeenNthCalledWith(
			3,
			"/auth/external-auth/links",
			{ signal: controller.signal },
		);
	});
});

describe("externalAuthService cache invalidation and cancellation", () => {
	it("invalidates the public provider cache explicitly", async () => {
		apiMock.get
			.mockResolvedValueOnce(providerPage())
			.mockResolvedValueOnce(providerPage([{ ...provider, key: "oidc" }]));
		const { externalAuthService, invalidateExternalAuthProvidersCache } =
			await loadService();

		await externalAuthService.listPublic();
		invalidateExternalAuthProvidersCache();

		await expect(externalAuthService.listPublic()).resolves.toEqual([
			{ ...provider, key: "oidc" },
		]);
		expect(apiMock.get).toHaveBeenCalledTimes(2);
	});

	it("invalidates the link cache explicitly and after completing a link", async () => {
		apiMock.get
			.mockResolvedValueOnce(linkPage())
			.mockResolvedValueOnce(linkPage([]))
			.mockResolvedValueOnce(linkPage([]));
		apiMock.post.mockResolvedValue({ return_path: "/app/account" });
		const { externalAuthService, invalidateExternalAuthLinksCache } =
			await loadService();

		await externalAuthService.listLinks();
		invalidateExternalAuthLinksCache();
		await externalAuthService.listLinks();
		await externalAuthService.completeLink("pending-1");
		await externalAuthService.listLinks();

		expect(apiMock.get).toHaveBeenCalledTimes(3);
	});

	it("drops an unseeded link cache after delete so the next read refetches", async () => {
		apiMock.deleteRequest.mockResolvedValue(undefined);
		apiMock.get.mockResolvedValueOnce(linkPage([]));
		const { externalAuthService } = await loadService();

		await externalAuthService.deleteLink(11);
		await expect(externalAuthService.listLinks()).resolves.toEqual([]);

		expect(apiMock.deleteRequest).toHaveBeenCalledWith(
			"/auth/external-auth/links/11",
		);
		expect(apiMock.get).toHaveBeenCalledTimes(1);
	});

	it("rejects an already-aborted read without requesting the network", async () => {
		const controller = new AbortController();
		controller.abort();
		const { externalAuthService } = await loadService();

		await expect(
			externalAuthService.listPublic(controller.signal),
		).rejects.toMatchObject({ name: "AbortError" });
		await expect(
			externalAuthService.listLinks(controller.signal),
		).rejects.toMatchObject({ name: "AbortError" });
		expect(apiMock.get).not.toHaveBeenCalled();
	});

	it("drops a cached response that settles after its consumer aborted", async () => {
		const controller = new AbortController();
		apiMock.get.mockImplementation(() => {
			queueMicrotask(() => controller.abort());
			return Promise.resolve(providerPage());
		});
		const { externalAuthService } = await loadService();

		await expect(
			externalAuthService.listPublic({ signal: controller.signal }),
		).rejects.toMatchObject({ name: "AbortError" });
	});

	it("propagates listing failures unchanged", async () => {
		const failure = new Error("provider directory unavailable");
		apiMock.get.mockRejectedValue(failure);
		const { externalAuthService } = await loadService();

		await expect(externalAuthService.listPublicPage()).rejects.toBe(failure);
		await expect(externalAuthService.listLinksPage()).rejects.toBe(failure);
		await expect(
			externalAuthService.listAuthAliasesByKindPage("oidc"),
		).rejects.toBe(failure);
	});
});
