import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const renderMock = vi.hoisted(() => vi.fn());
const createRootMock = vi.hoisted(() => vi.fn(() => ({ render: renderMock })));

vi.mock("react-dom/client", () => ({
	createRoot: createRootMock,
}));

vi.mock("./App", () => ({
	default: () => <div data-testid="mock-app" />,
}));

vi.mock("./i18n", () => ({}));

vi.mock("./index.css", () => ({}));

beforeEach(() => {
	vi.resetModules();
	createRootMock.mockClear();
	renderMock.mockClear();
	document.body.innerHTML = "";
});

afterEach(() => {
	document.body.innerHTML = "";
});

describe("main entry", () => {
	it("mounts the app into the root element and removes the boot spinner", async () => {
		const root = document.createElement("div");
		root.id = "root";
		const spinner = document.createElement("div");
		spinner.setAttribute(
			["data", "asteryggdrasil", "boot", "loading"].join("-"),
			"",
		);
		root.append(spinner);
		document.body.append(root);

		await import("./main");

		expect(spinner.isConnected).toBe(false);
		expect(createRootMock).toHaveBeenCalledWith(root);
		expect(renderMock).toHaveBeenCalledTimes(1);
	});

	it("throws when the root element is missing", async () => {
		await expect(import("./main")).rejects.toThrow("Root element not found");
		expect(createRootMock).not.toHaveBeenCalled();
	});
});
