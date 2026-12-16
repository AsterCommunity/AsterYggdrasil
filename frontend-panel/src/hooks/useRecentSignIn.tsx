import { useCallback, useEffect, useRef, useState } from "react";
import { ReverifyDialog } from "@/components/auth/ReverifyDialog";
import { type RecentSignInOutcome, withRecentSignIn } from "@/lib/recentSignIn";

/**
 * Runs actions that may need a recent sign-in: on
 * `auth.recent_sign_in_required` it opens the "confirm it's you" dialog and
 * retries the action once after the user confirms. Render `reverifyDialog`
 * in the calling component.
 */
export function useRecentSignIn() {
	const [open, setOpen] = useState(false);
	const pending = useRef<((verified: boolean) => void) | null>(null);

	const settle = useCallback((verified: boolean) => {
		const resolve = pending.current;
		pending.current = null;
		setOpen(false);
		resolve?.(verified);
	}, []);

	const reverify = useCallback(
		() =>
			new Promise<boolean>((resolve) => {
				pending.current?.(false);
				pending.current = resolve;
				setOpen(true);
			}),
		[],
	);

	// A caller that unmounts mid-confirmation abandons its action.
	useEffect(
		() => () => {
			pending.current?.(false);
			pending.current = null;
		},
		[],
	);

	const run = useCallback(
		<T,>(action: () => Promise<T>): Promise<RecentSignInOutcome<T>> =>
			withRecentSignIn(action, reverify),
		[reverify],
	);

	return {
		withRecentSignIn: run,
		reverifyDialog: (
			<ReverifyDialog
				open={open}
				onVerified={() => settle(true)}
				onCancel={() => settle(false)}
			/>
		),
	};
}
