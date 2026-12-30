import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type {
	MinecraftTextureTagInfo,
	MinecraftWardrobeTextureMetadata,
} from "@/types/api";
import { WardrobeListSection } from "./WardrobeListSection";

vi.mock("react-i18next", () => ({
	useTranslation: () => ({
		i18n: { language: "en-US" },
		t: (
			key: string,
			values?: Record<string, string | number | null | undefined>,
		) => (values ? `${key} ${JSON.stringify(values)}` : key),
	}),
}));

vi.mock("@/components/ui/icon", () => ({
	Icon: ({
		className: _className,
		name,
		...props
	}: {
		className?: string;
		name: string;
	}) => <span data-icon={name} {...props} />,
}));

vi.mock("@/components/yggdrasil/MinecraftTextureImagePreview", () => ({
	MinecraftTextureImagePreview: () => <div data-testid="texture-preview" />,
}));

function texture(
	overrides: Partial<MinecraftWardrobeTextureMetadata> = {},
): MinecraftWardrobeTextureMetadata {
	return {
		created_at: "2026-01-01T00:00:00Z",
		file_size: 2048,
		id: 1,
		library_status: "private",
		name: "My skin",
		preview_url: "/preview/1.png",
		tags: [],
		texture_type: "skin",
		url: "/texture/1.png",
		...overrides,
	} as MinecraftWardrobeTextureMetadata;
}

function renderSection(
	overrides: Partial<Parameters<typeof WardrobeListSection>[0]> = {},
) {
	const props: Parameters<typeof WardrobeListSection>[0] = {
		draftTagIds: [],
		hasMoreTags: false,
		loading: false,
		onBindTexture: vi.fn(),
		onChangeTagSearchMethod: vi.fn(),
		onClearTagFilter: vi.fn(),
		onDeleteTexture: vi.fn(),
		onEditTexture: vi.fn(),
		onLoadMoreTags: vi.fn(),
		onOpenTagFilter: vi.fn(),
		onPageSizeChange: vi.fn(),
		onQueryChange: vi.fn(),
		onReload: vi.fn(),
		onSearchQueryChange: vi.fn(),
		onSelectedTagIdsChange: vi.fn(),
		onTextureSelect: vi.fn(),
		onTextureTypeChange: vi.fn(),
		onUpload: vi.fn(),
		openUploadDialog: vi.fn(),
		pageSize: 10,
		previewTextureId: null,
		query: "",
		searchBusy: false,
		selectedTags: [],
		tagFilterOpen: false,
		tagLoading: false,
		tagSearchMethod: "contains",
		tags: [],
		textureList: {
			currentPage: 1,
			goNext: vi.fn(),
			goPrevious: vi.fn(),
			items: [],
			nextPageDisabled: true,
			prevPageDisabled: true,
			total: 0,
			totalPages: 1,
		},
		textureTypeFilter: "all",
		uploading: false,
		...overrides,
	};
	return { ...render(<WardrobeListSection {...props} />), props };
}

describe("WardrobeListSection", () => {
	it("shows skeletons and disables refresh while loading", () => {
		const { props } = renderSection({ loading: true });
		expect(
			screen.getByRole("button", { name: "common.loading" }),
		).toBeDisabled();
		expect(
			screen.getByRole("button", { name: "wardrobe.uploadTab" }),
		).toBeEnabled();
		expect(document.querySelectorAll(".h-52")).toHaveLength(6);
		fireEvent.click(screen.getByRole("button", { name: "common.loading" }));
		expect(props.onReload).not.toHaveBeenCalled();
	});

	it("shows the empty state and opens the upload dialog", () => {
		const { props } = renderSection();
		expect(screen.getByText("wardrobe.emptyTitle")).toBeInTheDocument();
		expect(screen.getByText("wardrobe.emptyDescription")).toBeInTheDocument();

		fireEvent.click(
			screen.getAllByRole("button", { name: "wardrobe.uploadTab" })[1],
		);
		expect(props.openUploadDialog).toHaveBeenCalledTimes(1);
	});

	it("renders textures, selection state, and toolbar actions", () => {
		const tags: MinecraftTextureTagInfo[] = [
			{ color: "#ff0000", id: 1, name: "Red" } as MinecraftTextureTagInfo,
		];
		const first = texture({ id: 1, name: "First" });
		const second = texture({ id: 2, name: "Second" });
		const { props } = renderSection({
			previewTextureId: 1,
			selectedTags: tags,
			tagFilterOpen: true,
			textureList: {
				currentPage: 2,
				goNext: vi.fn(),
				goPrevious: vi.fn(),
				items: [first, second],
				nextPageDisabled: false,
				prevPageDisabled: false,
				total: 25,
				totalPages: 3,
			},
			textureTypeFilter: "skin",
		});

		const firstCard = screen.getByTestId("wardrobe-texture-card-1");
		expect(firstCard).toHaveClass("ring-2");
		fireEvent.click(firstCard);
		expect(props.onTextureSelect).toHaveBeenCalledWith(first);

		fireEvent.click(screen.getByTestId("wardrobe-texture-card-2"));
		expect(props.onTextureSelect).toHaveBeenCalledWith(second);

		fireEvent.change(screen.getByLabelText("wardrobe.searchPlaceholder"), {
			target: { value: "cape" },
		});
		expect(props.onQueryChange).toHaveBeenCalledWith("cape");

		fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));
		expect(props.onReload).toHaveBeenCalledTimes(1);

		fireEvent.click(screen.getByRole("button", { name: "wardrobe.uploadTab" }));
		expect(props.onUpload).toHaveBeenCalledTimes(1);

		expect(screen.getByText("admin.showFilters")).toBeInTheDocument();
		const filterButton = screen.getByRole("button", {
			name: /admin\.showFilters/,
		});
		expect(filterButton).toHaveTextContent("2");
		fireEvent.click(filterButton);
		expect(props.onOpenTagFilter).toHaveBeenCalled();

		fireEvent.click(screen.getByRole("button", { name: "admin.clearFilters" }));
		expect(props.onClearTagFilter).toHaveBeenCalledTimes(1);
	});

	it("shows busy search and uploading states", () => {
		renderSection({
			searchBusy: true,
			textureList: {
				currentPage: 1,
				goNext: vi.fn(),
				goPrevious: vi.fn(),
				items: [texture()],
				nextPageDisabled: true,
				prevPageDisabled: true,
				total: 1,
				totalPages: 1,
			},
			uploading: true,
		});

		expect(screen.getByTestId("wardrobe-search-spinner")).toBeInTheDocument();
		expect(
			screen.getByRole("button", { name: "wardrobe.uploadTab" }),
		).toBeDisabled();
	});
});
