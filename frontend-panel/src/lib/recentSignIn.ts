import { ApiError } from "@/services/http";

/** How an action run through {@link withRecentSignIn} ended. */
export type RecentSignInOutcome<T> =
	| { status: "done"; value: T }
	| { status: "cancelled" };

/** The server refused an action until the user proves it is them again. */
export function isRecentSignInRequired(error: unknown): boolean {
	return (
		error instanceof ApiError && error.code === "auth.recent_sign_in_required"
	);
}

/**
 * Runs `action`; when the server answers `auth.recent_sign_in_required`, asks
 * `reverify` to confirm the user in place and runs `action` once more. A
 * cancelled confirmation abandons the action. Any other error, including a
 * second refusal, is rethrown.
 */
export async function withRecentSignIn<T>(
	action: () => Promise<T>,
	reverify: () => Promise<boolean>,
): Promise<RecentSignInOutcome<T>> {
	try {
		return { status: "done", value: await action() };
	} catch (error) {
		if (!isRecentSignInRequired(error)) throw error;
	}
	if (!(await reverify())) return { status: "cancelled" };
	return { status: "done", value: await action() };
}

/**
 * Whether a form that needs a recent sign-in (adding a passkey, changing the
 * email, linking an account) should confirm the user before it opens.
 *
 * TODO(AsterForge#861): the session does not expose `recent_until` yet, so
 * nothing is known ahead and the server's refusal drives the confirmation.
 * Once it does, read it here and call this before opening those forms.
 */
export function needsRecentSignIn(): boolean {
	return false;
}
