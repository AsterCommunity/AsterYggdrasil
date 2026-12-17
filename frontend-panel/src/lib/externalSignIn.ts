import { ApiError } from "@/services/http";

/**
 * Whether `error` says the pending external sign-in is gone (expired, used,
 * declined, or another browser's): the visitor starts the sign-in again.
 */
export function isExternalSignInGone(error: unknown) {
	return (
		error instanceof ApiError &&
		(error.code === "external_auth.state_expired" ||
			error.code === "external_auth.state_invalid")
	);
}
