import {
	act,
	fireEvent,
	render,
	screen,
	waitFor,
} from "@testing-library/react";
import { renderToString } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n";
import { i18next } from "@/i18n";
import { adminConfigService } from "@/services/adminService";
import { deferred } from "@/test/deferred";
import type { ExecuteConfigActionResponse, SystemConfig } from "@/types/api";
import { CaptchaPreviewPanel } from "./CaptchaPreviewPanel";
import type { DraftValue } from "./settingsDraft";

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminConfigService: {
			...actual.adminConfigService,
			previewCaptcha: vi.fn(),
		},
	};
});

const previewCaptchaMock = vi.mocked(adminConfigService.previewCaptcha);

function config(
	overrides: Pick<SystemConfig, "key" | "value" | "value_type"> &
		Partial<SystemConfig>,
): SystemConfig {
	return {
		category: "auth.captcha",
		description: "",
		id: 1,
		is_sensitive: false,
		namespace: "auth",
		requires_restart: false,
		source: "system",
		updated_at: "2026-06-18T00:00:00.000Z",
		updated_by: null,
		visibility: "private",
		...overrides,
	};
}

function draft(overrides: Partial<DraftValue> = {}): DraftValue {
	return { array: [], arrayRows: [], text: "", ...overrides };
}

const imageResponse: ExecuteConfigActionResponse = {
	message: "ok",
	value: "data:image/png;base64,AAAA",
};

describe("CaptchaPreviewPanel", () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		previewCaptchaMock.mockReset();
		await i18next.changeLanguage("en-US");
	});

	it("starts in the loading state before mount effects run", () => {
		const html = renderToString(
			<CaptchaPreviewPanel
				configs={[
					config({
						key: "auth_captcha_enabled",
						value: "true",
						value_type: "boolean",
					}),
				]}
				drafts={{}}
			/>,
		);

		expect(html).toContain('data-slot="skeleton"');
		expect(html).not.toContain("Verification image failed to load");
	});

	it("shows a skeleton while loading and then renders the preview image", async () => {
		const pending = deferred<ExecuteConfigActionResponse>();
		previewCaptchaMock.mockReturnValueOnce(pending.promise);

		render(
			<CaptchaPreviewPanel
				configs={[
					config({
						key: "auth_captcha_enabled",
						value: "true",
						value_type: "boolean",
					}),
				]}
				drafts={{}}
			/>,
		);

		expect(screen.getByText("Current captcha preview")).toBeInTheDocument();
		expect(
			screen.getByText(
				"Generated from the currently saved configuration. Unsaved changes are not included.",
			),
		).toBeInTheDocument();
		expect(
			document.querySelector('[data-slot="skeleton"]'),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("img", { name: "Visual verification code" }),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Refresh preview" }),
		).toBeDisabled();
		expect(previewCaptchaMock).toHaveBeenCalledWith({
			auth_captcha_enabled: "true",
		});

		await act(async () => {
			pending.resolve(imageResponse);
		});

		const image = await screen.findByRole("img", {
			name: "Visual verification code",
		});
		expect(image).toHaveAttribute("src", "data:image/png;base64,AAAA");
		expect(
			document.querySelector('[data-slot="skeleton"]'),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Refresh preview" }),
		).toBeEnabled();
	});

	it("builds preview values from configs and drafts and refreshes manually", async () => {
		previewCaptchaMock.mockResolvedValue(imageResponse);
		const configs = [
			config({
				key: "auth_captcha_enabled",
				value: "true",
				value_type: "boolean",
			}),
			config({
				key: "auth_captcha_preset",
				value: "balanced",
				value_type: "string",
			}),
			config({
				key: "auth_captcha_origins",
				value: ["old", "x"],
				value_type: "string_array",
			}),
			config({
				key: "untouched_key",
				value: "keep",
				value_type: "string",
			}),
			config({
				key: "auth_captcha_flag",
				value: "true",
				value_type: "boolean",
			}),
		];
		const drafts: Record<string, DraftValue> = {
			auth_captcha_enabled: draft({ text: "false" }),
			auth_captcha_preset: draft({ text: "hardened" }),
			auth_captcha_origins: draft({
				array: [" a ", "", " b "],
				text: "ignored",
			}),
		};
		const { rerender } = render(
			<CaptchaPreviewPanel configs={configs} drafts={drafts} />,
		);

		expect(
			await screen.findByRole("img", { name: "Visual verification code" }),
		).toBeInTheDocument();
		expect(previewCaptchaMock).toHaveBeenCalledTimes(1);
		expect(previewCaptchaMock).toHaveBeenCalledWith({
			auth_captcha_enabled: "false",
			auth_captcha_origins: ["a", "b"],
			auth_captcha_preset: "hardened",
			auth_captcha_flag: "true",
			untouched_key: "keep",
		});

		rerender(
			<CaptchaPreviewPanel
				configs={configs}
				drafts={{
					...drafts,
					auth_captcha_preset: draft({ text: "readable" }),
				}}
			/>,
		);
		expect(previewCaptchaMock).toHaveBeenCalledTimes(1);

		fireEvent.click(screen.getByRole("button", { name: "Refresh preview" }));
		await waitFor(() => expect(previewCaptchaMock).toHaveBeenCalledTimes(2));
		expect(previewCaptchaMock).toHaveBeenLastCalledWith({
			auth_captcha_enabled: "false",
			auth_captcha_origins: ["a", "b"],
			auth_captcha_preset: "readable",
			auth_captcha_flag: "true",
			untouched_key: "keep",
		});
	});

	it("replaces the image with a skeleton while refreshing", async () => {
		const pending = deferred<ExecuteConfigActionResponse>();
		previewCaptchaMock
			.mockResolvedValueOnce(imageResponse)
			.mockReturnValueOnce(pending.promise);
		render(
			<CaptchaPreviewPanel
				configs={[config({ key: "k", value: "v", value_type: "string" })]}
				drafts={{}}
			/>,
		);
		expect(
			await screen.findByRole("img", { name: "Visual verification code" }),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "Refresh preview" }));
		expect(
			document.querySelector('[data-slot="skeleton"]'),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("img", { name: "Visual verification code" }),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Refresh preview" }),
		).toBeDisabled();

		await act(async () => {
			pending.resolve({
				message: "ok",
				value: "data:image/png;base64,BBBB",
			});
		});
		expect(
			await screen.findByRole("img", { name: "Visual verification code" }),
		).toHaveAttribute("src", "data:image/png;base64,BBBB");
		expect(
			document.querySelector('[data-slot="skeleton"]'),
		).not.toBeInTheDocument();
	});

	it("shows the unavailable fallback when the response is null", async () => {
		previewCaptchaMock.mockResolvedValueOnce({ message: "", value: null });

		render(
			<CaptchaPreviewPanel
				configs={[config({ key: "k", value: "v", value_type: "string" })]}
				drafts={{}}
			/>,
		);

		expect(
			await screen.findByText(
				"Verification image failed to load. Refresh and try again.",
			),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("img", { name: "Visual verification code" }),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Refresh preview" }),
		).toBeEnabled();
	});

	it("shows the unavailable fallback when the response omits the value", async () => {
		previewCaptchaMock.mockResolvedValueOnce({ message: "ok" });

		render(
			<CaptchaPreviewPanel
				configs={[config({ key: "k", value: "v", value_type: "string" })]}
				drafts={{}}
			/>,
		);

		expect(
			await screen.findByText(
				"Verification image failed to load. Refresh and try again.",
			),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("img", { name: "Visual verification code" }),
		).not.toBeInTheDocument();
	});

	it("shows the unavailable fallback with no configs and previews an empty value set", async () => {
		previewCaptchaMock.mockResolvedValueOnce({ message: "", value: null });

		render(<CaptchaPreviewPanel configs={[]} drafts={{}} />);

		expect(
			await screen.findByText(
				"Verification image failed to load. Refresh and try again.",
			),
		).toBeInTheDocument();
		expect(previewCaptchaMock).toHaveBeenCalledWith({});
	});

	it("clears a previous image and shows the error when a refresh fails", async () => {
		previewCaptchaMock
			.mockResolvedValueOnce(imageResponse)
			.mockRejectedValueOnce(new Error("captcha backend disabled"));
		render(
			<CaptchaPreviewPanel
				configs={[config({ key: "k", value: "v", value_type: "string" })]}
				drafts={{}}
			/>,
		);
		expect(
			await screen.findByRole("img", { name: "Visual verification code" }),
		).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "Refresh preview" }));

		expect(
			await screen.findByText("captcha backend disabled"),
		).toBeInTheDocument();
		expect(
			screen.queryByRole("img", { name: "Visual verification code" }),
		).not.toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "Refresh preview" }),
		).toBeEnabled();
	});

	it("recovers from an initial error after a successful refresh", async () => {
		previewCaptchaMock
			.mockRejectedValueOnce(new Error("temporary failure"))
			.mockResolvedValueOnce(imageResponse);
		render(
			<CaptchaPreviewPanel
				configs={[config({ key: "k", value: "v", value_type: "string" })]}
				drafts={{}}
			/>,
		);
		expect(await screen.findByText("temporary failure")).toBeInTheDocument();

		fireEvent.click(screen.getByRole("button", { name: "Refresh preview" }));

		const image = await screen.findByRole("img", {
			name: "Visual verification code",
		});
		expect(image).toHaveAttribute("src", "data:image/png;base64,AAAA");
		expect(screen.queryByText("temporary failure")).not.toBeInTheDocument();
	});

	it("renders non-Error rejections as text", async () => {
		previewCaptchaMock.mockRejectedValueOnce("plain failure");

		render(
			<CaptchaPreviewPanel
				configs={[config({ key: "k", value: "v", value_type: "string" })]}
				drafts={{}}
			/>,
		);

		expect(await screen.findByText("plain failure")).toBeInTheDocument();
		expect(
			screen.queryByRole("img", { name: "Visual verification code" }),
		).not.toBeInTheDocument();
	});
});
