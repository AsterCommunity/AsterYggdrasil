import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "@/services/http";
import {
	forgetRecentSignIn,
	needsRecentSignIn,
	recordRecentSignIn,
	withRecentSignIn,
} from "./recentSignIn";

const recentSignInRequired = () =>
	new ApiError("auth.recent_sign_in_required", "confirm it's you");

const fresh = () => false;
const stale = () => true;

describe("withRecentSignIn", () => {
	it("runs the action once when the server accepts it", async () => {
		const action = vi.fn().mockResolvedValue("ok");
		const reverify = vi.fn();

		await expect(withRecentSignIn(action, reverify, fresh)).resolves.toEqual({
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

		await expect(withRecentSignIn(action, reverify, fresh)).resolves.toEqual({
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

		await expect(withRecentSignIn(action, reverify, fresh)).rejects.toBe(
			second,
		);
		expect(reverify).toHaveBeenCalledTimes(1);
		expect(action).toHaveBeenCalledTimes(2);
	});

	it("abandons the action when the user cancels", async () => {
		const action = vi.fn().mockRejectedValue(recentSignInRequired());
		const reverify = vi.fn().mockResolvedValue(false);

		await expect(withRecentSignIn(action, reverify, fresh)).resolves.toEqual({
			status: "cancelled",
		});
		expect(action).toHaveBeenCalledTimes(1);
	});

	it("rethrows other errors without asking", async () => {
		const failure = new ApiError("auth.sign_in_again", "sign in again");
		const action = vi.fn().mockRejectedValue(failure);
		const reverify = vi.fn();

		await expect(withRecentSignIn(action, reverify, fresh)).rejects.toBe(
			failure,
		);
		expect(reverify).not.toHaveBeenCalled();
	});

	it("asks first when the window is stale, then runs the action once", async () => {
		const action = vi.fn().mockResolvedValue("ok");
		const reverify = vi.fn().mockResolvedValue(true);

		await expect(withRecentSignIn(action, reverify, stale)).resolves.toEqual({
			status: "done",
			value: "ok",
		});
		expect(reverify).toHaveBeenCalledTimes(1);
		expect(reverify.mock.invocationCallOrder[0]).toBeLessThan(
			action.mock.invocationCallOrder[0] ?? 0,
		);
		expect(action).toHaveBeenCalledTimes(1);
	});

	it("does not start the action when the user cancels the question ahead", async () => {
		const action = vi.fn();
		const reverify = vi.fn().mockResolvedValue(false);

		await expect(withRecentSignIn(action, reverify, stale)).resolves.toEqual({
			status: "cancelled",
		});
		expect(action).not.toHaveBeenCalled();
	});

	it("asks only once when the server refuses after the question ahead", async () => {
		const refusal = recentSignInRequired();
		const action = vi.fn().mockRejectedValue(refusal);
		const reverify = vi.fn().mockResolvedValue(true);

		await expect(withRecentSignIn(action, reverify, stale)).rejects.toBe(
			refusal,
		);
		expect(reverify).toHaveBeenCalledTimes(1);
		expect(action).toHaveBeenCalledTimes(1);
	});
});

describe("needsRecentSignIn", () => {
	beforeEach(() => {
		vi.useFakeTimers();
		vi.setSystemTime(new Date("2026-12-16T12:00:00Z"));
		forgetRecentSignIn();
	});

	afterEach(() => {
		vi.useRealTimers();
		forgetRecentSignIn();
	});

	it("asks while nothing is known", () => {
		expect(needsRecentSignIn()).toBe(true);
	});

	it("does not ask while the window has time left", () => {
		recordRecentSignIn({
			now: "2026-12-16T12:00:00Z",
			recent_until: "2026-12-16T12:05:00Z",
		});

		expect(needsRecentSignIn()).toBe(false);
	});

	it("asks when less than a minute is left", () => {
		recordRecentSignIn({
			now: "2026-12-16T12:00:00Z",
			recent_until: "2026-12-16T12:00:59Z",
		});

		expect(needsRecentSignIn()).toBe(true);
	});

	it("asks once the time left runs down on this clock", () => {
		recordRecentSignIn({
			now: "2026-12-16T12:00:00Z",
			recent_until: "2026-12-16T12:05:00Z",
		});

		vi.advanceTimersByTime(3 * 60_000);
		expect(needsRecentSignIn()).toBe(false);
		vi.advanceTimersByTime(60_001);
		expect(needsRecentSignIn()).toBe(true);
	});

	it("asks when the server says the window is over", () => {
		recordRecentSignIn({ now: "2026-12-16T12:00:00Z", recent_until: null });

		expect(needsRecentSignIn()).toBe(true);
	});

	it("judges by the server's clock when this one differs", () => {
		// The server is an hour ahead of this browser: by this clock the window
		// ended long ago, by the server's it has five minutes left.
		recordRecentSignIn({
			now: "2026-12-16T13:00:00Z",
			recent_until: "2026-12-16T13:05:00Z",
		});
		expect(needsRecentSignIn()).toBe(false);

		// And an hour behind: by this clock the window is far away, by the
		// server's it is already within the last minute.
		recordRecentSignIn({
			now: "2026-12-16T11:00:00Z",
			recent_until: "2026-12-16T11:00:30Z",
		});
		expect(needsRecentSignIn()).toBe(true);
	});

	it("forgets the window when the account's cache is dropped", () => {
		recordRecentSignIn({
			now: "2026-12-16T12:00:00Z",
			recent_until: "2026-12-16T12:05:00Z",
		});
		forgetRecentSignIn();

		expect(needsRecentSignIn()).toBe(true);
	});
});
