import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deferred } from "@/test/deferred";

const cropAvatarImage = vi.hoisted(() => vi.fn());
const renderAvatarCropPreview = vi.hoisted(() => vi.fn());

vi.mock("@/lib/avatarCrop", () => ({
	cropAvatarImage: (...args: unknown[]) => cropAvatarImage(...args),
	renderAvatarCropPreview: (...args: unknown[]) =>
		renderAvatarCropPreview(...args),
}));

vi.mock("react-i18next", () => ({
	useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("react-image-crop", async (importOriginal) => {
	const actual = await importOriginal<typeof import("react-image-crop")>();
	return {
		...actual,
		ReactCrop: ({
			children,
			onChange,
		}: {
			children: React.ReactNode;
			onChange: (pixel: unknown, percent: unknown) => void;
		}) => (
			<div>
				{children}
				<button
					type="button"
					data-testid="set-crop"
					onClick={() =>
						onChange(
							{ height: 20, unit: "px", width: 20, x: 5, y: 5 },
							{ height: 50, unit: "%", width: 50, x: 25, y: 25 },
						)
					}
				>
					Set crop
				</button>
			</div>
		),
	};
});

import { AvatarCropDialog } from "./AvatarCropDialog";

const file = new File(["raw"], "avatar.png", {
	lastModified: 1_700_000_000_000,
	type: "image/png",
});

function makeImage(width = 200, height = 100) {
	const image = document.querySelector("img") as HTMLImageElement;
	expect(image).not.toBeNull();
	Object.defineProperty(image, "width", { configurable: true, value: width });
	Object.defineProperty(image, "height", { configurable: true, value: height });
	fireEvent.load(image);
	return image;
}

describe("AvatarCropDialog", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		vi.stubGlobal("URL", {
			...URL,
			createObjectURL: vi.fn(() => "blob:avatar-preview"),
			revokeObjectURL: vi.fn(),
		});
		cropAvatarImage.mockResolvedValue(
			new File(["cropped"], "avatar-avatar.webp", { type: "image/webp" }),
		);
	});

	afterEach(() => {
		vi.unstubAllGlobals();
	});

	it("returns nothing when no file is selected", () => {
		const { container } = render(
			<AvatarCropDialog
				open
				file={null}
				onConfirm={vi.fn()}
				onOpenChange={vi.fn()}
			/>,
		);
		expect(container).toBeEmptyDOMElement();
	});

	it("loads the image, renders a centered preview, resets, confirms, and revokes the URL", async () => {
		const onConfirm = vi.fn(async () => true);
		const onOpenChange = vi.fn();
		const { unmount } = render(
			<AvatarCropDialog
				open
				file={file}
				onConfirm={onConfirm}
				onOpenChange={onOpenChange}
			/>,
		);

		expect(URL.createObjectURL).toHaveBeenCalledWith(file);
		expect(
			screen.getByText("personalSettings.avatarCropTitle"),
		).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: /personalSettings\.avatarCropApply/ }),
		).toBeDisabled();

		const image = makeImage(200, 100);
		await waitFor(() =>
			expect(renderAvatarCropPreview).toHaveBeenCalledWith(
				image,
				expect.any(HTMLCanvasElement),
				expect.objectContaining({
					height: 64,
					unit: "px",
					width: 64,
					x: 68,
					y: 18,
				}),
				192,
			),
		);

		fireEvent.click(screen.getByTestId("set-crop"));
		fireEvent.click(
			screen.getByRole("button", { name: /personalSettings\.avatarCropReset/ }),
		);
		fireEvent.click(screen.getByTestId("set-crop"));
		fireEvent.click(
			screen.getByRole("button", { name: /personalSettings\.avatarCropApply/ }),
		);

		await waitFor(() =>
			expect(onConfirm).toHaveBeenCalledWith(expect.any(File)),
		);
		expect(cropAvatarImage).toHaveBeenCalledWith(
			image,
			file,
			expect.objectContaining({ height: 20, width: 20, x: 5, y: 5 }),
		);
		expect(onOpenChange).toHaveBeenCalledWith(false);
		unmount();
		expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:avatar-preview");
	});

	it("keeps the dialog open when confirm reports failure and locks close while busy", async () => {
		const gate = deferred<boolean>();
		const onConfirm = vi.fn(() => gate.promise);
		const onOpenChange = vi.fn();
		const { rerender } = render(
			<AvatarCropDialog
				open
				file={file}
				onConfirm={onConfirm}
				onOpenChange={onOpenChange}
			/>,
		);
		makeImage();
		fireEvent.click(screen.getByTestId("set-crop"));
		const apply = screen.getByRole("button", {
			name: /personalSettings\.avatarCropApply/,
		});
		await waitFor(() => expect(apply).toBeEnabled());
		fireEvent.click(apply);
		await waitFor(() => expect(onConfirm).toHaveBeenCalledTimes(1));
		expect(apply).toBeDisabled();
		expect(
			screen.getByRole("button", { name: /common\.cancel/ }),
		).toBeDisabled();

		gate.resolve(false);
		await waitFor(() => expect(apply).toBeEnabled());
		expect(onOpenChange).not.toHaveBeenCalled();

		rerender(
			<AvatarCropDialog
				open
				file={file}
				busy
				onConfirm={onConfirm}
				onOpenChange={onOpenChange}
			/>,
		);
		fireEvent.click(screen.getByRole("button", { name: /common\.cancel/ }));
		expect(onOpenChange).not.toHaveBeenCalled();

		rerender(
			<AvatarCropDialog
				open
				file={file}
				onConfirm={onConfirm}
				onOpenChange={onOpenChange}
			/>,
		);
		fireEvent.click(screen.getByRole("button", { name: /common\.cancel/ }));
		expect(onOpenChange).toHaveBeenCalledWith(false);
	});
});
