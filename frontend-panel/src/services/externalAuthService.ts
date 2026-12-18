import { withQuery } from "@/lib/query";
import type {
	ExternalAuthLinkDescription,
	ExternalAuthLinkInfo,
	ExternalAuthLinkPage,
	ExternalAuthLinkQuery,
	ExternalAuthLinkResponse,
	ExternalAuthMailStepConfirmRequest,
	ExternalAuthMailStepConfirmResponse,
	ExternalAuthMailStepRequest,
	ExternalAuthPendingSignInRequest,
	ExternalAuthPublicProvider,
	ExternalAuthPublicProviderByKindPage,
	ExternalAuthPublicProviderByKindQuery,
	ExternalAuthPublicProviderPage,
	ExternalAuthPublicProviderQuery,
	ExternalAuthStartLoginRequest,
	ExternalAuthStartLoginResponse,
	OperationPath,
	OperationRequestBody,
} from "@/types/api";
import { invalidateAuthServiceCaches } from "./authService";
import { api } from "./http";

type AuthExternalAuthProviderPath =
	OperationPath<"auth_external_auth_start_login">;
type AuthExternalAuthKindPath =
	OperationPath<"auth_external_auth_list_providers_by_kind">;

type CachedRequestOptions = {
	force?: boolean;
	signal?: AbortSignal;
};

let cachedPublicProviders: ExternalAuthPublicProvider[] | null = null;
let pendingPublicProvidersRequest: Promise<
	ExternalAuthPublicProvider[]
> | null = null;
let publicProvidersCacheSerial = 0;

let cachedLinks: ExternalAuthLinkInfo[] | null = null;
let pendingLinksRequest: Promise<ExternalAuthLinkInfo[]> | null = null;
let linksCacheSerial = 0;

function clonePublicProviders(providers: ExternalAuthPublicProvider[]) {
	return providers.map((provider) => ({ ...provider }));
}

function cloneLinks(links: ExternalAuthLinkInfo[]) {
	return links.map((link) => ({ ...link }));
}

function isAbortSignal(options: AbortSignal | CachedRequestOptions) {
	return "aborted" in options && "addEventListener" in options;
}

function normalizeOptions(
	options?: AbortSignal | CachedRequestOptions,
): CachedRequestOptions {
	if (!options) return {};
	if (isAbortSignal(options)) {
		return { signal: options };
	}
	return options;
}

function primePublicProvidersCache(providers: ExternalAuthPublicProvider[]) {
	cachedPublicProviders = clonePublicProviders(providers);
}

function primeLinksCache(links: ExternalAuthLinkInfo[]) {
	cachedLinks = cloneLinks(links);
}

export function invalidateExternalAuthProvidersCache() {
	cachedPublicProviders = null;
	pendingPublicProvidersRequest = null;
	publicProvidersCacheSerial += 1;
}

export function invalidateExternalAuthLinksCache() {
	cachedLinks = null;
	pendingLinksRequest = null;
	linksCacheSerial += 1;
}

function removeCachedLink(id: number) {
	pendingLinksRequest = null;
	linksCacheSerial += 1;
	if (cachedLinks === null) return;
	cachedLinks = cachedLinks.filter((link) => link.id !== id);
}

function listPublic(options?: AbortSignal | CachedRequestOptions) {
	const { force = false, signal } = normalizeOptions(options);
	if (!force && !signal && cachedPublicProviders !== null) {
		return Promise.resolve(clonePublicProviders(cachedPublicProviders));
	}
	if (!force && !signal && pendingPublicProvidersRequest !== null) {
		return pendingPublicProvidersRequest.then(clonePublicProviders);
	}

	const requestSerial = ++publicProvidersCacheSerial;
	const request = api
		.get<ExternalAuthPublicProviderPage>(
			withQuery("/auth/external-auth/providers", { limit: 20 }),
			{ signal },
		)
		.then((page) => {
			const providers = page.items;
			if (!signal && requestSerial === publicProvidersCacheSerial) {
				primePublicProvidersCache(providers);
			}
			return clonePublicProviders(providers);
		})
		.finally(() => {
			if (pendingPublicProvidersRequest === request) {
				pendingPublicProvidersRequest = null;
			}
		});
	if (!signal) {
		pendingPublicProvidersRequest = request;
	}
	return request.then(clonePublicProviders);
}

function listPublicPage(
	params: ExternalAuthPublicProviderQuery = {},
	options?: AbortSignal | CachedRequestOptions,
) {
	const { signal } = normalizeOptions(options);
	return api.get<ExternalAuthPublicProviderPage>(
		withQuery("/auth/external-auth/providers", params),
		{ signal },
	);
}

function listPublicByKindPage(
	kind: AuthExternalAuthKindPath["kind"],
	params: ExternalAuthPublicProviderByKindQuery = {},
	options?: AbortSignal | CachedRequestOptions,
) {
	const { signal } = normalizeOptions(options);
	return api.get<ExternalAuthPublicProviderByKindPage>(
		withQuery(
			`/auth/external-auth/${encodeURIComponent(kind)}/providers`,
			params,
		),
		{ signal },
	);
}

function listLinks(options?: AbortSignal | CachedRequestOptions) {
	const { force = false, signal } = normalizeOptions(options);
	if (!force && !signal && cachedLinks !== null) {
		return Promise.resolve(cloneLinks(cachedLinks));
	}
	if (!force && !signal && pendingLinksRequest !== null) {
		return pendingLinksRequest.then(cloneLinks);
	}

	const requestSerial = ++linksCacheSerial;
	const request = api
		.get<ExternalAuthLinkPage>(
			withQuery("/auth/external-auth/links", { limit: 20 }),
			{ signal },
		)
		.then((page) => {
			const links = page.items;
			if (!signal && requestSerial === linksCacheSerial) {
				primeLinksCache(links);
			}
			return cloneLinks(links);
		})
		.finally(() => {
			if (pendingLinksRequest === request) {
				pendingLinksRequest = null;
			}
		});
	if (!signal) {
		pendingLinksRequest = request;
	}
	return request.then(cloneLinks);
}

function listLinksPage(
	params: ExternalAuthLinkQuery = {},
	options?: AbortSignal | CachedRequestOptions,
) {
	const { signal } = normalizeOptions(options);
	return api.get<ExternalAuthLinkPage>(
		withQuery("/auth/external-auth/links", {
			limit: params.limit,
			after_created_at: params.after_created_at,
			after_id: params.after_id,
		}),
		{ signal },
	);
}

export const externalAuthService = {
	listPublic,
	listPublicPage,
	listAuthAliases: listPublic,
	listAuthAliasesByKind: (
		kind: AuthExternalAuthKindPath["kind"],
		signal?: AbortSignal,
	) =>
		listPublicByKindPage(kind, { limit: 20 }, signal).then(
			(page) => page.items,
		),
	listAuthAliasesByKindPage: listPublicByKindPage,
	startAuthAlias: (
		kind: AuthExternalAuthProviderPath["kind"],
		provider: AuthExternalAuthProviderPath["provider"],
		data: ExternalAuthStartLoginRequest,
	) =>
		api.post<
			ExternalAuthStartLoginResponse,
			OperationRequestBody<"auth_external_auth_start_login">
		>(
			`/auth/external-auth/${encodeURIComponent(kind)}/${encodeURIComponent(
				provider,
			)}/start`,
			data,
		),
	/** Mails a link confirming `email` for the pending sign-in `pending`. */
	requestMailStep: (data: ExternalAuthMailStepRequest) =>
		api.post<void, ExternalAuthMailStepRequest>(
			"/auth/external-auth/email-verification/start",
			data,
		),
	/**
	 * Confirms the mail step with its mailed link; signs in when the address
	 * may sign in (the response sets the session cookies).
	 */
	confirmMailStep: (data: ExternalAuthMailStepConfirmRequest) => {
		invalidateAuthServiceCaches();
		return api.post<
			ExternalAuthMailStepConfirmResponse,
			ExternalAuthMailStepConfirmRequest
		>("/auth/external-auth/email-verification/confirm", data);
	},
	/** What the link page shows for `pending`, to the signed-in account. */
	describeLink: (pending: string, signal?: AbortSignal) =>
		api.get<ExternalAuthLinkDescription>(
			withQuery("/auth/external-auth/link", { pending }),
			{ signal },
		),
	/** Links the pending sign-in `pending` to the signed-in account. */
	completeLink: async (pending: string) => {
		const answer = await api.post<
			ExternalAuthLinkResponse,
			ExternalAuthPendingSignInRequest
		>("/auth/external-auth/link", { pending });
		invalidateExternalAuthLinksCache();
		return answer;
	},
	/** Declines the pending sign-in `pending`: nothing links it later. */
	declineLink: (pending: string) =>
		api.post<void, ExternalAuthPendingSignInRequest>(
			"/auth/external-auth/link/decline",
			{ pending },
		),
	listLinks,
	listLinksPage,
	deleteLink: async (id: number) => {
		await api.delete<void>(`/auth/external-auth/links/${id}`);
		removeCachedLink(id);
	},
};
