import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18next } from "@/i18n";
import { DEFAULT_BRANDING } from "@/lib/branding";
import AdminAboutPage from "@/pages/admin/AdminAboutPage";
import { adminSystemService } from "@/services/adminService";
import { useFrontendConfigStore } from "@/stores/frontendConfigStore";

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

	it("shows the not-loaded placeholders while system info is still loading", async () => {
		let resolveInfo: (value: {
			build_time: string;
			uptime_seconds: number;
			version: string;
		}) => void = () => undefined;
		vi.mocked(adminSystemService.getInfo).mockReturnValue(
			new Promise((resolve) => {
				resolveInfo = resolve;
			}),
		);

		render(<AdminAboutPage />);

		expect(screen.getAllByText("尚未加载")).toHaveLength(3);
		expect(screen.getAllByText("unknown").length).toBeGreaterThan(0);

		resolveInfo({
			build_time: "2026-06-15T08:30:00.000Z",
			uptime_seconds: 1,
			version: "1.0.0-beta.2",
		});

		expect(await screen.findAllByText("v1.0.0-beta.2")).toHaveLength(2);
		expect(screen.queryByText("尚未加载")).not.toBeInTheDocument();
	});

	it("shows fallback version and build time values when system info failed", async () => {
		vi.mocked(adminSystemService.getInfo).mockRejectedValue(
			new Error("load failed"),
		);

		render(<AdminAboutPage />);

		expect(await screen.findByText("系统信息加载失败")).toBeInTheDocument();
		expect(screen.getAllByText("尚未加载")).toHaveLength(2);
		expect(screen.getByText("未知构建时间")).toBeInTheDocument();
	});

	it("shows an unknown build time when the server reports no build timestamp", async () => {
		vi.mocked(adminSystemService.getInfo).mockResolvedValue({
			build_time: "",
			uptime_seconds: 0,
			version: "1.0.0",
		});

		render(<AdminAboutPage />);

		expect(await screen.findByText("未知构建时间")).toBeInTheDocument();
		expect(screen.getAllByText("v1.0.0").length).toBeGreaterThan(0);
	});

	it.each([
		["dev", "dev", "development"],
		["1.0.0-development", "v1.0.0-development", "development"],
		["1.0.0-alpha.2", "v1.0.0-alpha.2", "alpha"],
		["1.0.0-beta.3", "v1.0.0-beta.3", "beta"],
		["1.0.0-rc.1", "v1.0.0-rc.1", "rc"],
		["1.0.0", "v1.0.0", "release"],
		["v2.0.0", "v2.0.0", "release"],
		["unknown", "unknown", "unknown"],
		["", "unknown", "unknown"],
	])(
		"labels server version %j as %s in the %s channel",
		async (version, display, channel) => {
			vi.mocked(adminSystemService.getInfo).mockResolvedValue({
				build_time: "2026-06-15T08:30:00.000Z",
				uptime_seconds: 1,
				version,
			});

			render(<AdminAboutPage />);

			const versionLabel = await screen.findByText("服务端版本");
			expect(versionLabel.nextElementSibling).toHaveTextContent(display);
			const channelLabel = screen.getByText("发布通道");
			expect(channelLabel.nextElementSibling).toHaveTextContent(channel);
		},
	);

	it("uses the configured branding title as the wordmark alt text", async () => {
		useFrontendConfigStore.setState({
			branding: { ...DEFAULT_BRANDING, title: "Custom Brand" },
		});
		vi.mocked(adminSystemService.getInfo).mockResolvedValue({
			build_time: "2026-06-15T08:30:00.000Z",
			uptime_seconds: 1,
			version: "1.0.0",
		});

		try {
			render(<AdminAboutPage />);

			expect(
				await screen.findByRole("img", { name: "Custom Brand" }),
			).toBeInTheDocument();
		} finally {
			useFrontendConfigStore.setState({ branding: DEFAULT_BRANDING });
		}
	});
});
