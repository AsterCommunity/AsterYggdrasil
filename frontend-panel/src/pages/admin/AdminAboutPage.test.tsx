import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18next } from "@/i18n";
import AdminAboutPage from "@/pages/admin/AdminAboutPage";
import { adminSystemService } from "@/services/adminService";

vi.mock("@/services/adminService", async (importOriginal) => {
	const actual =
		await importOriginal<typeof import("@/services/adminService")>();
	return {
		...actual,
		adminSystemService: {
			getInfo: vi.fn(),
		},
	};
});

describe("AdminAboutPage", () => {
	beforeEach(async () => {
		await i18next.changeLanguage("zh-CN");
		vi.mocked(adminSystemService.getInfo).mockReset();
	});

	it("renders authenticated build metadata from admin system info", async () => {
		vi.mocked(adminSystemService.getInfo).mockResolvedValue({
			version: "0.0.0-alpha.1",
			build_time: "2026-06-15T08:30:00.000Z",
			uptime_seconds: 3723,
		});

		render(<AdminAboutPage />);

		await waitFor(() => {
			expect(screen.getAllByText("v0.0.0-alpha.1").length).toBeGreaterThan(0);
		});
		expect(
			screen.queryByText("/api/v1/admin/system-info"),
		).not.toBeInTheDocument();
		expect(screen.getByRole("link", { name: /打开文档/ })).toHaveAttribute(
			"href",
			"https://yggdrasil.docs.astercosm.com/",
		);
		expect(screen.getByText("MIT OR Apache-2.0")).toBeInTheDocument();
		expect(
			screen.getByRole("link", { name: /查看 MIT 许可证/ }),
		).toHaveAttribute(
			"href",
			"https://github.com/AsterCommunity/AsterYggdrasil/blob/master/LICENSE-MIT",
		);
		expect(
			screen.getByRole("link", { name: /查看 Apache 2.0 许可证/ }),
		).toHaveAttribute(
			"href",
			"https://github.com/AsterCommunity/AsterYggdrasil/blob/master/LICENSE-APACHE",
		);
		expect(screen.queryByText("/health")).not.toBeInTheDocument();
		expect(screen.queryByText("unknown")).not.toBeInTheDocument();
	});

	it("keeps the about page usable when system info fails to load", async () => {
		vi.mocked(adminSystemService.getInfo).mockRejectedValue(
			new Error("request denied"),
		);

		render(<AdminAboutPage />);

		expect(await screen.findByText("request denied")).toBeInTheDocument();
		expect(screen.queryByText("/health/ready")).not.toBeInTheDocument();
		await waitFor(() => {
			expect(adminSystemService.getInfo).toHaveBeenCalledTimes(1);
		});
	});
});
