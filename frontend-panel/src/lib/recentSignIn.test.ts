import { describe, expect, it, vi } from "vitest";
import { ApiError } from "@/services/http";
import { withRecentSignIn } from "./recentSignIn";

const recentSignInRequired = () =>
	new ApiError("auth.recent_sign_in_required", "confirm it's you");

describe("withRecentSignIn", () => {
	it("runs the action once when the server accepts it", async () => {
		const action = vi.fn().mockResolvedValue("ok");
		const reverify = vi.fn();

		await expect(withRecentSignIn(action, reverify)).resolves.toEqual({
			status: "done",
			value: "ok",
		});
		expect(action).toHaveBeenCalledTimes(1);
		expect(reverify).not.toHaveBeenCalled();
	});

	it("confirms the user and retries the action once", async () => {
		const action = vi
			.fn()
			.mockRejectedValueOnce(recentSignInRequired())
			.mockResolvedValueOnce("ok");
		const reverify = vi.fn().mockResolvedValue(true);

		await expect(withRecentSignIn(action, reverify)).resolves.toEqual({
			status: "done",
			value: "ok",
		});
		expect(reverify).toHaveBeenCalledTimes(1);
		expect(action).toHaveBeenCalledTimes(2);
	});

	it("rethrows a second refusal instead of asking again", async () => {
		const second = recentSignInRequired();
		const action = vi
			.fn()
			.mockRejectedValueOnce(recentSignInRequired())
			.mockRejectedValueOnce(second);
		const reverify = vi.fn().mockResolvedValue(true);

		await expect(withRecentSignIn(action, reverify)).rejects.toBe(second);
		expect(reverify).toHaveBeenCalledTimes(1);
		expect(action).toHaveBeenCalledTimes(2);
	});

	it("abandons the action when the user cancels", async () => {
		const action = vi.fn().mockRejectedValue(recentSignInRequired());
		const reverify = vi.fn().mockResolvedValue(false);

		await expect(withRecentSignIn(action, reverify)).resolves.toEqual({
			status: "cancelled",
		});
		expect(action).toHaveBeenCalledTimes(1);
	});

	it("rethrows other errors without asking", async () => {
		const failure = new ApiError("auth.sign_in_again", "sign in again");
		const action = vi.fn().mockRejectedValue(failure);
		const reverify = vi.fn();

		await expect(withRecentSignIn(action, reverify)).rejects.toBe(failure);
		expect(reverify).not.toHaveBeenCalled();
	});
});
