import type {
	AdminPermissionInfo,
	PermissionLocalizationBundle,
} from "@/types/api";

/**
 * Mirrors the backend built-in permission registry for frontend tests.
 * Identifier strings, kinds, i18n keys, and English labels agree with the
 * Rust BUILTIN_DESCRIPTORS and BUILTIN_PERMISSION_MESSAGES tables.
 */
export const REGISTRY_PERMISSIONS: AdminPermissionInfo[] = [
	{
		id: "com.astercosm.yggdrasil.permission.admin.overview",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.overview",
		label: "Admin overview",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.users",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.users",
		label: "Users",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.profiles",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.profiles",
		label: "Profiles",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.texture_library",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.texture_library",
		label: "Texture library",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.audit",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.audit",
		label: "Audit logs",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.tasks",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.tasks",
		label: "Background tasks",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.settings",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.settings",
		label: "System settings",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.permission.admin.external_auth",
		kind: "admin_area",
		label_i18n_key: "admin.users.operatorScope.external_auth",
		label: "External auth",
		group: "admin_panel",
	},
	{
		id: "com.astercosm.yggdrasil.capability.yggdrasil.access",
		kind: "capability",
		label_i18n_key: "admin.users.bans.scope.yggdrasil_access",
		label: "Yggdrasil login access",
		group: "yggdrasil",
	},
	{
		id: "com.astercosm.yggdrasil.capability.yggdrasil.join",
		kind: "capability",
		label_i18n_key: "admin.users.bans.scope.yggdrasil_join",
		label: "Yggdrasil server join",
		group: "yggdrasil",
	},
	{
		id: "com.astercosm.yggdrasil.capability.profile.manage",
		kind: "capability",
		label_i18n_key: "admin.users.bans.scope.minecraft_profile_manage",
		label: "Profile management",
		group: "profile",
	},
	{
		id: "com.astercosm.yggdrasil.capability.texture.upload",
		kind: "capability",
		label_i18n_key: "admin.users.bans.scope.texture_upload",
		label: "Texture upload and wardrobe",
		group: "texture",
	},
	{
		id: "com.astercosm.yggdrasil.capability.texture_library.interact",
		kind: "capability",
		label_i18n_key: "admin.users.bans.scope.texture_library_interact",
		label: "Texture library interaction",
		group: "texture_library",
	},
];

/** Mirrors the Rust BUILTIN_PERMISSION_MESSAGES table per shipped locale. */
export const PERMISSION_TRANSLATIONS = {
	en: Object.fromEntries(
		REGISTRY_PERMISSIONS.map((item) => [item.label_i18n_key, item.label]),
	),
	zh: {
		"admin.users.operatorScope.overview": "后台概览",
		"admin.users.operatorScope.users": "用户管理",
		"admin.users.operatorScope.profiles": "角色档案",
		"admin.users.operatorScope.texture_library": "材质库",
		"admin.users.operatorScope.audit": "审计日志",
		"admin.users.operatorScope.tasks": "后台任务",
		"admin.users.operatorScope.settings": "系统设置",
		"admin.users.operatorScope.external_auth": "外部登录",
		"admin.users.bans.scope.yggdrasil_access": "Yggdrasil 登录访问",
		"admin.users.bans.scope.yggdrasil_join": "Yggdrasil 加入服务器",
		"admin.users.bans.scope.minecraft_profile_manage": "角色档案管理",
		"admin.users.bans.scope.texture_upload": "材质上传与衣柜管理",
		"admin.users.bans.scope.texture_library_interact": "材质库交互",
	},
} satisfies Record<string, Record<string, string>>;

/**
 * Server bundle for `locale`, resolved like the backend: `zh` and its
 * `zh-*` subtags -> `zh`, everything else -> `en`.
 */
export function permissionLocalizationBundle(
	locale: string,
	messages?: Record<string, string>,
): PermissionLocalizationBundle {
	const requested = locale.trim();
	const resolved = /^zh(-|$)/i.test(requested) ? "zh" : "en";
	return {
		messages: messages ?? PERMISSION_TRANSLATIONS[resolved],
		requested_locale: requested,
		resolved_locale: resolved,
		revision: "test-revision",
	};
}
