import type { RouteObject } from "react-router-dom";
import { lazyWithPreload } from "@/lib/lazyWithPreload";
import { GuestOnlyGate } from "@/router/GuestOnlyGate";
import { publicPaths } from "@/router/routePaths";
import { authElement } from "@/router/routeSuspense";

const LoginPage = lazyWithPreload(() => import("@/pages/LoginPage"));
const RegisterPage = lazyWithPreload(
	() => import("@/pages/auth/register-page/RegisterPage"),
);
const InvitePage = lazyWithPreload(() => import("@/pages/InvitePage"));
const ActivateAccountPage = lazyWithPreload(
	() => import("@/pages/ActivateAccountPage"),
);
const ResetPasswordPage = lazyWithPreload(
	() => import("@/pages/ResetPasswordPage"),
);

export const authRoutes = [
	{
		path: publicPaths.login,
		element: <GuestOnlyGate />,
		children: [{ index: true, element: authElement(<LoginPage />) }],
	},
	{
		path: publicPaths.register,
		element: <GuestOnlyGate />,
		children: [{ index: true, element: authElement(<RegisterPage />) }],
	},
	{
		path: publicPaths.activate,
		element: <GuestOnlyGate />,
		children: [{ index: true, element: authElement(<ActivateAccountPage />) }],
	},
	{
		path: publicPaths.invite,
		element: <GuestOnlyGate />,
		children: [{ index: true, element: authElement(<InvitePage />) }],
	},
	{
		path: publicPaths.resetPassword,
		element: <GuestOnlyGate />,
		children: [{ index: true, element: authElement(<ResetPasswordPage />) }],
	},
] satisfies RouteObject[];
