export type NavLink = { label: string; href: string };
export type NavEntry = NavLink | { label: string; items: NavLink[] };

const chineseNavigation: NavEntry[] = [
	{ label: "首页", href: "/" },
	{
		label: "开始",
		items: [
			{ label: "快速开始", href: "/start/quick-start/" },
			{ label: "部署方式选择", href: "/start/choose-deployment/" },
			{ label: "常用流程", href: "/start/common-workflows/" },
		],
	},
	{
		label: "玩家",
		items: [
			{ label: "玩家使用", href: "/players/" },
			{ label: "玩家身份", href: "/players/profiles/" },
			{ label: "材质与衣柜", href: "/players/textures/" },
		],
	},
	{
		label: "接入",
		items: [
			{ label: "接入总览", href: "/integration/" },
			{ label: "启动器填写", href: "/integration/launcher-setup/" },
			{ label: "Yggdrasil API", href: "/integration/yggdrasil-api/" },
			{ label: "Yggdrasil 转发", href: "/integration/yggdrasil-forwarding/" },
			{ label: "故障排查", href: "/integration/troubleshooting/" },
		],
	},
	{
		label: "管理",
		items: [
			{ label: "管理后台", href: "/admin/" },
			{ label: "配置参考", href: "/reference/config/" },
			{ label: "能力封禁", href: "/admin/user-bans/" },
			{ label: "审计与后台任务", href: "/admin/audit-tasks/" },
			{ label: "对象存储", href: "/admin/object-storage/" },
		],
	},
	{
		label: "部署",
		items: [
			{ label: "部署概览", href: "/deploy/" },
			{ label: "单实例 Docker", href: "/deploy/docker/" },
			{ label: "单实例 systemd", href: "/deploy/systemd/" },
			{ label: "反向代理", href: "/deploy/reverse-proxy/" },
			{ label: "前端部署到 CDN", href: "/deploy/frontend-cdn/" },
			{ label: "多实例与负载均衡", href: "/deploy/multi-instance/" },
			{ label: "API / worker 分离", href: "/deploy/roles/" },
		],
	},
	{
		label: "运维",
		items: [
			{ label: "运维概览", href: "/ops/" },
			{ label: "首次启动检查", href: "/ops/first-check/" },
			{ label: "生产上线检查", href: "/ops/launch-checklist/" },
			{ label: "监控", href: "/ops/monitoring/" },
			{ label: "备份与恢复", href: "/ops/backup/" },
			{ label: "升级与版本迁移", href: "/ops/upgrade/" },
			{ label: "故障排查", href: "/ops/troubleshooting/" },
			{ label: "运维 CLI", href: "/ops/cli/" },
		],
	},
	{
		label: "参考与项目",
		items: [
			{ label: "常见问题速查", href: "/reference/faq/" },
			{ label: "材质处理机制", href: "/reference/textures/" },
			{ label: "关于 AsterYggdrasil", href: "/reference/about/" },
		],
	},
	{ label: "开发者文档", href: "/developer/" },
];

const englishNavigation: NavEntry[] = [
	{ label: "Home", href: "/en/" },
	{
		label: "Start",
		items: [
			{ label: "Quick Start", href: "/en/start/quick-start/" },
			{ label: "Choose a Deployment", href: "/en/start/choose-deployment/" },
			{ label: "Common Workflows", href: "/en/start/common-workflows/" },
		],
	},
	{
		label: "Players",
		items: [
			{ label: "Player Usage", href: "/en/players/" },
			{ label: "Player Identities", href: "/en/players/profiles/" },
			{ label: "Textures and Wardrobe", href: "/en/players/textures/" },
		],
	},
	{
		label: "Integration",
		items: [
			{ label: "Integration Overview", href: "/en/integration/" },
			{ label: "Launcher Setup", href: "/en/integration/launcher-setup/" },
			{ label: "Yggdrasil API", href: "/en/integration/yggdrasil-api/" },
			{ label: "Yggdrasil Forwarding", href: "/en/integration/yggdrasil-forwarding/" },
			{ label: "Troubleshooting", href: "/en/integration/troubleshooting/" },
		],
	},
	{
		label: "Admin",
		items: [
			{ label: "Admin Console", href: "/en/admin/" },
			{ label: "Configuration Reference", href: "/en/reference/config/" },
			{ label: "Capability Bans", href: "/en/admin/user-bans/" },
			{ label: "Audit and Tasks", href: "/en/admin/audit-tasks/" },
			{ label: "Object Storage", href: "/en/admin/object-storage/" },
		],
	},
	{
		label: "Deploy",
		items: [
			{ label: "Deployment Overview", href: "/en/deploy/" },
			{ label: "Single-Instance Docker", href: "/en/deploy/docker/" },
			{ label: "Single-Instance systemd", href: "/en/deploy/systemd/" },
			{ label: "Reverse Proxy", href: "/en/deploy/reverse-proxy/" },
			{ label: "Frontend on a CDN", href: "/en/deploy/frontend-cdn/" },
			{ label: "Multi-Instance and Load Balancing", href: "/en/deploy/multi-instance/" },
			{ label: "API / Worker Roles", href: "/en/deploy/roles/" },
		],
	},
	{
		label: "Operations",
		items: [
			{ label: "Operations Overview", href: "/en/ops/" },
			{ label: "First-Start Checklist", href: "/en/ops/first-check/" },
			{ label: "Production Launch Checklist", href: "/en/ops/launch-checklist/" },
			{ label: "Monitoring", href: "/en/ops/monitoring/" },
			{ label: "Backup and Restore", href: "/en/ops/backup/" },
			{ label: "Upgrade and Version Migration", href: "/en/ops/upgrade/" },
			{ label: "Troubleshooting", href: "/en/ops/troubleshooting/" },
			{ label: "Operations CLI", href: "/en/ops/cli/" },
		],
	},
	{
		label: "Reference and Project",
		items: [
			{ label: "FAQ", href: "/en/reference/faq/" },
			{ label: "Texture Processing", href: "/en/reference/textures/" },
			{ label: "About AsterYggdrasil", href: "/en/reference/about/" },
		],
	},
	{ label: "Developer Docs", href: "/developer/en/" },
];

export function getNavigation(locale: string | undefined): NavEntry[] {
	return locale === "en" ? englishNavigation : chineseNavigation;
}

function normalizePath(path: string): string {
	return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

export function isCurrentPath(currentPath: string, href: string): boolean {
	const current = normalizePath(currentPath);
	const target = normalizePath(href);
	return current === target || (target !== "/" && target !== "/en/" && current.startsWith(`${target}/`));
}
