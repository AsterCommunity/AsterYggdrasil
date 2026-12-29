import {
	type Dispatch,
	type SetStateAction,
	useCallback,
	useEffect,
	useRef,
	useState,
} from "react";
import { getApiErrorMessage } from "@/hooks/useApiError";
import { isRequestCanceled } from "@/services/http";

export type ResourceQueryOptions<Value> = {
	/** Values the request depends on; a signature change aborts and reloads. */
	deps: readonly unknown[];
	/** Clear data when the request fails (for entity/detail reads). */
	clearOnError?: boolean;
	/** When false the query is idle and clears its state. */
	enabled?: boolean;
	load: (args: { force: boolean; signal: AbortSignal }) => Promise<Value>;
	onError?: (error: unknown) => void;
};

export type ResourceQueryResult<Value> = {
	data: Value | null;
	error: string | null;
	loading: boolean;
	/** Reloads with force so cached readers bypass their current TTL entry. */
	reload: () => Promise<Value | null>;
	setData: Dispatch<SetStateAction<Value | null>>;
};

/**
 * Shared one-shot read request owner. Parameter changes and unmounts abort
 * the previous request, stale responses are discarded by generation, canceled
 * errors never reach state or `onError`, and manual reloads pass `force` to
 * the loader so resource caches refresh instead of serving stale values.
 */
export function useResourceQuery<Value>({
	clearOnError = false,
	deps,
	enabled = true,
	load,
	onError,
}: ResourceQueryOptions<Value>): ResourceQueryResult<Value> {
	const [data, setData] = useState<Value | null>(null);
	const [loading, setLoading] = useState(enabled);
	const [error, setError] = useState<string | null>(null);
	const depsSignature = JSON.stringify(deps);
	const loadRef = useRef(load);
	const onErrorRef = useRef(onError);
	const clearOnErrorRef = useRef(clearOnError);
	const generationRef = useRef(0);
	const controllerRef = useRef<AbortController | null>(null);
	const lastSignatureRef = useRef<string | null>(null);
	loadRef.current = load;
	onErrorRef.current = onError;
	clearOnErrorRef.current = clearOnError;

	const run = useCallback(async (force: boolean) => {
		const generation = ++generationRef.current;
		controllerRef.current?.abort();
		const controller = new AbortController();
		controllerRef.current = controller;
		setLoading(true);
		setError(null);
		try {
			const result = await loadRef.current({
				force,
				signal: controller.signal,
			});
			if (generation !== generationRef.current) return null;
			setData(result);
			return result;
		} catch (caught) {
			if (generation !== generationRef.current || isRequestCanceled(caught)) {
				return null;
			}
			if (clearOnErrorRef.current) setData(null);
			setError(getApiErrorMessage(caught));
			onErrorRef.current?.(caught);
			return null;
		} finally {
			if (generation === generationRef.current) {
				if (controllerRef.current === controller) {
					controllerRef.current = null;
				}
				setLoading(false);
			}
		}
	}, []);

	useEffect(() => {
		if (!enabled) {
			generationRef.current += 1;
			controllerRef.current?.abort();
			controllerRef.current = null;
			lastSignatureRef.current = depsSignature;
			setData(null);
			setError(null);
			setLoading(false);
			return;
		}
		if (lastSignatureRef.current !== depsSignature) {
			lastSignatureRef.current = depsSignature;
			setData(null);
		}
		void run(false);
		return () => {
			generationRef.current += 1;
			controllerRef.current?.abort();
			controllerRef.current = null;
		};
	}, [depsSignature, enabled, run]);

	const reload = useCallback(() => run(true), [run]);

	return { data, error, loading, reload, setData };
}
