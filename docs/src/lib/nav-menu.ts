export type NavLink = { label: string; href: string };
export type NavEntry = NavLink | { label: string; items: NavLink[] };

const chineseNavigation: NavEntry[] = [
	{ label: "首页", href: "/" },
	{
		label: "开始",
		items: [
			{ label: "快速开始", href: "/start/quick-start/" },
			{ label: "部署形态选择", href: "/start/choose-deployment/" },
		],
	},
	{
		label: "玩家",
		items: [
			{ label: "玩家使用", href: "/players/" },
			{ label: "玩家档案", href: "/players/profiles/" },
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
			{ label: "部署总览", href: "/deploy/" },
			{ label: "Docker 部署", href: "/deploy/docker/" },
			{ label: "运维 CLI", href: "/deploy/cli/" },
			{ label: "升级到 beta.3", href: "/deploy/upgrade/" },
		],
	},
	{
		label: "参考",
		items: [
			{ label: "常见问题速查", href: "/reference/faq/" },
			{ label: "材质处理机制", href: "/reference/textures/" },
			{ label: "关于", href: "/reference/about/" },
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
		],
	},
	{
		label: "Players",
		items: [
			{ label: "Player Usage", href: "/en/players/" },
			{ label: "Player Profiles", href: "/en/players/profiles/" },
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
			{ label: "Docker Deployment", href: "/en/deploy/docker/" },
			{ label: "Operations CLI", href: "/en/deploy/cli/" },
			{ label: "Upgrading to beta.3", href: "/en/deploy/upgrade/" },
		],
	},
	{
		label: "Reference",
		items: [
			{ label: "FAQ", href: "/en/reference/faq/" },
			{ label: "Texture Processing", href: "/en/reference/textures/" },
			{ label: "About", href: "/en/reference/about/" },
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
