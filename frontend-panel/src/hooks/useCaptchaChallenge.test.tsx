import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const issueCaptcha = vi.hoisted(() => vi.fn());

vi.mock("@/services/authService", () => ({
	authService: { issueCaptcha },
}));

import { useCaptchaChallenge } from "./useCaptchaChallenge";

describe("useCaptchaChallenge", () => {
	beforeEach(() => {
		issueCaptcha.mockReset();
		issueCaptcha.mockResolvedValue({
			challenge_id: "challenge-1",
			image_base64: "data:image/png;base64,abc",
		});
	});

	it("does nothing while disabled and clears state when disabled later", async () => {
		const { result, rerender } = renderHook(
			({ enabled }: { enabled: boolean }) => useCaptchaChallenge(enabled),
			{ initialProps: { enabled: false } },
		);
		expect(issueCaptcha).not.toHaveBeenCalled();
		expect(result.current.challengeId).toBeNull();

		rerender({ enabled: true });
		await waitFor(() => expect(result.current.challengeId).toBe("challenge-1"));
		act(() => result.current.setAnswer("ab12"));

		rerender({ enabled: false });
		await waitFor(() => {
			expect(result.current).toMatchObject({
				answer: "",
				challengeId: null,
				error: null,
				imageBase64: null,
				loading: false,
			});
		});
	});

	it("loads, refreshes and keeps answer edits in sync", async () => {
		const { result } = renderHook(() => useCaptchaChallenge(true));
		await waitFor(() =>
			expect(result.current).toMatchObject({
				challengeId: "challenge-1",
				imageBase64: "data:image/png;base64,abc",
				loading: false,
			}),
		);

		act(() => result.current.setAnswer("abc"));
		expect(result.current.answer).toBe("abc");

		issueCaptcha.mockResolvedValueOnce({
			challenge_id: "challenge-2",
			image_base64: "data:image/png;base64,def",
		});
		act(() => void result.current.refresh());
		await waitFor(() =>
			expect(result.current).toMatchObject({
				answer: "",
				challengeId: "challenge-2",
				imageBase64: "data:image/png;base64,def",
				loading: false,
			}),
		);
	});

	it("reports error messages and non-error failures", async () => {
		issueCaptcha.mockRejectedValueOnce(new Error("captcha failed"));
		const { result } = renderHook(() => useCaptchaChallenge(true));
		await waitFor(() =>
			expect(result.current).toMatchObject({
				error: "captcha failed",
				challengeId: null,
				imageBase64: null,
				loading: false,
			}),
		);

		issueCaptcha.mockRejectedValueOnce("not an error");
		act(() => void result.current.refresh());
		await waitFor(() =>
			expect(result.current.error).toBe("captcha load failed"),
		);
	});
});
