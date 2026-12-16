import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { ApiError } from "@/services/http";
import { useAuthStore } from "@/stores/authStore";
import { setRecentSignIn } from "@/test/authState";
import { useRecentSignIn } from "./useRecentSignIn";

const authServiceMock = vi.hoisted(() => ({
	me: vi.fn(),
	finishPasskeyReverify: vi.fn(),
	listPasskeys: vi.fn(),
	reverify: vi.fn(),
	startPasskeyReverify: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
	error: vi.fn(),
	success: vi.fn(),
}));

const webAuthnMock = vi.hoisted(() => {
	class WebAuthnUnsupportedError extends Error {}
	class WebAuthnCancelledError extends Error {}
	return {
		getPasskeyCredential: vi.fn(),
		isWebAuthnSupported: vi.fn(),
		WebAuthnCancelledError,
		WebAuthnUnsupportedError,
	};
});

vi.mock("@/services/authService", () => ({
	authService: authServiceMock,
}));

vi.mock("@/lib/webauthn", () => webAuthnMock);

vi.mock("sonner", () => ({
	toast: toastMock,
}));

const recentSignInRequired = () =>
	new ApiError("auth.recent_sign_in_required", "confirm it's you");

/** Runs `action` through the hook and shows how it ended. */
function Harness({ action }: { action: () => Promise<string> }) {
	const { withRecentSignIn, reverifyDialog } = useRecentSignIn();
	const [result, setResult] = useState("idle");
	return (
		<>
			{reverifyDialog}
			<button
				type="button"
				onClick={() => {
					withRecentSignIn(action).then(
						(outcome) =>
							setResult(
								outcome.status === "done" ? outcome.value : "cancelled",
							),
						(error: unknown) => setResult(`failed: ${String(error)}`),
					);
				}}
			>
				Run
			</button>
			<output data-testid="result">{result}</output>
		</>
	);
}

function LocationProbe() {
	const location = useLocation();
	return (
		<output data-testid="location">
			{location.pathname}
			{location.search}
		</output>
	);
}

function renderHarness(action: () => Promise<string>) {
	return render(
		<MemoryRouter initialEntries={["/app/account/settings"]}>
			<LocationProbe />
			<Routes>
				<Route
					path="/app/account/settings"
					element={<Harness action={action} />}
				/>
				<Route path="/app/login" element={<div>login route</div>} />
			</Routes>
		</MemoryRouter>,
	);
}

async function openDialog() {
	fireEvent.click(screen.getByRole("button", { name: "Run" }));
	return screen.findByRole("dialog", { name: "Confirm it's you" });
}

describe("useRecentSignIn", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		setRecentSignIn();
		authServiceMock.me.mockResolvedValue({});
		webAuthnMock.isWebAuthnSupported.mockReturnValue(true);
		authServiceMock.listPasskeys.mockResolvedValue([]);
		authServiceMock.reverify.mockResolvedValue(undefined);
	});

	it("confirms with the password and retries the action once", async () => {
		const action = vi
			.fn()
			.mockRejectedValueOnce(recentSignInRequired())
			.mockResolvedValueOnce("linked");
		renderHarness(action);

		await openDialog();
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		await waitFor(() =>
			expect(screen.getByTestId("result")).toHaveTextContent("linked"),
		);
		expect(authServiceMock.reverify).toHaveBeenCalledWith("secret-password");
		expect(action).toHaveBeenCalledTimes(2);
		await waitFor(() =>
			expect(
				screen.queryByRole("dialog", { name: "Confirm it's you" }),
			).not.toBeInTheDocument(),
		);
	});

	it("confirms with a passkey when the user has one", async () => {
		authServiceMock.listPasskeys.mockResolvedValue([{ id: 1 }]);
		authServiceMock.startPasskeyReverify.mockResolvedValue({
			flow_id: "flow-9",
			public_key: { publicKey: { challenge: "c" } },
		});
		webAuthnMock.getPasskeyCredential.mockResolvedValue({ id: "cred" });
		authServiceMock.finishPasskeyReverify.mockResolvedValue(undefined);
		const action = vi
			.fn()
			.mockRejectedValueOnce(recentSignInRequired())
			.mockResolvedValueOnce("added");
		renderHarness(action);

		await openDialog();
		fireEvent.click(
			await screen.findByRole("button", { name: "Use a passkey" }),
		);

		await waitFor(() =>
			expect(screen.getByTestId("result")).toHaveTextContent("added"),
		);
		expect(webAuthnMock.getPasskeyCredential).toHaveBeenCalledWith({
			publicKey: { challenge: "c" },
		});
		expect(authServiceMock.finishPasskeyReverify).toHaveBeenCalledWith(
			"flow-9",
			{ id: "cred" },
		);
		expect(authServiceMock.reverify).not.toHaveBeenCalled();
		expect(action).toHaveBeenCalledTimes(2);
	});

	it("offers no passkey without one or without browser support", async () => {
		webAuthnMock.isWebAuthnSupported.mockReturnValue(false);
		authServiceMock.listPasskeys.mockResolvedValue([{ id: 1 }]);
		renderHarness(vi.fn().mockRejectedValue(recentSignInRequired()));

		await openDialog();

		expect(authServiceMock.listPasskeys).not.toHaveBeenCalled();
		expect(
			screen.queryByRole("button", { name: "Use a passkey" }),
		).not.toBeInTheDocument();
	});

	it("keeps the dialog open on a wrong password", async () => {
		authServiceMock.reverify.mockRejectedValue(
			new ApiError("auth.credentials_failed", "wrong"),
		);
		const action = vi.fn().mockRejectedValue(recentSignInRequired());
		renderHarness(action);

		await openDialog();
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "wrong-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		expect(
			await screen.findByText(
				"That did not confirm it's you. Check the password or passkey and try again.",
			),
		).toBeInTheDocument();
		expect(screen.getByTestId("result")).toHaveTextContent("idle");
		expect(action).toHaveBeenCalledTimes(1);
	});

	it("keeps the dialog open and says how long to wait when rate limited", async () => {
		authServiceMock.reverify
			.mockRejectedValueOnce(
				new ApiError("rate_limited", "Too Many Requests", {
					retryAfterSeconds: 8,
				}),
			)
			.mockRejectedValueOnce(new ApiError("rate_limited", "Too Many Requests"));
		const action = vi.fn().mockRejectedValue(recentSignInRequired());
		renderHarness(action);

		await openDialog();
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
		expect(
			await screen.findByText("Too many attempts. Try again in 8 seconds."),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
		expect(
			await screen.findByText("Too many attempts. Try again later."),
		).toBeInTheDocument();
		expect(
			screen.getByRole("dialog", { name: "Confirm it's you" }),
		).toBeInTheDocument();
		expect(screen.getByTestId("result")).toHaveTextContent("idle");
		expect(toastMock.error).not.toHaveBeenCalled();
	});

	it("abandons the action when the user cancels", async () => {
		const action = vi.fn().mockRejectedValue(recentSignInRequired());
		renderHarness(action);

		await openDialog();
		fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

		await waitFor(() =>
			expect(screen.getByTestId("result")).toHaveTextContent("cancelled"),
		);
		expect(action).toHaveBeenCalledTimes(1);
		expect(authServiceMock.reverify).not.toHaveBeenCalled();
	});

	it("sends an ended session to sign in and back", async () => {
		useAuthStore.setState({ isAuthenticated: true });
		authServiceMock.reverify.mockRejectedValue(
			new ApiError("auth.sign_in_again", "sign in again"),
		);
		const action = vi.fn().mockRejectedValue(recentSignInRequired());
		renderHarness(action);

		await openDialog();
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		expect(await screen.findByText("login route")).toBeInTheDocument();
		expect(screen.getByTestId("location")).toHaveTextContent(
			"/app/login?next=%2Fapp%2Faccount%2Fsettings",
		);
		expect(toastMock.error).toHaveBeenCalledWith(
			"Your session has ended. Sign in again.",
		);
		expect(useAuthStore.getState().isAuthenticated).toBe(false);
		expect(action).toHaveBeenCalledTimes(1);
	});

	it("runs the action without asking while the window has time left", async () => {
		const action = vi.fn().mockResolvedValue("added");
		renderHarness(action);

		fireEvent.click(screen.getByRole("button", { name: "Run" }));

		await waitFor(() =>
			expect(screen.getByTestId("result")).toHaveTextContent("added"),
		);
		expect(action).toHaveBeenCalledTimes(1);
		expect(
			screen.queryByRole("dialog", { name: "Confirm it's you" }),
		).not.toBeInTheDocument();
	});

	it.each([
		["the window is over", null],
		["less than a minute is left", 30],
	])(
		"asks before the action when %s, then runs it once",
		async (_case, secondsLeft) => {
			setRecentSignIn(secondsLeft);
			const action = vi.fn().mockResolvedValue("added");
			renderHarness(action);

			await openDialog();
			expect(action).not.toHaveBeenCalled();
			fireEvent.change(screen.getByLabelText("Password"), {
				target: { value: "secret-password" },
			});
			fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

			await waitFor(() =>
				expect(screen.getByTestId("result")).toHaveTextContent("added"),
			);
			expect(action).toHaveBeenCalledTimes(1);
		},
	);

	it("re-reads /auth/me after the user confirms", async () => {
		setRecentSignIn(null);
		const action = vi.fn().mockResolvedValue("added");
		renderHarness(action);

		await openDialog();
		fireEvent.change(screen.getByLabelText("Password"), {
			target: { value: "secret-password" },
		});
		fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

		await waitFor(() =>
			expect(screen.getByTestId("result")).toHaveTextContent("added"),
		);
		expect(authServiceMock.me).toHaveBeenCalledWith({ force: true });
		expect(authServiceMock.me.mock.invocationCallOrder[0]).toBeGreaterThan(
			authServiceMock.reverify.mock.invocationCallOrder[0] ?? 0,
		);
		expect(authServiceMock.me.mock.invocationCallOrder[0]).toBeLessThan(
			action.mock.invocationCallOrder[0] ?? 0,
		);
	});
});
