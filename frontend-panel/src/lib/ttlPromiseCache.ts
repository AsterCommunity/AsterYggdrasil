export type TtlPromiseCacheEntry<Value> = {
	expiresAt: number;
	promise: Promise<Value>;
	/** False while the loader is still in flight. */
	settled: boolean;
};

/**
 * Small TTL cache for in-flight/fulfilled promises with in-flight
 * deduplication: concurrent `run` calls for the same key share one promise.
 * The TTL measures result freshness, not request duration — a pending entry
 * stays shareable until it settles, and only then starts its `ttlMs` clock.
 * A failed promise evicts itself so the next call retries.
 */
export class TtlPromiseCache<Value> {
	private readonly ttlMs: number;
	private readonly entries = new Map<string, TtlPromiseCacheEntry<Value>>();

	constructor(ttlMs: number) {
		this.ttlMs = ttlMs;
	}

	has(key: string): boolean {
		const entry = this.entries.get(key);
		return (
			entry !== undefined && (!entry.settled || entry.expiresAt > Date.now())
		);
	}

	run(key: string, promiseFactory: () => Promise<Value>, force = false) {
		if (!force) {
			const cached = this.entries.get(key);
			if (cached && (!cached.settled || cached.expiresAt > Date.now())) {
				return cached.promise;
			}
		}

		// The placeholder promise is overwritten synchronously right after the
		// factory call below, before `entry` becomes reachable through the map.
		const entry: TtlPromiseCacheEntry<Value> = {
			expiresAt: Number.POSITIVE_INFINITY,
			promise: Promise.resolve() as Promise<Value>,
			settled: false,
		};
		const promise = promiseFactory().then(
			(value) => {
				entry.settled = true;
				entry.expiresAt = Date.now() + this.ttlMs;
				return value;
			},
			(error: unknown) => {
				if (this.entries.get(key)?.promise === promise) {
					this.entries.delete(key);
				}
				throw error;
			},
		);
		entry.promise = promise;
		this.entries.set(key, entry);
		return promise;
	}

	clear() {
		this.entries.clear();
	}

	/** Drops one key so the next `run` fetches fresh data. */
	invalidate(key: string) {
		this.entries.delete(key);
	}
}
