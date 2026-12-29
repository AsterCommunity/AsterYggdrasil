import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18next } from "@/i18n";
import { type ApiClientErrorCode, ApiError } from "@/services/http";

const toastError = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
	toast: { error: toastError },
}));

async function useEnglish() {
	await i18next.changeLanguage("en-US");
}

async function useChinese() {
	await i18next.changeLanguage("zh-CN");
}

describe("useApiError", () => {
	beforeEach(async () => {
		toastError.mockReset();
		await useEnglish();
	});

	it("translates backend ApiError codes in both locales", async () => {
		const { getApiErrorMessage } = await import("@/hooks/useApiError");

		expect(
			getApiErrorMessage(
				new ApiError("auth.username_exists", "username already exists"),
			),
		).toBe("This username is already taken.");
		expect(
			getApiErrorMessage(
				new ApiError(
					"wardrobe.texture_name_taken",
					"wardrobe texture name already exists",
				),
			),
		).toBe("A wardrobe texture with this name already exists.");

		await useChinese();

		expect(
			getApiErrorMessage(
				new ApiError("auth.username_exists", "username already exists"),
			),
		).toBe("该用户名已被使用");
		expect(
			getApiErrorMessage(
				new ApiError(
					"wardrobe.texture_name_taken",
					"wardrobe texture name already exists",
				),
			),
		).toBe("衣柜中已有同名材质");
	});

	it("translates plain errors carrying a known backend code", async () => {
		const { getApiErrorMessage } = await import("@/hooks/useApiError");

		const error = Object.assign(new Error("email already in use"), {
			code: "auth.email_exists",
		});

		expect(getApiErrorMessage(error)).toBe(
			"This email address is already in use.",
		);
	});

	it("falls back to the raw ApiError message when no translation exists", async () => {
		const { getApiErrorMessage } = await import("@/hooks/useApiError");

		expect(
			getApiErrorMessage(
				new ApiError(
					"remote.dynamic" as ApiClientErrorCode,
					"  remote enrollment is required  ",
				),
			),
		).toBe("remote enrollment is required");
	});

	it("uses the localized unexpected error for blank fallback messages", async () => {
		const { getApiErrorMessage } = await import("@/hooks/useApiError");

		expect(
			getApiErrorMessage(
				new ApiError("remote.dynamic" as ApiClientErrorCode, "   "),
			),
		).toBe("Something went wrong. Please try again later.");

		await useChinese();

		expect(
			getApiErrorMessage(
				new ApiError("remote.dynamic" as ApiClientErrorCode, "   "),
			),
		).toBe("暂时无法完成操作，请稍后再试");
	});

	it("maps transport failures to localized messages", async () => {
		const { getApiErrorMessage } = await import("@/hooks/useApiError");

		expect(getApiErrorMessage(new Error("Network Error"))).toBe(
			"Could not reach the server. Check your connection and try again.",
		);
		expect(
			getApiErrorMessage(
				Object.assign(new Error("timeout of 15000ms exceeded"), {
					code: "ECONNABORTED",
				}),
			),
		).toBe("The request timed out. Please try again.");

		await useChinese();

		expect(getApiErrorMessage(new Error("Failed to fetch"))).toBe(
			"暂时无法连接到服务器，请检查网络后再试",
		);
	});

	it("keeps raw messages for non-API errors and canceled requests", async () => {
		const { getApiErrorMessage } = await import("@/hooks/useApiError");

		expect(getApiErrorMessage(new Error("plain failure"))).toBe(
			"plain failure",
		);
		expect(
			getApiErrorMessage(
				Object.assign(new Error("canceled"), { code: "ERR_CANCELED" }),
			),
		).toBe("canceled");
		expect(getApiErrorMessage("unexpected")).toBe(
			"Something went wrong. Please try again later.",
		);
	});

	it("toasts the translated message", async () => {
		await useChinese();
		const { handleApiError } = await import("@/hooks/useApiError");

		handleApiError(new ApiError("auth.email_exists", "raw message"));

		expect(toastError).toHaveBeenCalledWith("该邮箱已被使用");
	});

	it("does not toast canceled requests", async () => {
		const { handleApiError } = await import("@/hooks/useApiError");

		handleApiError(
			Object.assign(new Error("canceled"), { code: "ERR_CANCELED" }),
		);
		handleApiError(new DOMException("Aborted", "AbortError"));

		expect(toastError).not.toHaveBeenCalled();
	});
});
