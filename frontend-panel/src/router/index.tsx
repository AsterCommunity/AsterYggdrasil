import { createBrowserRouter } from "react-router-dom";
import { lazyWithPreload } from "@/lib/lazyWithPreload";
import ErrorPage from "@/pages/ErrorPage";
import { AuthenticatedGate } from "@/router/AuthenticatedGate";
import { accountRoutes } from "@/router/accountRoutes";
import { adminRoutes } from "@/router/adminRoutes";
import { authRoutes } from "@/router/authRoutes";
import { InitializedGate, UninitializedGate } from "@/router/InitGate";
import { publicRoutes } from "@/router/publicRoutes";
import { accountPaths, publicPaths } from "@/router/routePaths";
import { authElement, publicElement } from "@/router/routeSuspense";

const InitPage = lazyWithPreload(() => import("@/pages/InitPage"));
const ForcePasswordChangePage = lazyWithPreload(
	() => import("@/pages/ForcePasswordChangePage"),
);

export const router = createBrowserRouter([
	{
		path: publicPaths.init,
		element: <UninitializedGate />,
		errorElement: <ErrorPage />,
		children: [{ index: true, element: publicElement(<InitPage />) }],
	},
	{
		element: <InitializedGate />,
		errorElement: <ErrorPage />,
		children: [
			...publicRoutes,
			...authRoutes,
			{
				element: <AuthenticatedGate />,
				children: [
					{
						path: accountPaths.forcePasswordChange,
						element: authElement(<ForcePasswordChangePage />),
					},
					...accountRoutes,
					...adminRoutes,
				],
			},
		],
	},
]);
