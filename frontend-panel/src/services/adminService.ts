import { withQuery } from "@/lib/query";
import type {
	AdminAuditLogExportQuery,
	AdminAuditLogQuery,
	AdminExternalAuthProviderInfo,
	AdminExternalAuthProviderListQuery,
	AdminExternalAuthProviderPage,
	AdminMinecraftProfileInfo,
	AdminMinecraftProfileListQuery,
	AdminMinecraftProfilePage,
	AdminOverview,
	AdminTaskCleanupRequest,
	AdminTaskListQuery,
	AdminTaskPage,
	AdminTextureLibraryPage,
	AdminTextureLibraryQuery,
	AdminTextureLibraryTagPage,
	AdminTextureLibraryTagQuery,
	AdminTextureReportPage,
	AdminTextureReportQuery,
	AdminUserBanListQuery,
	AdminUserBanPage,
	AdminUserInvitationInfo,
	AdminUserInvitationPage,
	AdminUserInvitationQuery,
	AdminUserListQuery,
	AdminUserMinecraftProfileQuery,
	AdminUserPage,
	AdminYggdrasilSessionForwardServerInfo,
	AdminYggdrasilSessionForwardServerPage,
	AdminYggdrasilSessionForwardServerQuery,
	AuditLogPage,
	ConfigListQuery,
	ConfigSchemaItem,
	ConfigValue,
	CreateAdminUserRequest,
	CreateExternalAuthProviderRequest,
	CreateMinecraftTextureTagRequest,
	CreateUserBanRequest,
	CreateUserGroupRequest,
	CreateUserInvitationRequest,
	CreateYggdrasilSessionForwardServerRequest,
	ExecuteConfigActionRequest,
	ExecuteConfigActionResponse,
	ExternalAuthProviderKindInfo,
	ExternalAuthProviderTestParamsRequest,
	ExternalAuthProviderTestResult,
	HandleTextureReportRequest,
	MinecraftTextureMetadata,
	OperationData,
	OperationPath,
	OperationRequestBody,
	RemovedCountResponse,
	RenameMinecraftProfileRequest,
	ReviewTextureLibraryTextureRequest,
	SetConfigRequest,
	SetConfigResponse,
	SystemConfig,
	SystemConfigPage,
	SystemInfoResponse,
	TemplateVariableGroup,
	UpdateAdminUserRequest,
	UpdateExternalAuthProviderRequest,
	UpdateMinecraftTextureTagRequest,
	UpdateUserBanRequest,
	UpdateUserGroupRequest,
	UpdateYggdrasilSessionForwardServerRequest,
	UserGroupInfo,
	YggdrasilProfilePage,
} from "@/types/api";
import { api, downloadFile } from "./http";

function read<T>(url: string, signal?: AbortSignal) {
	return signal ? api.get<T>(url, { signal }) : api.get<T>(url);
}

type AdminConfigPath = OperationPath<"get_config">;
type AdminExternalAuthProviderPath =
	OperationPath<"admin_get_external_auth_provider">;
type AdminRetryTaskPath = OperationPath<"admin_retry_task">;
type AdminCancelTaskPath = OperationPath<"admin_cancel_task">;
type AdminUserPath = OperationPath<"admin_get_user">;
type AdminUserBanPath = OperationPath<"admin_get_user_ban">;
type AdminTextureLibraryTagPath =
	OperationPath<"admin_update_texture_library_tag">;
type AdminTextureLibraryTexturePath =
	OperationPath<"admin_get_texture_library_texture">;
// Review decisions are addressed to the texture's current review round
// (`library_round_id` on the metadata), not to the texture row itself.
type AdminTextureLibraryRoundPath =
	OperationPath<"admin_approve_texture_library_texture">;
type AdminTextureReportPath = OperationPath<"admin_get_texture_library_report">;
type AdminYggdrasilSessionForwardServerPath =
	OperationPath<"admin_get_yggdrasil_session_forward_server">;

export const adminAuditService = {
	list: (params: AdminAuditLogQuery = {}, signal?: AbortSignal) =>
		read<AuditLogPage>(
			withQuery("/admin/audit-logs", {
				limit: params.limit,
				user_id: params.user_id,
				action: params.action,
				entity_type: params.entity_type,
				entity_id: params.entity_id,
				after: params.after,
				before: params.before,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
	export: (params: AdminAuditLogExportQuery = {}) =>
		downloadFile(
			withQuery("/admin/audit-logs/export", {
				user_id: params.user_id,
				action: params.action,
				entity_type: params.entity_type,
				entity_id: params.entity_id,
				after: params.after,
				before: params.before,
			}),
			"asteryggdrasil-audit.csv",
		),
};

export const adminOverviewService = {
	get: (signal?: AbortSignal) => read<AdminOverview>("/admin/overview", signal),
};

export const adminSystemService = {
	getInfo: (signal?: AbortSignal) =>
		read<SystemInfoResponse>("/admin/system-info", signal),
};

export const adminConfigService = {
	list: (params: ConfigListQuery = {}, signal?: AbortSignal) =>
		read<SystemConfigPage>(
			withQuery("/admin/config", {
				limit: params.limit,
				after_id: params.after_id,
			}),
			signal,
		),
	schema: (signal?: AbortSignal) =>
		read<ConfigSchemaItem[]>("/admin/config/schema", signal),
	get: (key: AdminConfigPath["key"], signal?: AbortSignal) =>
		read<SystemConfig>(`/admin/config/${encodeURIComponent(key)}`, signal),
	set: (key: AdminConfigPath["key"], data: SetConfigRequest) =>
		api.put<SetConfigResponse, OperationRequestBody<"set_config">>(
			`/admin/config/${encodeURIComponent(key)}`,
			data,
		),
	templateVariables: (signal?: AbortSignal) =>
		read<TemplateVariableGroup[]>("/admin/config/template-variables", signal),
	action: (key: AdminConfigPath["key"], data: ExecuteConfigActionRequest) =>
		api.post<
			ExecuteConfigActionResponse,
			OperationRequestBody<"execute_config_action">
		>(`/admin/config/${encodeURIComponent(key)}/action`, data),
	sendTestEmail: (targetEmail?: string) =>
		api.post<
			ExecuteConfigActionResponse,
			OperationRequestBody<"execute_config_action">
		>("/admin/config/mail/action", {
			action: "send_test_email",
			values: {
				target_email: targetEmail?.trim() || "",
			},
		}),
	previewCaptcha: (values: Record<string, ConfigValue>) =>
		api.post<
			ExecuteConfigActionResponse,
			OperationRequestBody<"execute_config_action">
		>("/admin/config/auth_captcha/action", {
			action: "preview_captcha",
			values,
		}),
	rotateYggdrasilSignatureKey: () =>
		api.post<
			ExecuteConfigActionResponse,
			OperationRequestBody<"execute_config_action">
		>("/admin/config/yggdrasil/action", {
			action: "rotate_yggdrasil_signature_key",
		}),
	delete: (key: AdminConfigPath["key"]) =>
		api.delete<void>(`/admin/config/${encodeURIComponent(key)}`),
};

export const adminTaskService = {
	list: (params: AdminTaskListQuery = {}, signal?: AbortSignal) =>
		read<AdminTaskPage>(
			withQuery("/admin/tasks", {
				limit: params.limit,
				kind: params.kind,
				status: params.status,
				after_id: params.after_id,
			}),
			signal,
		),
	cleanup: (data: AdminTaskCleanupRequest) =>
		api.post<RemovedCountResponse, OperationRequestBody<"admin_cleanup_tasks">>(
			"/admin/tasks/cleanup",
			data,
		),
	retry: (id: AdminRetryTaskPath["id"]) =>
		api.post<OperationData<"admin_retry_task">>(`/admin/tasks/${id}/retry`),
	cancel: (id: AdminCancelTaskPath["id"]) =>
		api.post<OperationData<"admin_cancel_task">>(`/admin/tasks/${id}/cancel`),
};

export const adminTextureLibraryService = {
	listTextures: (params: AdminTextureLibraryQuery = {}, signal?: AbortSignal) =>
		read<AdminTextureLibraryPage>(
			withQuery("/admin/texture-library/textures", {
				limit: params.limit,
				after_updated_at: params.after_updated_at,
				after_id: params.after_id,
				after_rank: params.after_rank,
				q: params.q,
				keyword: params.keyword,
				texture_type: params.texture_type,
				library_status: params.library_status,
				published: params.published,
				tag_ids: params.tag_ids,
				tag_search_method: params.tag_search_method,
			}),
			signal,
		),
	getTexture: (
		textureId: AdminTextureLibraryTexturePath["texture_id"],
		signal?: AbortSignal,
	) =>
		read<OperationData<"admin_get_texture_library_texture">>(
			`/admin/texture-library/textures/${textureId}`,
			signal,
		),
	deleteTexture: (textureId: AdminTextureLibraryTexturePath["texture_id"]) =>
		api.delete<void>(`/admin/texture-library/textures/${textureId}`),
	approveTexture: (
		roundId: AdminTextureLibraryRoundPath["round_id"],
		data: ReviewTextureLibraryTextureRequest = {},
	) =>
		api.post<
			OperationData<"admin_approve_texture_library_texture">,
			OperationRequestBody<"admin_approve_texture_library_texture">
		>(`/admin/texture-library/rounds/${roundId}/approve`, data),
	rejectTexture: (
		roundId: AdminTextureLibraryRoundPath["round_id"],
		data: ReviewTextureLibraryTextureRequest,
	) =>
		api.post<
			OperationData<"admin_reject_texture_library_texture">,
			OperationRequestBody<"admin_reject_texture_library_texture">
		>(`/admin/texture-library/rounds/${roundId}/reject`, data),
	unpublishTexture: (
		roundId: AdminTextureLibraryRoundPath["round_id"],
		data: ReviewTextureLibraryTextureRequest = {},
	) =>
		api.post<
			OperationData<"admin_unpublish_texture_library_texture">,
			OperationRequestBody<"admin_unpublish_texture_library_texture">
		>(`/admin/texture-library/rounds/${roundId}/unpublish`, data),
	listReports: (params: AdminTextureReportQuery = {}, signal?: AbortSignal) =>
		read<AdminTextureReportPage>(
			withQuery("/admin/texture-library/reports", {
				limit: params.limit,
				status: params.status,
				reason: params.reason,
				texture_id: params.texture_id,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
	getReport: (
		reportId: AdminTextureReportPath["report_id"],
		signal?: AbortSignal,
	) =>
		read<OperationData<"admin_get_texture_library_report">>(
			`/admin/texture-library/reports/${reportId}`,
			signal,
		),
	acceptReport: (
		reportId: AdminTextureReportPath["report_id"],
		data: HandleTextureReportRequest = {},
	) =>
		api.post<
			OperationData<"admin_accept_texture_library_report">,
			OperationRequestBody<"admin_accept_texture_library_report">
		>(`/admin/texture-library/reports/${reportId}/accept`, data),
	rejectReport: (
		reportId: AdminTextureReportPath["report_id"],
		data: HandleTextureReportRequest = {},
	) =>
		api.post<
			OperationData<"admin_reject_texture_library_report">,
			OperationRequestBody<"admin_reject_texture_library_report">
		>(`/admin/texture-library/reports/${reportId}/reject`, data),
	listTags: (params: AdminTextureLibraryTagQuery = {}, signal?: AbortSignal) =>
		read<AdminTextureLibraryTagPage>(
			withQuery("/admin/texture-library/tags", {
				limit: params.limit,
				after_sort_order: params.after_sort_order,
				after_name: params.after_name,
				after_id: params.after_id,
			}),
			signal,
		),
	createTag: (data: CreateMinecraftTextureTagRequest) =>
		api.post<
			OperationData<"admin_create_texture_library_tag">,
			OperationRequestBody<"admin_create_texture_library_tag">
		>("/admin/texture-library/tags", data),
	updateTag: (
		tagId: AdminTextureLibraryTagPath["tag_id"],
		data: UpdateMinecraftTextureTagRequest,
	) =>
		api.patch<
			OperationData<"admin_update_texture_library_tag">,
			OperationRequestBody<"admin_update_texture_library_tag">
		>(`/admin/texture-library/tags/${tagId}`, data),
	deleteTag: (tagId: AdminTextureLibraryTagPath["tag_id"]) =>
		api.delete<void>(`/admin/texture-library/tags/${tagId}`),
};

export const adminMinecraftProfileService = {
	list: (params: AdminMinecraftProfileListQuery = {}, signal?: AbortSignal) =>
		read<AdminMinecraftProfilePage>(
			withQuery("/admin/minecraft-profiles", {
				limit: params.limit,
				after_id: params.after_id,
				user_id: params.user_id,
				name: params.name,
				uuid: params.uuid,
				query: params.query,
			}),
			signal,
		),
	get: (uuid: string, signal?: AbortSignal) =>
		read<AdminMinecraftProfileInfo>(
			`/admin/minecraft-profiles/${uuid}`,
			signal,
		),
	rename: (uuid: string, data: RenameMinecraftProfileRequest) =>
		api.put<
			AdminMinecraftProfileInfo,
			OperationRequestBody<"admin_rename_minecraft_profile">
		>(`/admin/minecraft-profiles/${uuid}/name`, data),
	listTextures: (uuid: string, signal?: AbortSignal) =>
		read<MinecraftTextureMetadata[]>(
			`/admin/minecraft-profiles/${uuid}/textures`,
			signal,
		),
	listByUser: (userId: number, params: AdminUserMinecraftProfileQuery = {}) =>
		api
			.get<YggdrasilProfilePage>(
				withQuery(`/admin/users/${userId}/minecraft-profiles`, {
					limit: params.limit,
					after_id: params.after_id,
				}),
			)
			.then((page) => page.items),
	listByUserPage: (
		userId: number,
		params: AdminUserMinecraftProfileQuery = {},
		signal?: AbortSignal,
	) =>
		read<YggdrasilProfilePage>(
			withQuery(`/admin/users/${userId}/minecraft-profiles`, {
				limit: params.limit,
				after_id: params.after_id,
			}),
			signal,
		),
	delete: (uuid: string) =>
		api.delete<void>(`/admin/minecraft-profiles/${uuid}`),
	deleteTexture: (uuid: string, textureType: "skin" | "cape") =>
		api.delete<void>(
			`/admin/minecraft-profiles/${uuid}/textures/${textureType}`,
		),
};

export const adminUserService = {
	list: (params: AdminUserListQuery = {}, signal?: AbortSignal) =>
		read<AdminUserPage>(
			withQuery("/admin/users", {
				limit: params.limit,
				keyword: params.keyword,
				role: params.role,
				status: params.status,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
	get: (id: AdminUserPath["id"], signal?: AbortSignal) =>
		read<OperationData<"admin_get_user">>(`/admin/users/${id}`, signal),
	create: (data: CreateAdminUserRequest) =>
		api.post<
			OperationData<"admin_create_user", 201>,
			OperationRequestBody<"admin_create_user">
		>("/admin/users", data),
	update: (id: AdminUserPath["id"], data: UpdateAdminUserRequest) =>
		api.patch<
			OperationData<"admin_update_user">,
			OperationRequestBody<"admin_update_user">
		>(`/admin/users/${id}`, data),
	delete: (id: AdminUserPath["id"]) => api.delete<void>(`/admin/users/${id}`),
	revokeSessions: (id: AdminUserPath["id"]) =>
		api.post<OperationData<"admin_revoke_user_sessions">>(
			`/admin/users/${id}/sessions/revoke`,
		),
	listBans: (params: AdminUserBanListQuery = {}, signal?: AbortSignal) =>
		read<AdminUserBanPage>(
			withQuery("/admin/user-bans", {
				limit: params.limit,
				user_id: params.user_id,
				scope: params.scope,
				status: params.status,
				effective_only: params.effective_only,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
	createBan: (id: AdminUserPath["id"], data: CreateUserBanRequest) =>
		api.post<
			OperationData<"admin_create_user_ban">,
			OperationRequestBody<"admin_create_user_ban">
		>(`/admin/users/${id}/bans`, data),
	updateBan: (id: AdminUserBanPath["ban_id"], data: UpdateUserBanRequest) =>
		api.patch<
			OperationData<"admin_update_user_ban">,
			OperationRequestBody<"admin_update_user_ban">
		>(`/admin/user-bans/${id}`, data),
	revokeBan: (
		id: AdminUserBanPath["ban_id"],
		data: OperationRequestBody<"admin_revoke_user_ban">,
	) =>
		api.post<
			OperationData<"admin_revoke_user_ban">,
			OperationRequestBody<"admin_revoke_user_ban">
		>(`/admin/user-bans/${id}/revoke`, data),
	listBanEvents: (id: AdminUserBanPath["ban_id"], signal?: AbortSignal) =>
		read<OperationData<"admin_list_user_ban_events">>(
			`/admin/user-bans/${id}/events`,
			signal,
		),
	listInvitations: (
		params: AdminUserInvitationQuery = {},
		signal?: AbortSignal,
	) =>
		read<AdminUserInvitationPage>(
			withQuery("/admin/users/invitations", {
				limit: params.limit,
				after_created_at: params.after_created_at,
				after_id: params.after_id,
			}),
			signal,
		),
	createInvitation: (data: CreateUserInvitationRequest) =>
		api.post<AdminUserInvitationInfo, CreateUserInvitationRequest>(
			"/admin/users/invitations",
			data,
		),
	revokeInvitation: (id: number) =>
		api.post<AdminUserInvitationInfo>(`/admin/users/invitations/${id}/revoke`),
};

export const adminUserGroupService = {
	list: (signal?: AbortSignal) =>
		read<UserGroupInfo[]>("/admin/user-groups", signal),
	get: (id: number, signal?: AbortSignal) =>
		read<OperationData<"admin_get_user_group">>(
			`/admin/user-groups/${id}`,
			signal,
		),
	create: (data: CreateUserGroupRequest) =>
		api.post<
			OperationData<"admin_create_user_group", 201>,
			OperationRequestBody<"admin_create_user_group">
		>("/admin/user-groups", data),
	update: (id: number, data: UpdateUserGroupRequest) =>
		api.patch<
			OperationData<"admin_update_user_group">,
			OperationRequestBody<"admin_update_user_group">
		>(`/admin/user-groups/${id}`, data),
	delete: (id: number) =>
		api.delete<OperationData<"admin_delete_user_group">>(
			`/admin/user-groups/${id}`,
		),
};

export const adminExternalAuthService = {
	kinds: (signal?: AbortSignal) =>
		read<ExternalAuthProviderKindInfo[]>(
			"/admin/external-auth/provider-kinds",
			signal,
		),
	list: (
		params: AdminExternalAuthProviderListQuery = {},
		signal?: AbortSignal,
	) =>
		read<AdminExternalAuthProviderPage>(
			withQuery("/admin/external-auth/providers", {
				limit: params.limit,
				after_display_name: params.after_display_name,
				after_id: params.after_id,
			}),
			signal,
		),
	get: (id: AdminExternalAuthProviderPath["id"], signal?: AbortSignal) =>
		read<AdminExternalAuthProviderInfo>(
			`/admin/external-auth/providers/${id}`,
			signal,
		),
	create: (data: CreateExternalAuthProviderRequest) =>
		api.post<
			OperationData<"admin_create_external_auth_provider", 201>,
			OperationRequestBody<"admin_create_external_auth_provider">
		>("/admin/external-auth/providers", data),
	update: (
		id: AdminExternalAuthProviderPath["id"],
		data: UpdateExternalAuthProviderRequest,
	) =>
		api.patch<
			AdminExternalAuthProviderInfo,
			OperationRequestBody<"admin_update_external_auth_provider">
		>(`/admin/external-auth/providers/${id}`, data),
	delete: (id: AdminExternalAuthProviderPath["id"]) =>
		api.delete<void>(`/admin/external-auth/providers/${id}`),
	testParams: (data: ExternalAuthProviderTestParamsRequest) =>
		api.post<
			ExternalAuthProviderTestResult,
			OperationRequestBody<"admin_test_external_auth_provider_params">
		>("/admin/external-auth/providers/test", data),
	test: (id: AdminExternalAuthProviderPath["id"]) =>
		api.post<ExternalAuthProviderTestResult>(
			`/admin/external-auth/providers/${id}/test`,
		),
};

export const adminYggdrasilSessionForwardService = {
	list: (
		params: AdminYggdrasilSessionForwardServerQuery = {},
		signal?: AbortSignal,
	) =>
		read<AdminYggdrasilSessionForwardServerPage>(
			withQuery("/admin/yggdrasil/session-forward-servers", {
				limit: params.limit,
				sort_by: params.sort_by,
				after_id: params.after_id,
				after_enabled: params.after_enabled,
				after_priority: params.after_priority,
			}),
			signal,
		),
	get: (
		id: AdminYggdrasilSessionForwardServerPath["id"],
		signal?: AbortSignal,
	) =>
		read<AdminYggdrasilSessionForwardServerInfo>(
			`/admin/yggdrasil/session-forward-servers/${id}`,
			signal,
		),
	create: (data: CreateYggdrasilSessionForwardServerRequest) =>
		api.post<
			OperationData<"admin_create_yggdrasil_session_forward_server", 201>,
			OperationRequestBody<"admin_create_yggdrasil_session_forward_server">
		>("/admin/yggdrasil/session-forward-servers", data),
	update: (
		id: AdminYggdrasilSessionForwardServerPath["id"],
		data: UpdateYggdrasilSessionForwardServerRequest,
	) =>
		api.patch<
			AdminYggdrasilSessionForwardServerInfo,
			OperationRequestBody<"admin_update_yggdrasil_session_forward_server">
		>(`/admin/yggdrasil/session-forward-servers/${id}`, data),
	delete: (id: AdminYggdrasilSessionForwardServerPath["id"]) =>
		api.delete<void>(`/admin/yggdrasil/session-forward-servers/${id}`),
};
