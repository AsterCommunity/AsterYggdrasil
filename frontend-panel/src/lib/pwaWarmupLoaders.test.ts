import { describe, expect, it } from "vitest";
import {
	adminRouteWarmupLoaders,
	loginSuccessPathWarmupLoaders,
	userRouteWarmupLoaders,
} from "./pwaWarmupLoaders";

const allLoaders = [
	...loginSuccessPathWarmupLoaders,
	...userRouteWarmupLoaders,
	...adminRouteWarmupLoaders,
];

describe("pwa warmup loaders", () => {
	it("defines unique route keys per queue with labels for every loader", () => {
		for (const queue of [
			loginSuccessPathWarmupLoaders,
			userRouteWarmupLoaders,
			adminRouteWarmupLoaders,
		]) {
			const keys = queue.map((loader) => loader.key);
			expect(new Set(keys).size).toBe(keys.length);
		}
		for (const loader of allLoaders) {
			expect(loader.key).toMatch(/^route:/);
			expect(loader.label.length).toBeGreaterThan(0);
			expect(typeof loader.load).toBe("function");
		}
	});

	it("covers login success, user, and admin route queues", () => {
		expect(loginSuccessPathWarmupLoaders.length).toBeGreaterThanOrEqual(4);
		expect(userRouteWarmupLoaders.length).toBeGreaterThan(
			loginSuccessPathWarmupLoaders.length,
		);
		expect(adminRouteWarmupLoaders.map((loader) => loader.key)).toContain(
			"route:admin-tasks",
		);
	});

	it("loads every warmup module successfully", async () => {
		const modules = await Promise.all(
			allLoaders.map((loader) => loader.load()),
		);
		for (const module of modules) {
			expect(module).toBeTruthy();
		}
	});
});
