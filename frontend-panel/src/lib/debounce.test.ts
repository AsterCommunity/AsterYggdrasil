import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createDebouncedTask } from "./debounce";

describe("createDebouncedTask", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	it("runs only the latest scheduled task after the delay", () => {
		const task = createDebouncedTask(250);
		const first = vi.fn();
		const second = vi.fn();

		task.schedule(first);
		vi.advanceTimersByTime(200);
		task.schedule(second);

		vi.advanceTimersByTime(249);
		expect(first).not.toHaveBeenCalled();
		expect(second).not.toHaveBeenCalled();

		vi.advanceTimersByTime(1);
		expect(first).not.toHaveBeenCalled();
		expect(second).toHaveBeenCalledTimes(1);
	});

	it("cancels a pending task", () => {
		const task = createDebouncedTask(100);
		const callback = vi.fn();

		task.schedule(callback);
		task.cancel();
		vi.advanceTimersByTime(1_000);

		expect(callback).not.toHaveBeenCalled();
	});

	it("does not cancel a task that is already running", () => {
		const task = createDebouncedTask(100);
		const callback = vi.fn();

		task.schedule(callback);
		vi.advanceTimersByTime(100);
		expect(callback).toHaveBeenCalledTimes(1);

		task.cancel();
		expect(callback).toHaveBeenCalledTimes(1);
	});
});
