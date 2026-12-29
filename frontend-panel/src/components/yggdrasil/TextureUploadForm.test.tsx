import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAuthStore } from "@/stores/authStore";
import { TextureUploadForm } from "./TextureUploadForm";

const detectMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/minecraftTextureDetection", () => ({
	detectMinecraftTextureFromFile: detectMock,
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		t: (key: string) => key,
	}),
}));

vi.mock("@/components/ui/dialog", () => ({
	DialogDescription: ({ children }: { children: React.ReactNode }) => (
		<div>{children}</div>
	),
	DialogFooter: ({ children }: { children: React.ReactNode }) => (
		<div>{children}</div>
	),
	DialogHeader: ({ children }: { children: React.ReactNode }) => (
		<div>{children}</div>
	),
	DialogTitle: ({ children }: { children: React.ReactNode }) => (
		<div>{children}</div>
	),
}));

describe("TextureUploadForm", () => {
	afterEach(() => {
		useAuthStore.setState({ user: null });
	});

	beforeEach(() => {
		vi.clearAllMocks();
		Object.defineProperty(URL, "createObjectURL", {
			configurable: true,
			value: vi.fn(() => "blob:preview"),
		});
		Object.defineProperty(URL, "revokeObjectURL", {
			configurable: true,
			value: vi.fn(),
		});
	});

	it("auto-selects the detected skin model and previews the selected file", async () => {
		detectMock.mockResolvedValue({ model: "slim", textureType: "skin" });
		const onModelChange = vi.fn();
		const file = new File(["png"], "slim-skin.png", { type: "image/png" });

		render(
			<TextureUploadForm
				description="desc"
				dragActive={false}
				file={file}
				fileInputId="test-file"
				model="default"
				onCancel={vi.fn()}
				onDragEnter={vi.fn()}
				onDragLeave={vi.fn()}
				onDrop={vi.fn()}
				onFileChange={vi.fn()}
				onModelChange={onModelChange}
				onSubmit={vi.fn()}
				onTextureTypeChange={vi.fn()}
				submitting={false}
				submittingLabel="submitting"
				submitLabel="submit"
				textureType="skin"
				title="title"
			/>,
		);

		expect(
			screen.getByRole("img", { name: "profiles.selectedFilePreview" }),
		).toHaveAttribute("src", "blob:preview");
		await waitFor(() => {
			expect(onModelChange).toHaveBeenCalledWith("slim");
		});
		expect(screen.getByText("profiles.modelDetectedSlim")).toBeInTheDocument();
		expect(
			screen.getByText("profiles.textureTypeDetectedSkin"),
		).toBeInTheDocument();
	});

	it("shows remaining texture quota and blocks submit when exhausted", () => {
		useAuthStore.setState({
			user: {
				quotas: {
					max_profiles: 0,
					max_textures: 2,
					used_profiles: 0,
					used_textures: 2,
					remaining_profiles: null,
					remaining_textures: 0,
				},
			} as never,
		});
		const file = new File(["png"], "skin.png", { type: "image/png" });

		render(
			<TextureUploadForm
				description="desc"
				dragActive={false}
				file={file}
				fileInputId="test-quota-file"
				model="default"
				onCancel={vi.fn()}
				onDragEnter={vi.fn()}
				onDragLeave={vi.fn()}
				onDrop={vi.fn()}
				onFileChange={vi.fn()}
				onModelChange={vi.fn()}
				onSubmit={vi.fn()}
				onTextureTypeChange={vi.fn()}
				submitting={false}
				submittingLabel="submitting"
				submitLabel="submit"
				textureType="skin"
				title="title"
			/>,
		);

		expect(screen.getByText("wardrobe.quotaReached")).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "submit" })).toBeDisabled();
		expect(screen.getByLabelText("profiles.file")).toBeDisabled();
	});

	it("identifies a cape without changing the skin model detection text", async () => {
		detectMock.mockResolvedValue({ model: null, textureType: "cape" });
		const onModelChange = vi.fn();
		const file = new File(["png"], "cape.png", { type: "image/png" });

		render(
			<TextureUploadForm
				description="desc"
				dragActive={false}
				file={file}
				fileInputId="test-cape-file"
				model="default"
				onCancel={vi.fn()}
				onDragEnter={vi.fn()}
				onDragLeave={vi.fn()}
				onDrop={vi.fn()}
				onFileChange={vi.fn()}
				onModelChange={onModelChange}
				onSubmit={vi.fn()}
				onTextureTypeChange={vi.fn()}
				submitting={false}
				submittingLabel="submitting"
				submitLabel="submit"
				textureType="cape"
				title="title"
			/>,
		);

		expect(
			await screen.findByText("profiles.textureTypeDetectedCape"),
		).toBeInTheDocument();
		expect(onModelChange).not.toHaveBeenCalled();
		expect(
			screen.queryByText("profiles.modelDetectedSlim"),
		).not.toBeInTheDocument();
	});
});
