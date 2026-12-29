import { config } from "@/config/app";
import { withQuery } from "@/lib/query";
import { api } from "@/services/http";
import type {
	CopyPublicTextureRequest,
	CreateMinecraftProfileRequest,
	CreateTextureReportRequest,
	MinecraftTextureMetadata,
	MinecraftTextureModel,
	MinecraftTextureTagPage,
	MinecraftTextureTagQuery,
	MinecraftTextureType,
	MinecraftWardrobeTextureMetadata,
	MinecraftWardrobeTexturePage,
	MinecraftWardrobeTextureQuery,
	OperationJsonResponse,
	OperationPath,
	OperationQuery,
	OperationRequestBody,
	PublicTextureLibraryPage,
	PublicTextureLibraryQuery,
	PublicTextureLibraryTagPage,
	PublicTextureLibraryTagQuery,
	PublicTextureLibraryTextureMetadata,
	PublicYggdrasilConfig,
	RenameMinecraftProfileRequest,
	ReplaceWardrobeTextureTagsRequest,
	UpdateWardrobeTextureRequest,
	YggdrasilErrorBody,
	YggdrasilMetadata,
	YggdrasilProfile,
	YggdrasilProfilePage,
	YggdrasilProfileQuery,
} from "@/types/api";

type YggdrasilProfileByUuidQuery = OperationQuery<"yggdrasil_profile_by_uuid">;
type YggdrasilProfileByUuidPath = OperationPath<"yggdrasil_profile_by_uuid">;
type YggdrasilTexturePath = OperationPath<"yggdrasil_upload_texture">;
type YggdrasilProfileByUuidResponse =
	OperationJsonResponse<"yggdrasil_profile_by_uuid">;

export type { YggdrasilMetadata };

export const TEXTURE_TAG_PAGE_SIZE = 30;

export class YggdrasilProtocolError extends Error {
	status: number;
	error: string;
	cause?: string | null;

	constructor(status: number, body: YggdrasilErrorBody) {
		super(body.errorMessage);
		this.name = "YggdrasilProtocolError";
		this.status = status;
		this.error = body.error;
		this.cause = body.cause;
	}
}

function defaultYggdrasilApiRoot() {
	return config.rootBaseUrl
		? `${config.rootBaseUrl}/api/yggdrasil`
		: "/api/yggdrasil";
}

function normalizeRootUrl(base = defaultYggdrasilApiRoot()) {
	if (typeof window === "undefined") {
		return base;
	}
	return new URL(base, window.location.origin).toString();
}

export function yggdrasilApiRoot(
	yggdrasilConfig?: Pick<PublicYggdrasilConfig, "public_base_urls"> | null,
) {
	const configuredRoot = yggdrasilConfig?.public_base_urls
		.find((url) => url.trim().length > 0)
		?.trim();
	return normalizeRootUrl(configuredRoot);
}

export function yggdrasilAddServerUri(apiRoot = yggdrasilApiRoot()) {
	return `authlib-injector:yggdrasil-server:${encodeURIComponent(apiRoot)}`;
}

export function yggdrasilPrefetchedMetadata(metadata: YggdrasilMetadata) {
	const bytes = new TextEncoder().encode(JSON.stringify(metadata));
	const binary = Array.from(bytes, (byte) => String.fromCharCode(byte)).join(
		"",
	);
	return btoa(binary);
}

function normalizeTagKeyword(keyword: string | null | undefined) {
	const trimmed = keyword?.trim();
	return trimmed ? trimmed : undefined;
}

function read<T>(url: string, signal?: AbortSignal) {
	return signal ? api.get<T>(url, { signal }) : api.get<T>(url);
}

function listProfileTextures(
	uuid: YggdrasilProfileByUuidPath["uuid"],
	signal?: AbortSignal,
): Promise<MinecraftTextureMetadata[]> {
	return read<MinecraftTextureMetadata[]>(
		`/me/minecraft-profiles/${uuid}/textures`,
		signal,
	);
}

export const yggdrasilService = {
	async metadata(signal?: AbortSignal) {
		const response = await api.rootClient.get<YggdrasilMetadata>(
			"/api/yggdrasil",
			{ signal },
		);
		return response.data;
	},
	listProfiles: (params: YggdrasilProfileQuery = {}, signal?: AbortSignal) =>
		api.get<YggdrasilProfilePage>(
			withQuery("/me/minecraft-profiles", {
				limit: params.limit,
				after_id: params.after_id,
				query: params.query,
			}),
			{ signal },
		),
	listProfileItems: async (params: YggdrasilProfileQuery = {}) =>
		(await yggdrasilService.listProfiles(params)).items,
	createProfile: (data: CreateMinecraftProfileRequest) =>
		api.post<
			YggdrasilProfile,
			OperationRequestBody<"create_current_user_minecraft_profile">
		>("/me/minecraft-profiles", data),
	renameProfile: (
		uuid: YggdrasilProfileByUuidPath["uuid"],
		data: RenameMinecraftProfileRequest,
	) =>
		api.put<
			YggdrasilProfile,
			OperationRequestBody<"rename_current_user_minecraft_profile">
		>(`/me/minecraft-profiles/${uuid}/name`, data),
	deleteProfile: (uuid: YggdrasilProfileByUuidPath["uuid"]) =>
		api.delete<void>(`/me/minecraft-profiles/${uuid}`),
	listProfileTextures,
	listWardrobeTextures: (
		params: MinecraftWardrobeTextureQuery = {},
		signal?: AbortSignal,
	) =>
		api.get<MinecraftWardrobeTexturePage>(
			withQuery("/me/wardrobe/textures", {
				limit: params.limit,
				after_updated_at: params.after_updated_at,
				after_id: params.after_id,
				after_rank: params.after_rank,
				q: params.q,
				keyword: params.keyword,
				texture_type: params.texture_type,
				tag_ids: params.tag_ids,
				tag_search_method: params.tag_search_method,
			}),
			{ signal },
		),
	listTextureLibraryTagsPage: (
		params: MinecraftTextureTagQuery = {},
		signal?: AbortSignal,
	) => {
		const keyword = normalizeTagKeyword(params.keyword);
		return read<MinecraftTextureTagPage>(
			withQuery("/me/wardrobe/tags", {
				limit: params.limit ?? TEXTURE_TAG_PAGE_SIZE,
				keyword: keyword ?? undefined,
				after_sort_order: params.after_sort_order ?? undefined,
				after_name: params.after_name ?? undefined,
				after_id: params.after_id ?? undefined,
			}),
			signal,
		);
	},
	listWardrobeTextureItems: async (
		params: MinecraftWardrobeTextureQuery = {},
	) => (await yggdrasilService.listWardrobeTextures(params)).items,
	listPublicTextureLibraryTags: (
		params: PublicTextureLibraryTagQuery = {},
		signal?: AbortSignal,
	) => {
		const keyword = normalizeTagKeyword(params.keyword);
		return read<PublicTextureLibraryTagPage>(
			withQuery("/pub/texture-library/tags", {
				limit: params.limit ?? TEXTURE_TAG_PAGE_SIZE,
				keyword: keyword ?? undefined,
				after_sort_order: params.after_sort_order ?? undefined,
				after_name: params.after_name ?? undefined,
				after_id: params.after_id ?? undefined,
			}),
			signal,
		);
	},
	listPublicTextureLibraryTextures: (
		params: PublicTextureLibraryQuery = {},
		signal?: AbortSignal,
	) =>
		read<PublicTextureLibraryPage>(
			withQuery("/pub/texture-library/textures", {
				limit: params.limit,
				after_updated_at: params.after_updated_at,
				after_id: params.after_id,
				after_rank: params.after_rank,
				q: params.q,
				keyword: params.keyword,
				texture_type: params.texture_type,
				tag_ids: params.tag_ids,
				tag_search_method: params.tag_search_method,
			}),
			signal,
		),
	getPublicTextureLibraryTexture: (textureId: number, signal?: AbortSignal) =>
		read<PublicTextureLibraryTextureMetadata>(
			`/pub/texture-library/textures/${textureId}`,
			signal,
		),
	submitTextureLibraryReview: (textureId: number) =>
		api.post<MinecraftWardrobeTextureMetadata>(
			`/me/wardrobe/textures/${textureId}/library-submission`,
		),
	withdrawTextureLibrarySubmission: (textureId: number) =>
		api.delete<MinecraftWardrobeTextureMetadata>(
			`/me/wardrobe/textures/${textureId}/library-submission`,
		),
	copyPublicTextureToWardrobe: (
		textureId: number,
		data: CopyPublicTextureRequest = {},
	) =>
		api.post<MinecraftWardrobeTextureMetadata, CopyPublicTextureRequest>(
			`/me/wardrobe/textures/${textureId}/copy`,
			data,
		),
	createTextureReport: (
		textureId: number,
		data: Omit<CreateTextureReportRequest, "texture_id">,
	) =>
		api.post<
			OperationJsonResponse<"create_public_texture_library_texture_report">,
			CreateTextureReportRequest
		>(`/me/texture-reports`, { texture_id: textureId, ...data }),
	deleteWardrobeTexture: (textureId: number) =>
		api.delete<void>(`/me/wardrobe/textures/${textureId}`),
	async uploadWardrobeTexture(params: {
		textureType: MinecraftTextureType;
		file: File;
		model?: MinecraftTextureModel;
		name?: string;
	}) {
		const form = new FormData();
		if (params.textureType === "skin") {
			form.append("model", params.model === "slim" ? "slim" : "");
		}
		const name = params.name?.trim();
		if (name) {
			form.append("name", name);
		}
		form.append("file", params.file);
		return api.post<MinecraftWardrobeTextureMetadata, FormData>(
			`/me/wardrobe/textures/${params.textureType}`,
			form,
		);
	},
	updateWardrobeTexture: (
		textureId: number,
		data: UpdateWardrobeTextureRequest,
	) =>
		api.patch<MinecraftWardrobeTextureMetadata, UpdateWardrobeTextureRequest>(
			`/me/wardrobe/textures/${textureId}`,
			data,
		),
	replaceWardrobeTextureTags: (
		textureId: number,
		data: ReplaceWardrobeTextureTagsRequest,
	) =>
		api.put<
			MinecraftWardrobeTextureMetadata,
			ReplaceWardrobeTextureTagsRequest
		>(`/me/wardrobe/textures/${textureId}/tags`, data),
	bindProfileTexture: (params: {
		uuid: YggdrasilProfileByUuidPath["uuid"];
		textureType: MinecraftTextureType;
		textureId: number;
	}) =>
		api.put<
			MinecraftTextureMetadata,
			OperationRequestBody<"bind_current_user_minecraft_profile_texture">
		>(`/me/minecraft-profiles/${params.uuid}/textures/${params.textureType}`, {
			texture_id: params.textureId,
		}),
	unbindProfileTexture: (params: {
		uuid: YggdrasilProfileByUuidPath["uuid"];
		textureType: MinecraftTextureType;
	}) =>
		api.delete<void>(
			`/me/minecraft-profiles/${params.uuid}/textures/${params.textureType}`,
		),
	async profileByUuid(
		uuid: YggdrasilProfileByUuidPath["uuid"],
		unsigned: YggdrasilProfileByUuidQuery["unsigned"] = false,
		signal?: AbortSignal,
	) {
		const response = await api.rootClient.get<YggdrasilProfileByUuidResponse>(
			withQuery(
				`/api/yggdrasil/sessionserver/session/minecraft/profile/${uuid}`,
				{
					unsigned,
				},
			),
			{ signal },
		);
		return response.data;
	},
	async uploadTexture(params: {
		accessToken: string;
		uuid: YggdrasilTexturePath["uuid"];
		textureType: MinecraftTextureType;
		file: File;
		model?: MinecraftTextureModel;
	}) {
		const form = new FormData();
		if (params.textureType === "skin") {
			form.append("model", params.model === "slim" ? "slim" : "");
		}
		form.append("file", params.file);
		await requestYggdrasilNoContent(
			"put",
			`/api/yggdrasil/api/user/profile/${params.uuid}/${params.textureType}`,
			params.accessToken,
			form,
		);
	},
	async deleteTexture(params: {
		accessToken: string;
		uuid: YggdrasilTexturePath["uuid"];
		textureType: MinecraftTextureType;
	}) {
		await requestYggdrasilNoContent(
			"delete",
			`/api/yggdrasil/api/user/profile/${params.uuid}/${params.textureType}`,
			params.accessToken,
		);
	},
};

async function requestYggdrasilNoContent(
	method: "put" | "delete",
	url: string,
	accessToken: string,
	body?: FormData,
) {
	try {
		await api.rootClient.request({
			method,
			url,
			data: body,
			headers: {
				Authorization: `Bearer ${accessToken}`,
			},
		});
	} catch (error) {
		if (
			typeof error === "object" &&
			error !== null &&
			"response" in error &&
			typeof error.response === "object" &&
			error.response !== null &&
			"status" in error.response &&
			"data" in error.response
		) {
			const status = Number(error.response.status);
			const data = error.response.data;
			if (isYggdrasilErrorBody(data)) {
				throw new YggdrasilProtocolError(status, data);
			}
		}
		throw error;
	}
}

function isYggdrasilErrorBody(value: unknown): value is YggdrasilErrorBody {
	if (typeof value !== "object" || value === null) return false;
	return (
		"error" in value &&
		"errorMessage" in value &&
		typeof value.error === "string" &&
		typeof value.errorMessage === "string"
	);
}
