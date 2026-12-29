import { lazy, Suspense } from "react";
import type { RouteAccessStateProps } from "@/router/RouteAccessStateContent";
import { PublicRouteFallback } from "@/router/RouteFallback";

const RouteAccessStateContent = lazy(() =>
	import("@/router/RouteAccessStateContent").then((module) => ({
		default: module.RouteAccessStateContent,
	})),
);

export function RouteAccessState(props: RouteAccessStateProps) {
	return (
		<Suspense fallback={<PublicRouteFallback />}>
			<RouteAccessStateContent {...props} />
		</Suspense>
	);
}
