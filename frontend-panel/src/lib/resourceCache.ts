export type ResourceCacheOptions = {
	/** How long a settled value stays fresh. Use `Number.POSITIVE_INFINITY` for session-scoped caches. */
	ttlMs: number;
	/** Maximum number of keys kept; the least recently used keys are evicted first. */
	maxEntries?: number;
};

export type ResourceCacheLoadOptions = {
	force?: boolean;
	signal?: AbortSignal;
};

export type ResourceCacheInvalidateOptions = {
	/**
	 * Abort an in-flight load when detaching it (default). Pass `false` when the
	 * pending request is itself waiting on the invalidation's side effect (for
	 * example a `/auth/me` waiting on the token refresh that drops its cache).
	 */
	abortInFlight?: boolean;
};

type ResourceEntry<Value> = {
	controller: AbortController;
	consumers: Set<symbol>;
	loadedAt: number;
	promise: Promise<Value>;
	settled: boolean;
	value: Value | undefined;
};

function abortError() {
	return new DOMException("Aborted", "AbortError");
}

/**
 * Shared TTL cache for asynchronous reads with:
 * - in-flight deduplication for equal keys,
 * - consumer-level abort: one consumer leaving does not cancel the request
 *   while another consumer still waits, and the last consumer leaving aborts
 *   the underlying request,
 * - bounded LRU capacity, explicit `force` refresh, and targeted invalidation.
 *
 * A failed request evicts itself so the next caller retries; a pending entry
 * stays shareable regardless of the TTL, and the freshness clock starts when
 * the request settles.
 */
export class ResourceCache<Value> {
	private readonly ttlMs: number;
	private readonly maxEntries: number;
	private readonly entries = new Map<string, ResourceEntry<Value>>();

	constructor({
		maxEntries = Number.POSITIVE_INFINITY,
		ttlMs,
	}: ResourceCacheOptions) {
		this.ttlMs = ttlMs;
		this.maxEntries = maxEntries;
	}

	has(key: string): boolean {
		const entry = this.entries.get(key);
		if (!entry || entry.controller.signal.aborted) return false;
		return !entry.settled || entry.loadedAt + this.ttlMs > Date.now();
	}

	load(
		key: string,
		loader: (signal: AbortSignal) => Promise<Value>,
		options: ResourceCacheLoadOptions = {},
	): Promise<Value> {
		const { force = false, signal } = options;
		if (signal?.aborted) return Promise.reject(abortError());

		let entry = this.entries.get(key);
		if (
			force ||
			!entry ||
			entry.controller.signal.aborted ||
			(entry.settled && entry.loadedAt + this.ttlMs <= Date.now())
		) {
			if (entry && !entry.settled && entry.consumers.size === 0) {
				entry.controller.abort();
			}
			entry = this.createEntry(key, loader);
		}
		this.touch(key, entry);
		return this.consume(key, entry, signal);
	}

	/** Seeds a settled value (for example after a mutation returns the updated row). */
	set(key: string, value: Value) {
		const existing = this.entries.get(key);
		if (existing && !existing.settled) existing.controller.abort();
		const entry: ResourceEntry<Value> = {
			controller: new AbortController(),
			consumers: new Set(),
			loadedAt: Date.now(),
			promise: Promise.resolve(value),
			settled: true,
			value,
		};
		this.entries.set(key, entry);
		this.evictOverflow(key);
	}

	/**
	 * Applies an optimistic/local mutation to a fresh settled value. Returns
	 * false when there is no usable cached value so callers can leave the
	 * cache empty instead of seeding an incomplete snapshot.
	 */
	update(key: string, updater: (current: Value) => Value): boolean {
		const entry = this.entries.get(key);
		if (!entry?.settled || entry.loadedAt + this.ttlMs <= Date.now()) {
			return false;
		}
		const next = updater(entry.value as Value);
		entry.value = next;
		entry.promise = Promise.resolve(next);
		this.touch(key, entry);
		return true;
	}

	/**
	 * Drops one key. An in-flight request is aborted by default so stale data
	 * cannot commit; `abortInFlight: false` detaches it instead, letting the
	 * caller keep awaiting a request that the invalidation depends on.
	 */
	invalidate(key: string, options: ResourceCacheInvalidateOptions = {}) {
		const entry = this.entries.get(key);
		if (!entry) return;
		this.entries.delete(key);
		if (!entry.settled && options.abortInFlight !== false) {
			entry.controller.abort();
		}
	}

	clear() {
		const entries = [...this.entries.values()];
		this.entries.clear();
		for (const entry of entries) {
			if (!entry.settled) entry.controller.abort();
		}
	}

	private createEntry(
		key: string,
		loader: (signal: AbortSignal) => Promise<Value>,
	): ResourceEntry<Value> {
		const controller = new AbortController();
		const entry: ResourceEntry<Value> = {
			controller,
			consumers: new Set(),
			loadedAt: 0,
			promise: Promise.resolve() as Promise<Value>,
			settled: false,
			value: undefined,
		};
		let source: Promise<Value>;
		try {
			source = Promise.resolve(loader(controller.signal));
		} catch (error) {
			source = Promise.reject(error);
		}
		const aborted = new Promise<never>((_, reject) => {
			if (controller.signal.aborted) {
				reject(abortError());
				return;
			}
			controller.signal.addEventListener("abort", () => reject(abortError()), {
				once: true,
			});
		});
		const promise = Promise.race([source, aborted]).then(
			(value) => {
				entry.loadedAt = Date.now();
				entry.settled = true;
				entry.value = value;
				return value;
			},
			(error: unknown) => {
				if (this.entries.get(key) === entry) this.entries.delete(key);
				throw error;
			},
		);
		entry.promise = promise;
		this.entries.set(key, entry);
		this.evictOverflow(key);
		return entry;
	}

	private consume(
		key: string,
		entry: ResourceEntry<Value>,
		signal: AbortSignal | undefined,
	): Promise<Value> {
		const consumer = Symbol();
		entry.consumers.add(consumer);
		return new Promise<Value>((resolve, reject) => {
			let active = true;
			const release = () => {
				if (!active) return false;
				active = false;
				signal?.removeEventListener("abort", onAbort);
				entry.consumers.delete(consumer);
				return true;
			};
			const onAbort = () => {
				if (!release()) return;
				if (!entry.settled && entry.consumers.size === 0) {
					entry.controller.abort();
					if (this.entries.get(key) === entry) this.entries.delete(key);
				}
				reject(abortError());
			};
			signal?.addEventListener("abort", onAbort, { once: true });
			entry.promise.then(
				(value) => {
					if (release()) resolve(value);
				},
				(error: unknown) => {
					if (release()) reject(error);
				},
			);
		});
	}

	private touch(key: string, entry: ResourceEntry<Value>) {
		if (this.entries.get(key) !== entry) return;
		this.entries.delete(key);
		this.entries.set(key, entry);
	}

	private evictOverflow(keepKey?: string) {
		while (this.entries.size > this.maxEntries) {
			const oldestKey = this.entries.keys().next().value;
			if (oldestKey === undefined || oldestKey === keepKey) return;
			const oldest = this.entries.get(oldestKey);
			this.entries.delete(oldestKey);
			if (oldest && !oldest.settled && oldest.consumers.size === 0) {
				oldest.controller.abort();
			}
		}
	}
}
