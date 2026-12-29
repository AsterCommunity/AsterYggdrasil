import { withQuery } from "@/lib/query";
import { ResourceCache } from "@/lib/resourceCache";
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

// Session-scoped caches: never persisted; invalidated explicitly when the
// linked providers or links change.
const externalAuthCaches = {
	links: new ResourceCache<ExternalAuthLinkInfo[]>({
		maxEntries: 8,
		ttlMs: Number.POSITIVE_INFINITY,
	}),
	publicProviders: new ResourceCache<ExternalAuthPublicProvider[]>({
		maxEntries: 8,
		ttlMs: Number.POSITIVE_INFINITY,
	}),
};

function abortError() {
	return new DOMException("Aborted", "AbortError");
}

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

export function invalidateExternalAuthProvidersCache() {
	externalAuthCaches.publicProviders.invalidate("providers");
}

export function invalidateExternalAuthLinksCache() {
	externalAuthCaches.links.invalidate("links");
}

function removeCachedLink(id: number) {
	if (
		!externalAuthCaches.links.update("links", (current) =>
			current.filter((link) => link.id !== id),
		)
	) {
		invalidateExternalAuthLinksCache();
	}
}

function listPublic(options?: AbortSignal | CachedRequestOptions) {
	const { force = false, signal } = normalizeOptions(options);
	return externalAuthCaches.publicProviders
		.load(
			"providers",
			async (requestSignal) => {
				const page = await api.get<ExternalAuthPublicProviderPage>(
					withQuery("/auth/external-auth/providers", { limit: 20 }),
					{ signal: requestSignal },
				);
				if (requestSignal.aborted) throw abortError();
				return clonePublicProviders(page.items);
			},
			{ force, signal },
		)
		.then(clonePublicProviders);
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
	return externalAuthCaches.links
		.load(
			"links",
			async (requestSignal) => {
				const page = await api.get<ExternalAuthLinkPage>(
					withQuery("/auth/external-auth/links", { limit: 20 }),
					{ signal: requestSignal },
				);
				if (requestSignal.aborted) throw abortError();
				return cloneLinks(page.items);
			},
			{ force, signal },
		)
		.then(cloneLinks);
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
