import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TextureUploadForm } from "./TextureUploadForm";

const detectMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/minecraftSkinModelDetection", () => ({
	detectSkinModelFromFile: detectMock,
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
		detectMock.mockResolvedValue("slim");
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
	});

	it("does not run skin model detection for cape uploads", () => {
		detectMock.mockResolvedValue("slim");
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
				onModelChange={vi.fn()}
				onSubmit={vi.fn()}
				onTextureTypeChange={vi.fn()}
				submitting={false}
				submittingLabel="submitting"
				submitLabel="submit"
				textureType="cape"
				title="title"
			/>,
		);

		expect(detectMock).not.toHaveBeenCalled();
	});
});
