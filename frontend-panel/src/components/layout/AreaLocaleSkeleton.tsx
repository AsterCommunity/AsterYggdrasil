import { Skeleton } from "@/components/ui/skeleton";

/**
 * Neutral area placeholder shown while a route area waits for its deferred
 * locale files. Deliberately layout-agnostic (no sidebar/page shape): the
 * same block serves the account and admin areas. Pure Skeleton semantics —
 * no spinner — per the frontend loading-state rules.
 */
export function AreaLocaleSkeleton() {
	return (
		<div
			aria-busy="true"
			className="mx-auto flex w-full max-w-5xl flex-1 flex-col gap-6 px-4 py-8 sm:px-6"
			data-slot="area-locale-skeleton"
		>
			<Skeleton className="h-8 w-64" />
			<Skeleton className="h-4 w-96 max-w-full" />
			<div className="grid gap-4 sm:grid-cols-2">
				<Skeleton className="h-36 rounded-xl" />
				<Skeleton className="h-36 rounded-xl" />
			</div>
			<Skeleton className="h-64 rounded-xl" />
		</div>
	);
}
