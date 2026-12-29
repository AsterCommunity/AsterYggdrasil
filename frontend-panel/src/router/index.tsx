import { Suspense } from "react";
import {
	createBrowserRouter,
	Navigate,
	type RouteObject,
} from "react-router-dom";
import { lazyWithPreload } from "@/lib/lazyWithPreload";
import { AuthenticatedGate } from "@/router/AuthenticatedGate";
import { accountRoutes } from "@/router/accountRoutes";
import { adminRoutes } from "@/router/adminRoutes";
import { authRoutes } from "@/router/authRoutes";
import { InitializedGate, UninitializedGate } from "@/router/InitGate";
import { Loading } from "@/router/Loading";
import { publicRoutes } from "@/router/publicRoutes";
import { APP_BASE_PATH, accountPaths, publicPaths } from "@/router/routePaths";
import { authElement, publicElement } from "@/router/routeSuspense";

const ErrorPage = lazyWithPreload(() => import("@/pages/ErrorPage"));
const errorElement = (
	<Suspense fallback={<Loading />}>
		<ErrorPage />
	</Suspense>
);
const InitPage = lazyWithPreload(() => import("@/pages/InitPage"));
const EmailChangeConfirmPage = lazyWithPreload(
	() => import("@/pages/EmailChangeConfirmPage"),
);
const ForcePasswordChangePage = lazyWithPreload(
	() => import("@/pages/ForcePasswordChangePage"),
);
const AccessReviewPage = lazyWithPreload(
	() => import("@/pages/AccessReviewPage"),
);
const ExternalAuthConfirmEmailPage = lazyWithPreload(
	() => import("@/pages/ExternalAuthConfirmEmailPage"),
);
const ExternalAuthLinkPage = lazyWithPreload(
	() => import("@/pages/ExternalAuthLinkPage"),
);

/**
 * Route tree. Paths under `/app` are the app; `/` is the public home page
 * the server serves from this bundle in the built-in landing mode. There is
 * no 404 page: unknown app routes go to `/app`, anything else to `/`.
 */
export const appRoutes: RouteObject[] = [
	{
		path: publicPaths.init,
		element: <UninitializedGate />,
		errorElement,
		children: [{ index: true, element: publicElement(<InitPage />) }],
	},
	{
		element: <InitializedGate />,
		errorElement,
		children: [
			...publicRoutes,
			...authRoutes,
			// An external sign-in's mail step and link page work signed in or out: each page
			// decides from the session itself.
			{
				path: publicPaths.externalAuthConfirmEmail,
				element: authElement(<ExternalAuthConfirmEmailPage />),
			},
			{
				path: publicPaths.externalAuthLink,
				element: authElement(<ExternalAuthLinkPage />),
			},
			{
				element: <AuthenticatedGate />,
				children: [
					{
						path: accountPaths.forcePasswordChange,
						element: authElement(<ForcePasswordChangePage />),
					},
					{
						path: accountPaths.accessReview,
						element: authElement(<AccessReviewPage />),
					},
					{
						path: accountPaths.emailChangeConfirm,
						element: authElement(<EmailChangeConfirmPage />),
					},
					...accountRoutes,
					...adminRoutes,
				],
			},
			{
				path: APP_BASE_PATH,
				element: <Navigate to={accountPaths.home} replace />,
			},
			{
				path: `${APP_BASE_PATH}/*`,
				element: <Navigate to={APP_BASE_PATH} replace />,
			},
			{ path: "*", element: <Navigate to={publicPaths.home} replace /> },
		],
	},
];

export const router = createBrowserRouter(appRoutes);
