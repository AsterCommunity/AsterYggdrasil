import type {
	AxiosInstance,
	AxiosRequestConfig,
	AxiosResponse,
	InternalAxiosRequestConfig,
} from "axios";
import axios, { AxiosHeaders } from "axios";
import { config } from "@/config/app";
import { peerRefreshFailureKind } from "@/lib/crossTabRefresh";
import { skipTokenRefreshApiPaths } from "@/router/routePaths";
import type { ApiResponse } from "@/types/api";
import { type ApiErrorCode, isApiErrorCode } from "@/types/apiErrorCode";
import { CSRF_HEADER_NAME, getCsrfToken, hasCsrfCookieName } from "./csrf";

type FrontendTransportErrorCode = "network_error" | "request_timeout";
export type ApiClientErrorCode = ApiErrorCode | FrontendTransportErrorCode;

const client: AxiosInstance = axios.create({
	baseURL: config.apiBaseUrl,
	timeout: 15_000,
	headers: { "Content-Type": "application/json" },
	withCredentials: true,
});

const rootClient: AxiosInstance = axios.create({
	baseURL: config.rootBaseUrl,
	timeout: 15_000,
	headers: { "Content-Type": "application/json" },
	withCredentials: true,
});

export type ApiRequestConfig = Pick<
	AxiosRequestConfig,
	"data" | "headers" | "params" | "signal"
>;

type RetriableRequestConfig = InternalAxiosRequestConfig & {
	_retry?: boolean;
};

export class ApiError extends Error {
	code: ApiClientErrorCode;
	retryable?: boolean;
	/** Seconds the server asked to wait (`Retry-After`), when it named any. */
	retryAfterSeconds?: number;

	constructor(
		code: ApiClientErrorCode,
		message: string,
		details: { retryable?: boolean; retryAfterSeconds?: number } = {},
	) {
		super(message);
		this.code = code;
		this.retryable = details.retryable ?? undefined;
		this.retryAfterSeconds = details.retryAfterSeconds ?? undefined;
	}
}

function isApiEnvelope(value: unknown): value is ApiResponse<unknown> {
	if (typeof value !== "object" || value === null) return false;
	return "code" in value && "msg" in value;
}

function normalizeApiErrorInfo(value: unknown): { retryable?: boolean } {
	if (typeof value !== "object" || value === null) return {};
	const retryable = "retryable" in value ? value.retryable : undefined;
	return typeof retryable === "boolean" ? { retryable } : {};
}

function extractApiError(error: unknown): ApiError | null {
	if (error instanceof ApiError) return error;
	if (typeof error !== "object" || error === null) return null;
	if (isRequestCanceled(error)) return null;

	if (isRequestTimeout(error)) {
		return new ApiError("request_timeout", "Request timed out", {
			retryable: true,
		});
	}

	if (isNetworkError(error)) {
		return new ApiError("network_error", "Network error", {
			retryable: true,
		});
	}

	const response =
		"response" in error && typeof error.response === "object"
			? error.response
			: null;
	const data = response && "data" in response ? response.data : null;
	if (!isApiEnvelope(data)) return null;
	if (
		typeof data.code !== "string" ||
		!isApiErrorCode(data.code) ||
		typeof data.msg !== "string"
	) {
		return null;
	}

	return new ApiError(data.code, data.msg || "API request failed", {
		...normalizeApiErrorInfo(data.error),
		retryAfterSeconds: retryAfterSeconds(response),
	});
}

/** The whole seconds of a response's `Retry-After`; an HTTP date is not read. */
function retryAfterSeconds(response: object | null): number | undefined {
	const headers = response && "headers" in response ? response.headers : null;
	if (typeof headers !== "object" || headers === null) return undefined;
	const value = (headers as Record<string, unknown>)["retry-after"];
	if (typeof value !== "string" || !/^\d+$/.test(value.trim())) {
		return undefined;
	}
	const seconds = Number.parseInt(value, 10);
	return seconds > 0 ? seconds : undefined;
}

export function isApiConnectionError(error: unknown): boolean {
	return (
		error instanceof ApiError &&
		(error.code === "network_error" || error.code === "request_timeout")
	);
}

/**
 * The single transport-level classification of raw (non-ApiError) failures.
 * Both the ApiError extraction in this module and the user-facing message
 * chain in useApiError.ts consume this; there must be no second copy of the
 * timeout/network heuristics.
 */
export function transportErrorKind(
	error: unknown,
): FrontendTransportErrorCode | null {
	if (typeof error !== "object" || error === null) {
		return null;
	}
	if (isRequestCanceled(error)) {
		return null;
	}
	if (isRequestTimeout(error)) {
		return "request_timeout";
	}
	if (isNetworkError(error)) {
		return "network_error";
	}
	return null;
}

/**
 * A failure worth retrying with the same credentials: the server was not
 * reached, or it answered with a retryable error (rate limited, temporarily
 * unavailable). Anything else is a definitive answer.
 */
export function isTransientApiFailure(error: unknown) {
	return (
		isApiConnectionError(error) ||
		(error instanceof ApiError && error.retryable === true)
	);
}

/** The refresh the server definitively refused (`auth.token_invalid` or
 * `auth.token_expired`): the shared session is dead, unlike a transient
 * failure. Also drives the cross-tab refresh failure classification. */
export function isTokenAuthError(error: unknown) {
	return (
		error instanceof ApiError &&
		(error.code === "auth.token_invalid" || error.code === "auth.token_expired")
	);
}

function isRequestCanceled(error: unknown): boolean {
	if (typeof axios.isCancel === "function" && axios.isCancel(error)) {
		return true;
	}
	if (typeof error !== "object" || error === null) {
		return false;
	}
	const code = "code" in error ? error.code : null;
	const name = "name" in error ? error.name : null;
	return code === "ERR_CANCELED" || name === "AbortError";
}

function getErrorCode(error: object): string | null {
	const code = "code" in error ? error.code : null;
	return typeof code === "string" ? code : null;
}

function getErrorMessage(error: object): string | null {
	const message = "message" in error ? error.message : null;
	return typeof message === "string" ? message : null;
}

function isRequestTimeout(error: object): boolean {
	const code = getErrorCode(error);
	const message = getErrorMessage(error)?.toLowerCase();
	return (
		code === "ECONNABORTED" ||
		code === "ETIMEDOUT" ||
		message?.includes("timeout") === true
	);
}

function isNetworkError(error: object): boolean {
	if (axios.isAxiosError(error) && !error.response) {
		return true;
	}

	const code = getErrorCode(error);
	if (code === "ERR_NETWORK") {
		return true;
	}

	const message = getErrorMessage(error);
	const normalizedMessage = message?.toLowerCase();
	return (
		message === "Network Error" ||
		normalizedMessage === "network error" ||
		message === "Failed to fetch" ||
		message === "Load failed"
	);
}

function shouldSkipRefresh(url: string) {
	return skipTokenRefreshApiPaths.some((path) => url.endsWith(path));
}

function isUnsafeMethod(method?: string) {
	return !["get", "head", "options", "trace"].includes(
		(method ?? "get").toLowerCase(),
	);
}

function hasHeader(
	headers: InternalAxiosRequestConfig["headers"],
	name: string,
): boolean {
	if (!headers) return false;
	if ("get" in headers && typeof headers.get === "function") {
		return headers.get(name) != null;
	}
	return Object.keys(headers).some(
		(key) => key.toLowerCase() === name.toLowerCase(),
	);
}

function setHeader(
	request: InternalAxiosRequestConfig,
	name: string,
	value: string,
) {
	if (
		request.headers &&
		"set" in request.headers &&
		typeof request.headers.set === "function"
	) {
		request.headers.set(name, value);
		return;
	}

	request.headers = AxiosHeaders.from(request.headers ?? {});
	request.headers.set(name, value);
}

function isFormDataPayload(value: unknown): value is FormData {
	return typeof FormData !== "undefined" && value instanceof FormData;
}

function suppressHeader(request: InternalAxiosRequestConfig, name: string) {
	if (
		request.headers &&
		"set" in request.headers &&
		typeof request.headers.set === "function"
	) {
		request.headers.set(name, false);
		return;
	}

	request.headers = AxiosHeaders.from(request.headers ?? {});
	request.headers.set(name, false);
}

export function formatUnknownError(error: unknown): string {
	if (error instanceof Error && error.message) return error.message;
	if (typeof error === "string" && error.trim()) return error;
	return "Request failed";
}

async function unwrap<T>(
	promise: Promise<AxiosResponse<ApiResponse<T>>>,
): Promise<T> {
	try {
		const axiosResponse = await promise;
		const { data: response } = axiosResponse;
		if (axiosResponse.status === 204) {
			return undefined as T;
		}
		if (response === undefined || response === null) {
			return undefined as T;
		}
		if (!isApiEnvelope(response)) {
			throw new ApiError(
				"internal_server_error",
				"Invalid API response envelope",
			);
		}
		if (response.code !== "success") {
			throw new ApiError(
				response.code,
				response.msg || "API request failed",
				normalizeApiErrorInfo(response.error),
			);
		}
		return response.data as T;
	} catch (error) {
		throw extractApiError(error) ?? error;
	}
}

function createApi(axiosClient: AxiosInstance) {
	return {
		get: <T>(url: string, requestConfig?: ApiRequestConfig) =>
			unwrap<T>(axiosClient.get<ApiResponse<T>>(url, requestConfig)),
		post: <T, TBody = never>(
			url: string,
			data?: TBody,
			requestConfig?: ApiRequestConfig,
		) => unwrap<T>(axiosClient.post<ApiResponse<T>>(url, data, requestConfig)),
		put: <T, TBody = never>(
			url: string,
			data?: TBody,
			requestConfig?: ApiRequestConfig,
		) => unwrap<T>(axiosClient.put<ApiResponse<T>>(url, data, requestConfig)),
		patch: <T, TBody = never>(
			url: string,
			data?: TBody,
			requestConfig?: ApiRequestConfig,
		) => unwrap<T>(axiosClient.patch<ApiResponse<T>>(url, data, requestConfig)),
		delete: <T>(url: string, requestConfig?: ApiRequestConfig) =>
			unwrap<T>(axiosClient.delete<ApiResponse<T>>(url, requestConfig)),
		client: axiosClient,
	};
}

async function attachCsrfHeader(request: InternalAxiosRequestConfig) {
	if (!isUnsafeMethod(request.method)) return request;
	// The CSRF cookie's name comes only from the frontend config, which loads
	// next to the session bootstrap: an unsafe request (a refresh included)
	// waits for it instead of going out without the header and being refused.
	if (!hasCsrfCookieName()) {
		const { useFrontendConfigStore } = await import(
			"@/stores/frontendConfigStore"
		);
		await useFrontendConfigStore.getState().load();
	}
	const csrfToken = getCsrfToken();
	if (!csrfToken) return request;
	const csrfHeaderName = CSRF_HEADER_NAME;
	if (!hasHeader(request.headers, csrfHeaderName)) {
		setHeader(request, csrfHeaderName, csrfToken);
	}
	return request;
}

function prepareRequest(request: InternalAxiosRequestConfig) {
	if (isFormDataPayload(request.data)) {
		suppressHeader(request, "Content-Type");
	}
	return attachCsrfHeader(request);
}

client.interceptors.request.use(prepareRequest);
rootClient.interceptors.request.use(prepareRequest);

let isRefreshing = false;
let refreshPromise: Promise<void> | null = null;

client.interceptors.response.use(
	(response) => response,
	async (error) => {
		if (isRequestCanceled(error)) {
			return Promise.reject(error);
		}

		const original = error.config as RetriableRequestConfig | undefined;
		const url = original?.url ?? "";
		const apiError = extractApiError(error);
		if (
			error.response?.status === 401 &&
			original &&
			!original._retry &&
			!shouldSkipRefresh(url) &&
			isTokenAuthError(apiError)
		) {
			original._retry = true;
			if (!isRefreshing) {
				isRefreshing = true;
				refreshPromise = (async () => {
					const { useAuthStore } = await import("@/stores/authStore");
					await useAuthStore.getState().refresh();
				})().finally(() => {
					isRefreshing = false;
					refreshPromise = null;
				});
			}
			try {
				await refreshPromise;
				return client(original);
			} catch (refreshError) {
				// A peer tab's refresh answers for this tab too: a peer the server
				// definitively rejected ends the session here as well, while a peer
				// that failed transiently (offline, rate limited, wait timed out)
				// keeps the still-valid refresh cookie.
				const peerFailure = peerRefreshFailureKind(refreshError);
				if (peerFailure === "auth") {
					const { useAuthStore } = await import("@/stores/authStore");
					useAuthStore.getState().clear();
					return Promise.reject(apiError ?? error);
				}
				if (peerFailure === "transient") {
					// The peer's answer stands in for this tab's refresh, so the
					// caller must not see its own definitive 401: reject a retryable
					// transport error instead, which callers that keep the session
					// for transport failures (the boot hydration) read as "the
					// refresh cookie is still valid, try again".
					return Promise.reject(
						new ApiError("network_error", "Network error", {
							retryable: true,
						}),
					);
				}
				const apiRefreshError = extractApiError(refreshError) ?? refreshError;
				// Only a refresh the server rejected ends the session. A transient
				// failure (offline, timeout, rate limited, temporarily unavailable)
				// keeps the still-valid refresh cookie for the next attempt.
				if (!isTransientApiFailure(apiRefreshError)) {
					const { useAuthStore } = await import("@/stores/authStore");
					useAuthStore.getState().clear();
				}
				return Promise.reject(apiRefreshError);
			}
		}

		return Promise.reject(apiError ?? error);
	},
);

const versionedApi = createApi(client);

/** The file name a `Content-Disposition` header gives, if it gives one. */
function filenameFromContentDisposition(value: unknown): string | undefined {
	if (typeof value !== "string") return undefined;
	const encoded = value.match(/filename\*=UTF-8''([^;]+)/i)?.[1];
	if (encoded) {
		try {
			return decodeURIComponent(encoded.replace(/^"|"$/g, ""));
		} catch {
			return undefined;
		}
	}
	return (
		value.match(/filename="([^"]+)"/i)?.[1] ??
		value.match(/filename=([^;]+)/i)?.[1]?.trim()
	);
}

/**
 * Downloads `url` (under the API base) and saves it as a file, named as the
 * response's `Content-Disposition` names it, else `fallbackFilename`. No
 * timeout: a streamed export takes as long as it takes.
 */
export async function downloadFile(
	url: string,
	fallbackFilename: string,
): Promise<void> {
	const response = await client.get<Blob>(url, {
		responseType: "blob",
		timeout: 0,
	});
	const filename =
		filenameFromContentDisposition(response.headers["content-disposition"]) ??
		fallbackFilename;
	const objectUrl = URL.createObjectURL(response.data);
	try {
		const link = document.createElement("a");
		link.href = objectUrl;
		link.download = filename;
		link.rel = "noopener";
		document.body.appendChild(link);
		link.click();
		link.remove();
	} finally {
		URL.revokeObjectURL(objectUrl);
	}
}

export const api = {
	...versionedApi,
	root: createApi(rootClient),
	client,
	rootClient,
};
