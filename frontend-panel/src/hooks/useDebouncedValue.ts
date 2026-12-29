import { useEffect, useState } from "react";
import { createDebouncedTask } from "@/lib/debounce";

/**
 * Debounces a rapidly changing value: the returned value only follows
 * `value` after it has stayed unchanged for `delayMs`. The initial render
 * returns `value` immediately so callers reading URL-derived state do not
 * trigger a second load on mount.
 */
export function useDebouncedValue<T>(value: T, delayMs = 350): T {
	const [debounced, setDebounced] = useState(value);

	useEffect(() => {
		const task = createDebouncedTask(delayMs);
		task.schedule(() => setDebounced(value));
		return task.cancel;
	}, [delayMs, value]);

	return debounced;
}
